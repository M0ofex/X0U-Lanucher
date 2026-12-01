//! Microsoft Identity Authentication (Phase 1C Step 2A.2).
//! Implements Authorization Code + PKCE (`S256`), OIDC discovery, JWKS caching/rotation,
//! RS256 ID token validation, and hardened IPv4 localhost callback handling.

pub mod loopback;
pub mod oidc;
#[cfg(test)]
mod tests;

use std::sync::Mutex;
use std::time::Duration;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::sync::watch;
use zeroize::Zeroize;

use crate::auth::loopback::LoopbackListener;
use crate::auth::oidc::{IdTokenClaims, OidcValidator};
use crate::error::{X0uError, X0uResult};
use crate::platform::{BrowserOpener, SecretString};

pub const MICROSOFT_CLIENT_ID: &str = "54433213-7210-4e1f-90b1-9aa06b7bb230";
pub const MICROSOFT_SCOPES: &str = "openid profile offline_access XboxLive.signin";
const DEFAULT_CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);

pub struct PkceMaterial {
    pub code_verifier: SecretString,
    pub code_challenge: String,
    pub state: SecretString,
    pub nonce: SecretString,
}

#[derive(Debug)]
pub struct MicrosoftAuthResult {
    pub access_token: SecretString,
    pub refresh_token: Option<SecretString>,
    pub expires_in: u64,
    pub claims: IdTokenClaims,
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    expires_in: u64,
}

#[derive(Deserialize)]
struct OAuthErrorResponse {
    error: String,
}

fn random_base64url_32() -> X0uResult<SecretString> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| X0uError::Auth(format!("CSPRNG failed generating OAuth secret: {e}")))?;
    let encoded = URL_SAFE_NO_PAD.encode(bytes);
    bytes.zeroize();
    Ok(SecretString::new(encoded))
}

pub fn generate_pkce_material() -> X0uResult<PkceMaterial> {
    let code_verifier = random_base64url_32()?;
    let state = random_base64url_32()?;
    let nonce = random_base64url_32()?;

    let challenge_digest = Sha256::digest(code_verifier.expose_secret().as_bytes());
    let code_challenge = URL_SAFE_NO_PAD.encode(challenge_digest);

    Ok(PkceMaterial {
        code_verifier,
        code_challenge,
        state,
        nonce,
    })
}

pub fn build_authorize_url(
    authorization_endpoint: &str,
    client_id: &str,
    redirect_uri: &str,
    pkce: &PkceMaterial,
) -> X0uResult<String> {
    let mut url = url::Url::parse(authorization_endpoint)
        .map_err(|e| X0uError::Auth(format!("invalid authorization endpoint URL: {e}")))?;
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("response_mode", "query")
        .append_pair("scope", MICROSOFT_SCOPES)
        .append_pair("code_challenge", &pkce.code_challenge)
        .append_pair("code_challenge_method", "S256")
        .append_pair("state", pkce.state.expose_secret())
        .append_pair("nonce", pkce.nonce.expose_secret())
        .append_pair("prompt", "select_account");
    Ok(url.to_string())
}

pub struct AuthManager {
    client_id: String,
    http_client: reqwest::Client,
    oidc: tokio::sync::Mutex<OidcValidator>,
    active_cancel: Mutex<Option<watch::Sender<bool>>>,
}

