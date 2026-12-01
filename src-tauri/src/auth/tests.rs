use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

use super::loopback::LoopbackListener;
use super::oidc::{IdTokenClaims, OidcValidator, EXPECTED_CONSUMERS_ISSUER};
use super::{build_authorize_url, generate_pkce_material, AuthManager, MICROSOFT_CLIENT_ID};
use crate::error::{X0uError, X0uResult};
use crate::platform::{BrowserOpener, SecretString};

const TEST_KEY_1_N: &str = "odGFsAsvu7ymH-rJ5U1ECTAOniIO2cYEMISrs9qGApeHXgA65bk6t-ZoGO7R1nDnfBw4v9j9eyoiL7-yXUUVvaWO1MMVFne2ogDBVTNClvrrUM3k5t4nK2oV6NSnccjfd4Wk8WhA0huYfJqmFi6SXiVAMuV0oom9s_AmIbqM5B2Qa8c8_CD9R33usH1zwzqYyzu278siXoB34TsgwMWo9Axhm-7TBveGoWstKhsG48gwSl6l5Su07c3OYbbuPd1G_mo-weCu28DEFie381BrrgpVewMiI66LrKh88I863Nt8DNYRDsedHA2L5l07RwXtA3DsMh2i7Q5rqPaPrDqNww";
const TEST_KEY_1_E: &str = "AQAB";
const TEST_KEY_1_PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASCBKcwggSjAgEAAoIBAQCh0YWwCy+7vKYf\n6snlTUQJMA6eIg7ZxgQwhKuz2oYCl4deADrluTq35mgY7tHWcOd8HDi/2P17KiIv\nv7JdRRW9pY7UwxUWd7aiAMFVM0KW+utQzeTm3icrahXo1KdxyN93haTxaEDSG5h8\nmqYWLpJeJUAy5XSiib2z8CYhuozkHZBrxzz8IP1Hfe6wfXPDOpjLO7bvyyJegHfh\nOyDAxaj0DGGb7tMG94ahay0qGwbjyDBKXqXlK7Ttzc5htu493Ub+aj7B4K7bwMQW\nJ7fzUGuuClV7AyIjrousqHzwjzrc23wM1hEOx50cDYvmXTtHBe0DcOwyHaLtDmuo\n9o+sOo3DAgMBAAECggEAQWJ4415Rxkj+0yy6saWb1R6O+YSHfaVOchBZlM26kneJ\n4gizw7kpqb821sRBE6YBUxvQLmzOV6L5t1N9DcTpePzZjszYy4BJ0oH9nKCeyoTO\n6pKXaFXhe+Bcw/yRQB/Lc+8Ta9wVPRCbd9XBQHtG9zWUEDy4+Sgw9/EUZ1KKtW08\nPOWAfHYlNqffBUN/XBchl6zyFVbvbqsZGYNqLIftMx0RSA+GlqVsHWKJGrrlbvun\nUt5s1ufuyG93OShzSmGBjmWUt9BqFfwld1EzxEN66Ji/KvDzEvdumir6ae7bsPhY\nXPVMJ3wXG4QpJ0MALKpyArQlTBfbV50KJNBpPUIhUQKBgQDNzJfjEQ/Fg3n1yydf\nwO74PQ5DvaJQQ0DWRAYtNYVOISvF6iKcB8nNJQTmzPPEkvFGjGxmHX1pX+M6wpcm\nI0A/3MAP1jdf9jmzWQGNmqiXp8FLVkgjw7BAMrf9ZahowmXEnHdEJIa7ttH/9FAC\ncO8hLH0h5J3NU9qwQ+D1We9xiQKBgQDJSn4AMkBPeMsaRB6DnMO8pAovm+jzdmWA\nGe3yryA0M9QG9jSYnZjA7n8YhNjp4WJe5SFcWnY31FmUedcqicKpzeL1UaP5CZCp\nITzpaomnpp73Bkl16/Ye1ijzHbnhizCheM2xbF+AMcfVCTQPoLW4YzkzlkruPtt9\nvPlkoeZt6wKBgFlPdYbUC60inpXdgQvb9ZkDHiKltD/yv7t8r9WEyYIbgRyVvElM\nU/ZUH2lt/kgLoOuF2zEBkUBenYUNl3y0hZhxW2RECan6eBXuBW+Hc6zE32yrWAk1\nTlK97/zm1gwIeRO290c6NsJV15KlWueETTJvVSqVRSorPteJzaGMUw5JAoGBALMx\nM3YtRf75g6VAWwHDPqTiS4cSfpCuJ7GgY6mVqU+PjAMejrgGJAQszMwhB5E9aXsc\n81Pp3C/bRFvfE2L0/Gx5sr+9DAIZN8S4qCcLBrxOolk6KY9mndXZxN6Y6e8VIBe/\nGS4HUgUnS8Qky0nWQa+B9VwtQUtSfcczwbiKQD49AoGAVE7Dbdbh95QAWUVcI+4r\nm0mhE/IQpTrnq/ELPYaHHGaYRcB/Jz0h5ps9nNEEHacq35aiMmqrWRQITrnEWKpR\n33YroGkWJaCsm02XMtfINAE6hBJ+jYBluOgKnEEa86kLewlxB2TKZSdvK6t8pubm\nHmszUKMsmkLSU5Ye2hKdh0k=\n-----END PRIVATE KEY-----";

