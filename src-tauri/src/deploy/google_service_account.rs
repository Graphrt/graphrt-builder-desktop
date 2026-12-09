//! A Google Cloud service account as the way a server signs in to Google (Graphrt Studio).
//!
//! The Desktop signs in with a person's Google account in a browser on the same computer
//! ([`super::google_cloud`]). A hosted server has no such browser, so the owner of the team gives a
//! **service account key** (the JSON file Google Cloud makes under IAM, Service accounts, Keys). The
//! key is kept sealed with the other team secrets, and each deploy exchanges it for an access token
//! of one hour (the OAuth 2.0 JWT bearer grant: a JWT signed with the key, sent to the token
//! endpoint). Nothing but that token goes to the graphrt tools, in `GOOGLE_OAUTH_ACCESS_TOKEN`,
//! exactly as with a signed-in person.
//!
//! The signing needs `ring`, which only the `studio` build carries; the desktop app says it is not
//! available there.

use serde::{Deserialize, Serialize};

use super::google_cloud::{CLOUD_PLATFORM_SCOPE, TOKEN_URL};
use crate::error::{AppError, AppResult};

/// What is kept sealed for a service account (the whole value is the secret).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceAccountKey {
    /// Always `google_service_account`, so it is told apart from a person's sign in.
    pub kind: String,
    pub client_email: String,
    pub private_key: String,
    pub project_id: Option<String>,
}

impl std::fmt::Debug for ServiceAccountKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ServiceAccountKey").field("client_email", &self.client_email).finish_non_exhaustive()
    }
}

pub const SERVICE_ACCOUNT_KIND: &str = "google_service_account";

/// The key file Google makes, as far as this needs it.
#[derive(Deserialize)]
struct KeyFile {
    #[serde(rename = "type")]
    kind: Option<String>,
    client_email: Option<String>,
    private_key: Option<String>,
    project_id: Option<String>,
}

const NOT_A_KEY_FILE: &str = "This is not a Google Cloud service account key. In Google Cloud open IAM, Service \
    accounts, pick the account, then Keys, Add key, JSON, and paste the whole file here";

impl ServiceAccountKey {
    /// Reads the JSON file as Google made it.
    ///
    /// # Errors
    /// `InvalidInput` with a plain sentence when it is not a service account key.
    pub fn from_key_file(text: &str) -> AppResult<Self> {
        let file: KeyFile =
            serde_json::from_str(text.trim()).map_err(|_| AppError::InvalidInput(NOT_A_KEY_FILE.into()))?;
        let (Some(client_email), Some(private_key)) = (file.client_email, file.private_key) else {
            return Err(AppError::InvalidInput(NOT_A_KEY_FILE.into()));
        };
        if file.kind.as_deref() != Some("service_account") || !client_email.contains('@') {
            return Err(AppError::InvalidInput(NOT_A_KEY_FILE.into()));
        }
        let key = Self {
            kind: SERVICE_ACCOUNT_KIND.into(),
            client_email: client_email.trim().to_owned(),
            private_key,
            project_id: file.project_id.filter(|project| !project.trim().is_empty()),
        };
        // A key that cannot sign is refused now, not at the first deploy.
        key.sign(b"check")?;
        Ok(key)
    }

    /// The stored JSON, or `None` for anything else (a person's sign in).
    pub fn from_stored(stored: &str) -> Option<Self> {
        serde_json::from_str::<Self>(stored).ok().filter(|key| key.kind == SERVICE_ACCOUNT_KIND)
    }

    /// "Service account graphrt@acme.iam.gserviceaccount.com".
    pub fn summary(&self) -> String {
        format!("Service account {}", self.client_email)
    }

