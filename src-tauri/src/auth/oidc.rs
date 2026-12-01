use std::collections::HashMap;
use std::time::{Duration, Instant};

use jsonwebtoken::{decode, decode_header, Algorithm, DecodingKey, Validation};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::error::{X0uError, X0uResult};
use crate::platform::SecretString;

pub const CONSUMERS_DISCOVERY_URL: &str =
    "https://login.microsoftonline.com/consumers/v2.0/.well-known/openid-configuration";
pub const EXPECTED_CONSUMERS_ISSUER: &str =
    "https://login.microsoftonline.com/9188040d-6c67-4c5b-b112-36a304b66dad/v2.0";

const JWKS_CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone, Deserialize)]
pub struct OidcDiscoveryDoc {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub jwks_uri: String,
}

#[derive(Debug, Clone, Deserialize)]
struct JwksResponse {
    keys: Vec<JwkEntry>,
}

#[derive(Debug, Clone, Deserialize)]
struct JwkEntry {
    kid: Option<String>,
    kty: String,
    #[serde(rename = "use")]
    key_use: Option<String>,
    alg: Option<String>,
    n: Option<String>,
    e: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdTokenClaims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub exp: usize,
    #[serde(default)]
    pub nbf: Option<usize>,
    #[serde(default)]
    pub iat: Option<usize>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub preferred_username: Option<String>,
}

#[derive(Clone)]
struct CachedRsaKey {
    n: String,
    e: String,
}

pub struct OidcValidator {
    discovery_url: String,
    expected_issuer: String,
    allow_insecure_test_http: bool,
    cached_discovery: Option<OidcDiscoveryDoc>,
    cached_jwks: Option<(Instant, HashMap<String, CachedRsaKey>)>,
}

impl OidcValidator {
    pub fn new() -> Self {
        Self {
            discovery_url: CONSUMERS_DISCOVERY_URL.to_string(),
            expected_issuer: EXPECTED_CONSUMERS_ISSUER.to_string(),
            allow_insecure_test_http: false,
            cached_discovery: None,
            cached_jwks: None,
        }
    }

    #[cfg(test)]
    pub fn for_test(discovery_url: String, expected_issuer: String) -> Self {
        Self {
            discovery_url,
            expected_issuer,
            allow_insecure_test_http: true,
            cached_discovery: None,
            cached_jwks: None,
        }
    }

    pub async fn get_discovery(&mut self, client: &reqwest::Client) -> X0uResult<OidcDiscoveryDoc> {
        if let Some(ref doc) = self.cached_discovery {
            return Ok(doc.clone());
        }

        let resp = client
            .get(&self.discovery_url)
            .header("User-Agent", "X0U-Launcher/0.1")
            .send()
            .await
            .map_err(|e| X0uError::Auth(format!("OIDC discovery request failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(X0uError::Auth(format!(
                "OIDC discovery returned HTTP {}",
                resp.status()
            )));
        }

        let doc: OidcDiscoveryDoc = resp
            .json()
            .await
            .map_err(|e| X0uError::Auth(format!("invalid OIDC discovery JSON: {e}")))?;