const TEST_KEY_2_N: &str = "lQz7oE_gSQbsl-6UKOYeb3hnXmLi0MAlQocNpVRwPBVztGgowQ-EGfqwT5ztiMQN5kod-OHEGppZXS4gYeifFm58zKWyrch_do8_ORUJ6CmX4KOw17TjL3YeceTqlZFecFdFB5L9bJV_cypgvlmpQurWDajWeVJ8barupZfijnfZWA2nJf2hVQUyhwk8HRDCHX0eyE1GjrpAPwUEU-bC_eswqzWMqdugsCrcsfjCx7Ykjj38XVY5fmCee4NXYX40O__-irCxsTk8uKNKswIXdz_LRv-VneCB9UmYvGQ5SqRi3OZlWhfLYWy74XrtAunhqviNPe_FnNrft53b2YQ16Q";
const TEST_KEY_2_E: &str = "AQAB";
const TEST_KEY_2_PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQCVDPugT+BJBuyX\n7pQo5h5veGdeYuLQwCVChw2lVHA8FXO0aCjBD4QZ+rBPnO2IxA3mSh344cQamlld\nLiBh6J8WbnzMpbKtyH92jz85FQnoKZfgo7DXtOMvdh5x5OqVkV5wV0UHkv1slX9z\nKmC+WalC6tYNqNZ5Unxtqu6ll+KOd9lYDacl/aFVBTKHCTwdEMIdfR7ITUaOukA/\nBQRT5sL96zCrNYyp26CwKtyx+MLHtiSOPfxdVjl+YJ57g1dhfjQ7//6KsLGxOTy4\no0qzAhd3P8tG/5Wd4IH1SZi8ZDlKpGLc5mVaF8thbLvheu0C6eGq+I0978Wc2t+3\nndvZhDXpAgMBAAECggEAH0X31tljmxb1leREWHd+G8/kynBPnFKwjq6lDZMzsFuk\n6Q2wvV9KzaOkkjPAQCG4s+DJvKJsIdPQW8V1nG1xUcTRcSP0I1Pt8JuaPZkdOMXf\nXM4jqQLGZzsupKGOGd9ENCiPbokoHLwaX3jdDxtjcQuyaW/LPm3w9xa2F28QpWkM\nqqsi4n1Byb0GiiSUyh+J1ba6Gn5UUCjFa7hO41AWSJlPgIiPo55+bRWeSW0J+wmY\nTL+IrMPHj+GfsiN4jcpRGL1SRG9ST5dJSMi3Dqk/wxsPC6nuyQStFeds/FeR+p94\nXn6klGKrFFaLdN7uJO+L1Hj61DsQmGkImgI95ojRnQKBgQDFbK7FD6brKUFGQDub\nnKvKc9X6xf1XS0v5g42TJRILpLU31eJzDBeI49wnuL50h0zKIb1LpE8hO1n6Ml6B\nR9AuGgWFfz26Q3i8fhSQu/Dvp1Od2zY1ImU7farce8YEOrymCZehW/H0EGRuJa5D\nE9JdeCmmn/C4FneuRYRkWNFDFQKBgQDBRhTwfp7BP43fRPQGr/bnTYZSbnXq0GmP\nXNhgAtDVLdTBhRtR374k2OV/wpzmNnpVyVOKXHbJevP+xjOcMQAMc8Pgu6BXXofW\nU8GAx7aUbDxSTotLUymBuWYhxYBrIdDd1sZf9lLxGxigG1hJoT2aKDWS1NNpq8vY\nPHFs4GHshQKBgHxyIMypLB+qFrJQxQI3RPbOA8Ea0rIXDaIPsctiH7jlLzIuCZtZ\nsPAiKeGEC9Hqg5YapHcs8JBTGEmlPHsjqG+XCYn4BhIGe/HdS9tcDOkUQZoM12Ow\n9b0FXxGyl8SMveOvwjv9eEvPlW71I562vPEcUKzuvs9boj9hJK4YanhtAoGAaFjk\n/z7tiVo9x5hbw6yHOjRB3AllQoSJKWywKY37n8zhvCWYLWkGKLCtn3+75BLvk5dh\nsibfv0HRr/DkdmSCKTbrP08tb15LKm0H4PZyXcnd+3YKgH2CwFYPjRYrkiusr8jA\nS5kbCK9faTm6Pe5+6tbgrciX58poAPQJLQYr+F0CgYAVH2K6pUIX7elrFvzQRtZV\nGkgEWZLf46Vi4ji0bKu1Lnr4wth5Luqs69Fe19u+gJtE1j0FNH+8hg/ylKrCivI1\nIpci9elvaM0JHwZXyeKbCfGwifimibSVK1bhSvlVzcgX945KSjpmVceTaeCAfvKW\n19XY+ScypOii0+Cf+6N1/g==\n-----END PRIVATE KEY-----";