    /// The signed JWT the token endpoint trades for an access token.
    ///
    /// @param now_seconds - the time in seconds since 1970 (i64)
    pub fn assertion(&self, now_seconds: i64) -> AppResult<String> {
        use base64::engine::general_purpose::URL_SAFE_NO_PAD;
        use base64::Engine as _;
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","typ":"JWT"}"#);
        // Issued a minute back: Google refuses a token from the future if clocks differ.
        let claims = serde_json::json!({
            "iss": self.client_email,
            "scope": CLOUD_PLATFORM_SCOPE,
            "aud": TOKEN_URL,
            "iat": now_seconds - 60,
            "exp": now_seconds + 3000,
        });
        let signing_input = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
        let signature = self.sign(signing_input.as_bytes())?;
        Ok(format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(signature)))
    }

    #[cfg(feature = "studio")]
    fn sign(&self, message: &[u8]) -> AppResult<Vec<u8>> {
        use base64::Engine as _;
        use ring::rand::SystemRandom;
        use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
        let bad = || AppError::InvalidInput("The private key in this file cannot be used. Make a new JSON key".into());
        let text = self.private_key.replace("\\n", "\n");
        let mut label = None;
        let mut body = String::new();
        for line in text.lines().map(str::trim) {
            if let Some(rest) = line.strip_prefix("-----BEGIN ") {
                label = rest.strip_suffix("-----").map(str::to_owned);
            } else if !line.starts_with("-----") {
                body.push_str(line);
            }
        }
        let der = base64::engine::general_purpose::STANDARD.decode(body.as_bytes()).map_err(|_| bad())?;
        let pair = match label.as_deref() {
            Some("RSA PRIVATE KEY") => RsaKeyPair::from_der(&der),
            Some("PRIVATE KEY") => RsaKeyPair::from_pkcs8(&der),
            _ => return Err(bad()),
        }
        .map_err(|_| bad())?;
        let mut signature = vec![0_u8; pair.public().modulus_len()];
        pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), message, &mut signature).map_err(|_| bad())?;
        Ok(signature)
    }

    #[cfg(not(feature = "studio"))]
    fn sign(&self, _message: &[u8]) -> AppResult<Vec<u8>> {
        Err(AppError::InvalidInput("A service account key is used by Graphrt Studio, not by the desktop app".into()))
    }
}

/// The form of the token request for a signed assertion.
pub fn token_form(assertion: &str) -> Vec<(String, String)> {
    vec![
        ("grant_type".to_owned(), "urn:ietf:params:oauth:grant-type:jwt-bearer".to_owned()),
        ("assertion".to_owned(), assertion.to_owned()),
    ]
}

/// A key file of a throwaway key, for tests here and of the deploy service.
#[cfg(all(test, feature = "studio"))]
pub(crate) fn test_key_file(client_email: &str) -> String {
    let label = ["RSA", "PRIVATE", "KEY"].join(" ");
    let der = tests::TEST_KEY_DER;
    serde_json::json!({
        "type": "service_account",
        "project_id": "acme-agents",
        "client_email": client_email,
        "private_key": format!("-----BEGIN {label}-----\n{der}\n-----END {label}-----\n"),
    })
    .to_string()
}

#[cfg(all(test, feature = "studio"))]
mod tests {
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use base64::Engine as _;

    use super::*;

    /// A throwaway 2048 bit key made for tests (it protects nothing).
    pub(super) const TEST_KEY_DER: &str = "MIIEogIBAAKCAQEA1tLIYCtSjMF0t3u19Cw2QzX/P5kcAnZ5F3LUFg9TUkJ8KWpZIDifwtFt1bOm1wAKatrfNWXDfukm5EaKTDqkAEFQXsAMEc9JXPsW4lZsYWnAHeCEV/AbaL5b6XSWRpP6CK4MYGqZPVsy78kuYshW9qezAhg+7RD6JzctXz+F8otg8yltFF6IHc17AGwv3kWN2FLjwApIhUbDv5tsHVH7yIgLyXoz9zca+TDU2GUYgm26u3eRKesVaIHpw/0XN+9FcKeilrqmV6t8X37s3WxEhkIy1iVSGfiU8cFdTfSPcNc/nPBh41bMtB4FM97Q2qUFsDJNEaiI9hTqBzLxeKq0MQIDAQABAoIBAAFTOe63STiCtcrwOF1cUIXqL+mKkUU9QzvAfVJRYMOjDIDZCDlegSG1k66PY3yyxPE02GJfjABmuj9qdq/1czfMTbaX6JHuMppYrrIdiBYOAwXAxFyxjZl1PmVJMLM7QmhEwcLA3XFbFwxG9UsE9638OYJ3pUb57Qk7KT0/3RywX92kEslQ/dp0OIkBHFCxFJD0c80cB417vEXWYrxdmdUjv4EdjQXHP9UjG30n9NnhwLn9eN41c/pgN7em1Ocst8SfVK76ZUE9K8tlm4toTgrCpQ0T6lHT4HzZtpqBpR5AKP6/JLvxcRA2G1nbTE2DAsvRBsMrTrc4cKD2lGS7fLUCgYEA9lzyk+ySVsmZ3NkV6rQ3/yFUasNv6dNvYDHGJwGgTdre1AEtaRJD3KXv4L2e5Zboc0b7tP7RCeG6G1ZmifNih5SFKO4syLA2YVCbiIr7xLCwTaPXfrYjHyOhOjIP3/i5fi7rmpuCnGcWFTHS05FC2WM81dgcAVkoDbHnksDOVRsCgYEA3zoAAnJPK8mTtYyYCOHma+fnl+hkXrPhdfw6CT66n5/JwuW3mR6WaSG5sXHnenPZJnktYdFL/KEzNYowKLbUyaIv92sI1Ez+6+w4/q3KEuzSykrGl5B3nMdatgmbfGQgVkNaFTFDci0e1yl9EjVOh4DhgAfy9JYsCShiEgj7zKMCgYBDIXywNiyCHZkhhr3kIIuJp8la9jpOmuCkc6utAVJvJI7HcjKviNyZCVZeBQ2BPifFEbiQz0aizLFrtZVnTbyxeRT33D6zyOBokBBxmn2UURkZbuXPj03utETAmNeejiXtbleg33MtryFjURpDsDdpCROQqbyn2WWCpdGWOZd/tQKBgDZCaOIvWuMv2kGU7ReroVC1S+v2xv7mBnWhW5IHt2E5e9dt8xS7BKCFXBevsi5nnm7loYxXTXsYy9PFxTMATfS9AZ/IWpsQJB7AipINOEMlYY9eYatRqGFpa7k32J2B0QJm2KyyDszf/tEZ+pbEclQplaaDSCD/p7CKKlxr5pi1AoGAR/MhO6F84Io4hVdNfoC09lsT2PcXmqVZERXpGknXdP0U5sw9trSPlDEyKKc2gKepsdJ21sUWqP9BdW49O4I9Q4TVflzhsmBHEoJk8XVXa4+1ExpHJilrMBXFagA893ibM6tpFsQS6Pqs1dy+B40J0XuJE1si05XsEzRsXn1kX7w=";