        self.validate_discovery_doc(&doc)?;
        self.cached_discovery = Some(doc.clone());
        Ok(doc)
    }

    pub(super) fn validate_discovery_doc(&self, doc: &OidcDiscoveryDoc) -> X0uResult<()> {
        if doc.issuer != self.expected_issuer {
            return Err(X0uError::Auth(format!(
                "OIDC discovery issuer mismatch: expected '{}', got '{}'",
                self.expected_issuer, doc.issuer
            )));
        }
        for (name, raw) in [
            ("authorization_endpoint", &doc.authorization_endpoint),
            ("token_endpoint", &doc.token_endpoint),
            ("jwks_uri", &doc.jwks_uri),
        ] {
            let parsed = url::Url::parse(raw)
                .map_err(|e| X0uError::Auth(format!("invalid OIDC {name} URL: {e}")))?;
            let scheme_ok = parsed.scheme() == "https"
                || (self.allow_insecure_test_http
                    && parsed.scheme() == "http"
                    && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost")));
            if !scheme_ok {
                return Err(X0uError::Auth(format!(
                    "OIDC {name} must use HTTPS"
                )));
            }
        }
        Ok(())
    }

    async fn fetch_jwks(
        &mut self,
        client: &reqwest::Client,
        jwks_uri: &str,
    ) -> X0uResult<HashMap<String, CachedRsaKey>> {
        let resp = client
            .get(jwks_uri)
            .header("User-Agent", "X0U-Launcher/0.1")
            .send()
            .await
            .map_err(|e| X0uError::Auth(format!("JWKS fetch failed: {e}")))?;

        if !resp.status().is_success() {
            return Err(X0uError::Auth(format!(
                "JWKS endpoint returned HTTP {}",
                resp.status()
            )));
        }

        let jwks: JwksResponse = resp
            .json()
            .await
            .map_err(|e| X0uError::Auth(format!("invalid JWKS JSON: {e}")))?;

        let mut map = HashMap::new();
        for key in jwks.keys {
            if key.kty != "RSA" {
                continue;
            }
            if let Some(ref u) = key.key_use {
                if u != "sig" {
                    continue;
                }
            }
            if let Some(ref alg) = key.alg {
                if alg != "RS256" {
                    continue;
                }
            }
            if let (Some(kid), Some(n), Some(e)) = (key.kid, key.n, key.e) {
                map.insert(kid, CachedRsaKey { n, e });
            }
        }

        if map.is_empty() {
            return Err(X0uError::Auth(
                "JWKS response contained no usable RS256 signing keys".into(),
            ));
        }

        self.cached_jwks = Some((Instant::now(), map.clone()));
        Ok(map)
    }

    async fn resolve_rsa_key(
        &mut self,
        client: &reqwest::Client,
        jwks_uri: &str,
        kid: &str,
    ) -> X0uResult<CachedRsaKey> {
        if let Some((fetched_at, ref map)) = self.cached_jwks {
            if fetched_at.elapsed() < JWKS_CACHE_TTL {
                if let Some(k) = map.get(kid) {
                    return Ok(k.clone());
                }
            }
        }

        // Cache miss, expired, or unknown `kid` -> perform one JWKS refresh
        let refreshed = self.fetch_jwks(client, jwks_uri).await?;
        refreshed.get(kid).cloned().ok_or_else(|| {
            X0uError::Auth("ID token signing key ID (kid) not found in Microsoft JWKS".into())
        })
    }

    /// Validates an OIDC ID Token (RS256 signature via JWKS, `iss`, `aud`, `exp`, `nbf`, and constant-time `nonce`).
    pub async fn validate_id_token(
        &mut self,
        client: &reqwest::Client,
        id_token: &str,
        client_id: &str,
        expected_nonce: &SecretString,
    ) -> X0uResult<IdTokenClaims> {
        let header = decode_header(id_token)
            .map_err(|_| X0uError::Auth("malformed ID token header".into()))?;
        if header.alg != Algorithm::RS256 {
            return Err(X0uError::Auth(
                "ID token algorithm must be RS256".into(),
            ));
        }
        let kid = header
            .kid
            .ok_or_else(|| X0uError::Auth("ID token header missing kid".into()))?;

        let discovery = self.get_discovery(client).await?;
        let jwk = self.resolve_rsa_key(client, &discovery.jwks_uri, &kid).await?;

        let decoding_key = DecodingKey::from_rsa_components(&jwk.n, &jwk.e)
            .map_err(|_| X0uError::Auth("invalid RSA components in JWKS".into()))?;

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_issuer(&[&self.expected_issuer]);
        validation.set_audience(&[client_id]);
        validation.validate_exp = true;
        validation.validate_nbf = true;
        validation.leeway = 60;

        let token_data = decode::<IdTokenClaims>(id_token, &decoding_key, &validation)
            .map_err(|e| X0uError::Auth(format!("ID token validation failed: {e}")))?;

        let returned_nonce = token_data
            .claims
            .nonce
            .as_deref()
            .ok_or_else(|| X0uError::Auth("ID token missing required nonce claim".into()))?;

        let expected_bytes = expected_nonce.expose_secret().as_bytes();
        let actual_bytes = returned_nonce.as_bytes();
        let nonce_ok = expected_bytes.len() == actual_bytes.len()
            && bool::from(expected_bytes.ct_eq(actual_bytes));
        if !nonce_ok {
            return Err(X0uError::Auth("ID token nonce validation failed".into()));
        }

        Ok(token_data.claims)
    }
}