fn now_epoch() -> usize {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as usize
}

fn sign_test_jwt(kid: &str, pem: &str, claims: &IdTokenClaims) -> String {
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(kid.to_string());
    let key = EncodingKey::from_rsa_pem(pem.as_bytes()).unwrap();
    encode(&header, claims, &key).unwrap()
}

async fn start_mock_oidc_server(
    rotate_after_first_jwks: bool,
    sign_kid: &'static str,
    sign_pem: &'static str,
    nonce_override: Option<String>,
) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://127.0.0.1:{}", addr.port());
    let base_clone = base.clone();
    let jwks_hits = Arc::new(AtomicUsize::new(0));
    let jwks_hits_clone = Arc::clone(&jwks_hits);

    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let base = base_clone.clone();
            let hits = Arc::clone(&jwks_hits_clone);
            let nonce_for_conn = nonce_override.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");

                let (status, content_type, body) = if first_line.starts_with("GET /.well-known/openid-configuration") {
                    (
                        "200 OK",
                        "application/json",
                        format!(
                            r#"{{"issuer":"{EXPECTED_CONSUMERS_ISSUER}","authorization_endpoint":"{base}/authorize","token_endpoint":"{base}/token","jwks_uri":"{base}/jwks"}}"#
                        ),
                    )
                } else if first_line.starts_with("GET /jwks") {
                    let count = hits.fetch_add(1, Ordering::SeqCst);
                    let body = if rotate_after_first_jwks && count == 0 {
                        format!(
                            r#"{{"keys":[{{"kid":"test-key-1","kty":"RSA","use":"sig","alg":"RS256","n":"{TEST_KEY_1_N}","e":"{TEST_KEY_1_E}"}}]}}"#
                        )
                    } else {
                        format!(
                            r#"{{"keys":[{{"kid":"test-key-1","kty":"RSA","use":"sig","alg":"RS256","n":"{TEST_KEY_1_N}","e":"{TEST_KEY_1_E}"}},{{"kid":"test-key-2","kty":"RSA","use":"sig","alg":"RS256","n":"{TEST_KEY_2_N}","e":"{TEST_KEY_2_E}"}}]}}"#
                        )
                    };
                    ("200 OK", "application/json", body)
                } else if first_line.starts_with("POST /token") {
                    let nonce = nonce_for_conn.unwrap_or_else(|| "fallback-nonce".into());
                    let exp = now_epoch() + 3600;
                    let claims = IdTokenClaims {
                        iss: EXPECTED_CONSUMERS_ISSUER.to_string(),
                        aud: MICROSOFT_CLIENT_ID.to_string(),
                        sub: "msa-sub-123".to_string(),
                        exp,
                        nbf: Some(now_epoch() - 10),
                        iat: Some(now_epoch()),
                        nonce: Some(nonce),
                        name: Some("OXO Player".to_string()),
                        preferred_username: Some("player@outlook.com".to_string()),
                    };
                    let jwt = sign_test_jwt(sign_kid, sign_pem, &claims);
                    let json = format!(
                        r#"{{"access_token":"ms-access-xyz","refresh_token":"ms-refresh-abc","id_token":"{jwt}","expires_in":3600}}"#
                    );
                    ("200 OK", "application/json", json)
                } else {
                    ("404 Not Found", "text/plain", "not found".to_string())
                };

                let resp = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    (base, jwks_hits)
}