    fn key_file(client_email: &str) -> String {
        test_key_file(client_email)
    }

    #[test]
    fn a_key_file_becomes_a_key_that_can_sign_and_never_shows_its_secret() {
        let key = ServiceAccountKey::from_key_file(&key_file("graphrt@acme-agents.iam.gserviceaccount.com")).unwrap();
        assert_eq!(key.project_id.as_deref(), Some("acme-agents"));
        assert_eq!(key.summary(), "Service account graphrt@acme-agents.iam.gserviceaccount.com");
        assert!(!format!("{key:?}").contains(TEST_KEY_DER));
        let stored = serde_json::to_string(&key).unwrap();
        assert_eq!(ServiceAccountKey::from_stored(&stored), Some(key));
        assert_eq!(ServiceAccountKey::from_stored(r#"{"kind":"google_sign_in","refreshToken":"x"}"#), None);
    }

    #[test]
    fn the_assertion_is_a_short_jwt_for_the_token_endpoint_signed_with_the_key() {
        let key = ServiceAccountKey::from_key_file(&key_file("graphrt@acme-agents.iam.gserviceaccount.com")).unwrap();
        let assertion = key.assertion(1_800_000_000).unwrap();
        let parts: Vec<&str> = assertion.split('.').collect();
        assert_eq!(parts.len(), 3);
        let claims: serde_json::Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert_eq!(claims["iss"], "graphrt@acme-agents.iam.gserviceaccount.com");
        assert_eq!(claims["aud"], TOKEN_URL);
        assert_eq!(claims["scope"], CLOUD_PLATFORM_SCOPE);
        assert!(claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap() <= 3600, "{claims}");
        // The signature is RS256 over the first two parts, checked with the public key.
        let der = STANDARD.decode(TEST_KEY_DER).unwrap();
        let pair = ring::signature::RsaKeyPair::from_der(&der).unwrap();
        let public = ring::signature::UnparsedPublicKey::new(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            pair.public().as_ref().to_vec(),
        );
        public
            .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &URL_SAFE_NO_PAD.decode(parts[2]).unwrap())
            .unwrap();
        let form = token_form(&assertion);
        assert_eq!(form[0].1, "urn:ietf:params:oauth:grant-type:jwt-bearer");
    }

    #[test]
    fn a_file_that_is_not_a_service_account_key_is_refused_in_plain_words() {
        for bad in [
            "",
            "not json",
            r#"{"type":"authorized_user","client_email":"a@b.c","private_key":"x"}"#,
            r#"{"type":"service_account","client_email":"nope","private_key":"x"}"#,
            r#"{"type":"service_account","client_email":"a@b.iam.gserviceaccount.com"}"#,
        ] {
            let error = ServiceAccountKey::from_key_file(bad).unwrap_err().to_string();
            assert!(error.contains("service account key"), "{bad}: {error}");
        }
        let broken = key_file("a@b.iam.gserviceaccount.com").replace("MIIEogIB", "AAAAAAAA");
        assert!(ServiceAccountKey::from_key_file(&broken).unwrap_err().to_string().contains("cannot be used"));
    }
}