impl AuthManager {
    pub fn new() -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client_id: MICROSOFT_CLIENT_ID.to_string(),
            http_client,
            oidc: tokio::sync::Mutex::new(OidcValidator::new()),
            active_cancel: Mutex::new(None),
        }
    }

    #[cfg(test)]
    pub fn for_test(client_id: &str, discovery_url: String, expected_issuer: String) -> Self {
        Self {
            client_id: client_id.to_string(),
            http_client: reqwest::Client::new(),
            oidc: tokio::sync::Mutex::new(OidcValidator::for_test(discovery_url, expected_issuer)),
            active_cancel: Mutex::new(None),
        }
    }

    pub fn cancel_sign_in(&self) {
        if let Some(tx) = self.active_cancel.lock().unwrap().take() {
            let _ = tx.send(true);
        }
    }

    /// Runs the full Microsoft OAuth 2.0 Authorization Code + PKCE flow using the system browser.
    pub async fn authenticate_with_system_browser(
        &self,
        browser: &dyn BrowserOpener,
    ) -> X0uResult<MicrosoftAuthResult> {
        self.authenticate_with_timeout(browser, DEFAULT_CALLBACK_TIMEOUT)
            .await
    }

    pub async fn authenticate_with_timeout(
        &self,
        browser: &dyn BrowserOpener,
        timeout: Duration,
    ) -> X0uResult<MicrosoftAuthResult> {
        // Cancel any stale in-flight sign-in attempt before starting a new one
        self.cancel_sign_in();

        let (cancel_tx, cancel_rx) = watch::channel(false);
        *self.active_cancel.lock().unwrap() = Some(cancel_tx);

        let result = self
            .run_auth_flow(browser, timeout, cancel_rx)
            .await;

        *self.active_cancel.lock().unwrap() = None;
        result
    }

    async fn run_auth_flow(
        &self,
        browser: &dyn BrowserOpener,
        timeout: Duration,
        cancel_rx: watch::Receiver<bool>,
    ) -> X0uResult<MicrosoftAuthResult> {
        let discovery = {
            let mut oidc = self.oidc.lock().await;
            oidc.get_discovery(&self.http_client).await?
        };

        let pkce = generate_pkce_material()?;
        let listener = LoopbackListener::bind_ipv4().await?;
        let redirect_uri = listener.redirect_uri();
        let auth_url = build_authorize_url(
            &discovery.authorization_endpoint,
            &self.client_id,
            &redirect_uri,
            &pkce,
        )?;

        browser.open_external_url(&auth_url)?;

        let code = listener
            .wait_for_code(&pkce.state, timeout, cancel_rx)
            .await?;

        self.exchange_code_for_tokens(
            &discovery.token_endpoint,
            &redirect_uri,
            &code,
            &pkce.code_verifier,
            &pkce.nonce,
        )
        .await
    }

    pub async fn exchange_code_for_tokens(
        &self,
        token_endpoint: &str,
        redirect_uri: &str,
        code: &SecretString,
        code_verifier: &SecretString,
        expected_nonce: &SecretString,
    ) -> X0uResult<MicrosoftAuthResult> {
        let form = [
            ("client_id", self.client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.expose_secret()),
            ("redirect_uri", redirect_uri),
            ("code_verifier", code_verifier.expose_secret()),
        ];

        let resp = self
            .http_client
            .post(token_endpoint)
            .header("User-Agent", "X0U-Launcher/0.1")
            .form(&form)
            .send()
            .await
            .map_err(|e| X0uError::Auth(format!("token exchange request failed: {e}")))?;

        let status = resp.status();
        let mut body = resp
            .text()
            .await
            .map_err(|e| X0uError::Auth(format!("failed reading token response: {e}")))?;

        if !status.is_success() {
            let err_code = serde_json::from_str::<OAuthErrorResponse>(&body)
                .map(|e| e.error)
                .unwrap_or_else(|_| format!("HTTP {status}"));
            body.zeroize();
            return Err(X0uError::Auth(format!(
                "Microsoft token exchange failed ({err_code})"
            )));
        }

        let mut parsed: OAuthTokenResponse = serde_json::from_str(&body).map_err(|_| {
            body.zeroize();
            X0uError::Auth("invalid JSON in Microsoft token response".into())
        })?;
        body.zeroize();

        let mut raw_id_token = parsed.id_token.take().ok_or_else(|| {
            parsed.access_token.zeroize();
            if let Some(ref mut rt) = parsed.refresh_token {
                rt.zeroize();
            }
            X0uError::Auth("Microsoft token response missing required id_token".into())
        })?;

        let claims_res = {
            let mut oidc = self.oidc.lock().await;
            oidc.validate_id_token(
                &self.http_client,
                &raw_id_token,
                &self.client_id,
                expected_nonce,
            )
            .await
        };
        raw_id_token.zeroize();

        let claims = match claims_res {
            Ok(c) => c,
            Err(err) => {
                parsed.access_token.zeroize();
                if let Some(ref mut rt) = parsed.refresh_token {
                    rt.zeroize();
                }
                return Err(err);
            }
        };

        Ok(MicrosoftAuthResult {
            access_token: SecretString::new(std::mem::take(&mut parsed.access_token)),
            refresh_token: parsed.refresh_token.take().map(SecretString::new),
            expires_in: parsed.expires_in,
            claims,
        })
    }
}

impl Default for AuthManager {
    fn default() -> Self {
        Self::new()
    }
}