#[test]
fn pkce_s256_and_authorize_url_enforce_query_mode_and_no_secret() {
    let p1 = generate_pkce_material().unwrap();
    let p2 = generate_pkce_material().unwrap();
    assert_eq!(p1.code_verifier.expose_secret().len(), 43);
    assert_eq!(p1.state.expose_secret().len(), 43);
    assert_eq!(p1.nonce.expose_secret().len(), 43);
    assert_ne!(p1.code_verifier.expose_secret(), p2.code_verifier.expose_secret());
    assert_ne!(p1.state.expose_secret(), p2.state.expose_secret());

    let expected_challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(p1.code_verifier.expose_secret().as_bytes()));
    assert_eq!(p1.code_challenge, expected_challenge);

    let url = build_authorize_url(
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize",
        MICROSOFT_CLIENT_ID,
        "http://localhost:51234",
        &p1,
    )
    .unwrap();
    assert!(url.contains("response_mode=query"));
    assert!(url.contains("code_challenge_method=S256"));
    assert!(url.contains(&format!("nonce={}", p1.nonce.expose_secret())));
    assert!(!url.contains("client_secret"));
}

#[tokio::test]
async fn oidc_discovery_rejects_wrong_issuer_and_non_https() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://127.0.0.1:{}", addr.port());

    tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 1024];
            let _ = sock.read(&mut buf).await;
            let body = r#"{"issuer":"https://login.microsoftonline.com/wrong-tenant/v2.0","authorization_endpoint":"https://example.com/auth","token_endpoint":"https://example.com/tok","jwks_uri":"https://example.com/keys"}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            let _ = sock.write_all(resp.as_bytes()).await;
        }
    });

    let mut validator = OidcValidator::for_test(
        format!("{base}/.well-known/openid-configuration"),
        EXPECTED_CONSUMERS_ISSUER.to_string(),
    );
    let client = reqwest::Client::new();
    let res = validator.get_discovery(&client).await;
    assert!(matches!(res, Err(X0uError::Auth(_))));

    // Production validator must reject non-HTTPS discovery URL
    let http_doc = super::oidc::OidcDiscoveryDoc {
        issuer: EXPECTED_CONSUMERS_ISSUER.to_string(),
        authorization_endpoint: "http://login.microsoftonline.com/auth".into(),
        token_endpoint: "https://login.microsoftonline.com/tok".into(),
        jwks_uri: "https://login.microsoftonline.com/keys".into(),
    };
    let strict = OidcValidator::new();
    assert!(matches!(
        strict.validate_discovery_doc(&http_doc),
        Err(X0uError::Auth(_))
    ));
}

#[tokio::test]
async fn jwt_validation_enforces_rs256_claims_nonce_and_jwks_rotation() {
    // Server starts with ONLY test-key-1, then rotates to include test-key-2 on 2nd /jwks call
    let (base, jwks_hits) = start_mock_oidc_server(true, "test-key-2", TEST_KEY_2_PEM, None).await;
    let client = reqwest::Client::new();
    let mut validator = OidcValidator::for_test(
        format!("{base}/.well-known/openid-configuration"),
        EXPECTED_CONSUMERS_ISSUER.to_string(),
    );

    let nonce = SecretString::new("nonce-abc-123");
    let valid_claims = IdTokenClaims {
        iss: EXPECTED_CONSUMERS_ISSUER.to_string(),
        aud: MICROSOFT_CLIENT_ID.to_string(),
        sub: "user-1".to_string(),
        exp: now_epoch() + 600,
        nbf: Some(now_epoch() - 10),
        iat: Some(now_epoch()),
        nonce: Some("nonce-abc-123".to_string()),
        name: Some("Player".to_string()),
        preferred_username: None,
    };

    // 1. Token signed with test-key-1 populates cache (1st /jwks call)
    let jwt1 = sign_test_jwt("test-key-1", TEST_KEY_1_PEM, &valid_claims);
    let decoded1 = validator
        .validate_id_token(&client, &jwt1, MICROSOFT_CLIENT_ID, &nonce)
        .await
        .expect("test-key-1 token should validate");
    assert_eq!(decoded1.sub, "user-1");
    assert_eq!(jwks_hits.load(Ordering::SeqCst), 1);

    // 2. Token signed with test-key-2 triggers rotation refresh (2nd /jwks call)
    let jwt2 = sign_test_jwt("test-key-2", TEST_KEY_2_PEM, &valid_claims);
    let decoded2 = validator
        .validate_id_token(&client, &jwt2, MICROSOFT_CLIENT_ID, &nonce)
        .await
        .expect("rotated test-key-2 token should validate after JWKS refresh");
    assert_eq!(decoded2.sub, "user-1");
    assert_eq!(jwks_hits.load(Ordering::SeqCst), 2);

    // 3. Unknown kid fails closed
    let unknown_kid_jwt = sign_test_jwt("unknown-kid", TEST_KEY_1_PEM, &valid_claims);
    assert!(validator
        .validate_id_token(&client, &unknown_kid_jwt, MICROSOFT_CLIENT_ID, &nonce)
        .await
        .is_err());

    // 4. Invalid signature (header says test-key-1, signed with test-key-2)
    let bad_sig_jwt = sign_test_jwt("test-key-1", TEST_KEY_2_PEM, &valid_claims);
    assert!(validator
        .validate_id_token(&client, &bad_sig_jwt, MICROSOFT_CLIENT_ID, &nonce)
        .await
        .is_err());

    // 5. Wrong issuer, wrong audience, expired exp, wrong nonce, alg=none
    let wrong_iss = sign_test_jwt("test-key-1", TEST_KEY_1_PEM, &IdTokenClaims {
        iss: "https://evil.example.com".into(),
        ..valid_claims.clone()
    });
    assert!(validator.validate_id_token(&client, &wrong_iss, MICROSOFT_CLIENT_ID, &nonce).await.is_err());

    let wrong_aud = sign_test_jwt("test-key-1", TEST_KEY_1_PEM, &IdTokenClaims {
        aud: "other-client-id".into(),
        ..valid_claims.clone()
    });
    assert!(validator.validate_id_token(&client, &wrong_aud, MICROSOFT_CLIENT_ID, &nonce).await.is_err());

    let expired = sign_test_jwt("test-key-1", TEST_KEY_1_PEM, &IdTokenClaims {
        exp: now_epoch() - 3600,
        ..valid_claims.clone()
    });
    assert!(validator.validate_id_token(&client, &expired, MICROSOFT_CLIENT_ID, &nonce).await.is_err());

    let wrong_nonce = SecretString::new("different-nonce");
    assert!(validator.validate_id_token(&client, &jwt1, MICROSOFT_CLIENT_ID, &wrong_nonce).await.is_err());

    #[derive(Serialize)]
    struct Dummy<'a> { sub: &'a str }
    let alg_none = encode(&Header::new(Algorithm::HS256), &Dummy { sub: "x" }, &EncodingKey::from_secret(b"s")).unwrap();
    assert!(validator.validate_id_token(&client, &alg_none, MICROSOFT_CLIENT_ID, &nonce).await.is_err());
}

#[tokio::test]
async fn loopback_validates_host_method_path_size_duplicates_state_and_favicon() {
    let expected_state = SecretString::new("state-xyz-123");

    // 1. Favicon ignored, then valid callback accepted
    let listener = LoopbackListener::bind_ipv4().await.unwrap();
    let port = listener.port();
    let state_clone = SecretString::new(expected_state.expose_secret());
    let (_tx, rx) = watch::channel(false);

    let client_task = tokio::spawn(async move {
        // Send favicon first
        let mut s1 = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s1.write_all(format!("GET /favicon.ico HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes()).await.unwrap();
        let mut r1 = [0u8; 256];
        let _ = s1.read(&mut r1).await;

        // Send valid callback
        let mut s2 = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s2.write_all(format!("GET /?code=auth-code-99&state=state-xyz-123 HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n").as_bytes()).await.unwrap();
        let mut r2 = [0u8; 512];
        let n = s2.read(&mut r2).await.unwrap();
        assert!(String::from_utf8_lossy(&r2[..n]).contains("200 OK"));
    });

    let code = listener.wait_for_code(&state_clone, Duration::from_secs(5), rx).await.unwrap();
    assert_eq!(code.expose_secret(), "auth-code-99");
    client_task.await.unwrap();

    // Helper for single rejected request
    async fn send_raw_and_expect_err(raw_req_fn: impl FnOnce(u16) -> String + Send + 'static) {
        let l = LoopbackListener::bind_ipv4().await.unwrap();
        let p = l.port();
        let (_tx, rx) = watch::channel(false);
        let st = SecretString::new("expected-state");
        let t = tokio::spawn(async move {
            let mut s = tokio::net::TcpStream::connect(("127.0.0.1", p)).await.unwrap();
            let req = raw_req_fn(p);
            let _ = s.write_all(req.as_bytes()).await;
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf).await;
        });
        assert!(l.wait_for_code(&st, Duration::from_secs(3), rx).await.is_err());
        t.await.unwrap();
    }

    // Bad Host header
    send_raw_and_expect_err(|_| "GET /?code=c&state=expected-state HTTP/1.1\r\nHost: evil.com\r\n\r\n".into()).await;
    // Wrong method
    send_raw_and_expect_err(|p| format!("POST /?code=c&state=expected-state HTTP/1.1\r\nHost: localhost:{p}\r\n\r\n")).await;
    // Wrong path
    send_raw_and_expect_err(|p| format!("GET /other?code=c&state=expected-state HTTP/1.1\r\nHost: localhost:{p}\r\n\r\n")).await;
    // Duplicate parameter
    send_raw_and_expect_err(|p| format!("GET /?code=a&code=b&state=expected-state HTTP/1.1\r\nHost: localhost:{p}\r\n\r\n")).await;
    // State mismatch
    send_raw_and_expect_err(|p| format!("GET /?code=a&state=wrong-state HTTP/1.1\r\nHost: localhost:{p}\r\n\r\n")).await;
    // Oversized request (> 8192 bytes)
    send_raw_and_expect_err(|p| format!("GET /?code={}&state=expected-state HTTP/1.1\r\nHost: localhost:{p}\r\n\r\n", "x".repeat(9000))).await;
}

#[tokio::test]
async fn loopback_supports_timeout_and_cancellation_and_full_mock_flow() {
    // 1. Timeout
    let l1 = LoopbackListener::bind_ipv4().await.unwrap();
    let (_tx1, rx1) = watch::channel(false);
    let st = SecretString::new("s");
    assert!(l1.wait_for_code(&st, Duration::from_millis(50), rx1).await.is_err());

    // 2. Cancellation
    let l2 = LoopbackListener::bind_ipv4().await.unwrap();
    let (tx2, rx2) = watch::channel(false);
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(30)).await;
        let _ = tx2.send(true);
    });
    assert!(l2.wait_for_code(&st, Duration::from_secs(5), rx2).await.is_err());

    // 3. Full mocked OAuth flow (discovery -> authorize URL -> loopback callback -> /token -> RS256 ID token)
    let nonce_holder: Arc<tokio::sync::Mutex<Option<String>>> = Arc::new(tokio::sync::Mutex::new(None));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mock_addr = listener.local_addr().unwrap();
    let mock_base = format!("http://127.0.0.1:{}", mock_addr.port());
    let mock_base_srv = mock_base.clone();
    let nonce_srv = Arc::clone(&nonce_holder);

    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else { break; };
            let b = mock_base_srv.clone();
            let nh = Arc::clone(&nonce_srv);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let (status, body) = if first.starts_with("GET /.well-known/openid-configuration") {
                    ("200 OK", format!(r#"{{"issuer":"{EXPECTED_CONSUMERS_ISSUER}","authorization_endpoint":"{b}/authorize","token_endpoint":"{b}/token","jwks_uri":"{b}/jwks"}}"#))
                } else if first.starts_with("GET /jwks") {
                    ("200 OK", format!(r#"{{"keys":[{{"kid":"test-key-1","kty":"RSA","use":"sig","alg":"RS256","n":"{TEST_KEY_1_N}","e":"{TEST_KEY_1_E}"}}]}}"#))
                } else if first.starts_with("POST /token") {
                    let nonce = nh.lock().await.clone().unwrap();
                    let claims = IdTokenClaims {
                        iss: EXPECTED_CONSUMERS_ISSUER.to_string(),
                        aud: MICROSOFT_CLIENT_ID.to_string(),
                        sub: "msa-e2e-user".to_string(),
                        exp: now_epoch() + 3600,
                        nbf: Some(now_epoch() - 5),
                        iat: Some(now_epoch()),
                        nonce: Some(nonce),
                        name: Some("E2E User".to_string()),
                        preferred_username: Some("e2e@outlook.com".to_string()),
                    };
                    let jwt = sign_test_jwt("test-key-1", TEST_KEY_1_PEM, &claims);
                    ("200 OK", format!(r#"{{"access_token":"at-1","refresh_token":"rt-1","id_token":"{jwt}","expires_in":3600}}"#))
                } else {
                    ("404 Not Found", "not found".into())
                };
                let resp = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ = sock.write_all(resp.as_bytes()).await;
            });
        }
    });

    struct MockBrowser {
        nonce_holder: Arc<tokio::sync::Mutex<Option<String>>>,
    }
    impl BrowserOpener for MockBrowser {
        fn open_external_url(&self, auth_url: &str) -> X0uResult<()> {
            let parsed = url::Url::parse(auth_url).unwrap();
            let mut redirect_uri = String::new();
            let mut state = String::new();
            let mut nonce = String::new();
            for (k, v) in parsed.query_pairs() {
                match k.as_ref() {
                    "redirect_uri" => redirect_uri = v.into_owned(),
                    "state" => state = v.into_owned(),
                    "nonce" => nonce = v.into_owned(),
                    _ => {}
                }
            }
            let nh = Arc::clone(&self.nonce_holder);
            tokio::spawn(async move {
                *nh.lock().await = Some(nonce);
                let redir = url::Url::parse(&redirect_uri).unwrap();
                let port = redir.port().unwrap();
                let mut s = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
                let req = format!("GET /?code=mock-auth-code&state={state} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n");
                let _ = s.write_all(req.as_bytes()).await;
            });
            Ok(())
        }
    }

    let manager = AuthManager::for_test(
        MICROSOFT_CLIENT_ID,
        format!("{mock_base}/.well-known/openid-configuration"),
        EXPECTED_CONSUMERS_ISSUER.to_string(),
    );
    let browser = MockBrowser { nonce_holder };
    let res = manager
        .authenticate_with_timeout(&browser, Duration::from_secs(5))
        .await
        .expect("full mocked OAuth flow should succeed");
    assert_eq!(res.claims.sub, "msa-e2e-user");
    assert_eq!(res.access_token.expose_secret(), "at-1");
    assert_eq!(res.refresh_token.unwrap().expose_secret(), "rt-1");
}
