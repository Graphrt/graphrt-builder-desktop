//! Graphrt Studio's [`SecretStore`]: keys and secrets sealed in one file on the server's
//! data volume, the way `graphrt-console` keeps the secrets of served workflows.
//!
//! - Each value is sealed with AES-256-GCM under a key derived (HKDF-SHA256) from the
//!   server's secret (`STUDIO_SECRETS_KEY`, at least 32 characters), with a fresh random
//!   nonce and the account name as associated data, so a sealed value cannot be moved to
//!   another account.
//! - The file also holds a fingerprint of the key, so a wrong key is reported when the
//!   store opens instead of failing value by value.
//! - Writes go to a temporary file that replaces the old one (owner-only permissions), so a
//!   crash never leaves half a file.
//!
//! Values never appear in `Debug`, logs or errors.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};

use super::{SecretStore, SecretStoreError};

/// The shortest server secret accepted.
pub const MIN_SECRET_LENGTH: usize = 32;
/// The file name in the data folder.
pub const SEALED_FILE_NAME: &str = "secrets.sealed.json";
/// The longest value, in bytes.
const MAX_VALUE_BYTES: usize = 256 * 1024;
const AAD_PREFIX: &str = "graphrt-studio-secret:";
const HKDF_SALT: &[u8] = b"graphrt-studio";

/// 32 bytes derived from `secret` for `purpose` (HKDF-SHA256): the sealing key, the session
/// cookie key, a fingerprint. Different purposes give unrelated keys.
///
/// @throws SecretStoreError - when `secret` is shorter than [`MIN_SECRET_LENGTH`]
pub fn derive_key(secret: &str, purpose: &str) -> Result<[u8; 32], SecretStoreError> {
    if secret.chars().count() < MIN_SECRET_LENGTH {
        return Err(SecretStoreError::new(format!(
            "the server secret must be at least {MIN_SECRET_LENGTH} characters long"
        )));
    }
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, HKDF_SALT);
    let info = [purpose.as_bytes()];
    let pseudo_random_key = salt.extract(secret.as_bytes());
    let okm = pseudo_random_key.expand(&info, Len32).map_err(|_| SecretStoreError::new("could not derive a key"))?;
    let mut key = [0_u8; 32];
    okm.fill(&mut key).map_err(|_| SecretStoreError::new("could not derive a key"))?;
    Ok(key)
}

/// HKDF output length: 32 bytes.
struct Len32;

impl hkdf::KeyType for Len32 {
    fn len(&self) -> usize {
        32
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Sealed {
    nonce: String,
    ciphertext: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SealedFile {
    key_fingerprint: Option<String>,
    #[serde(default)]
    secrets: BTreeMap<String, Sealed>,
}

/// The sealed file and its key.
pub struct SealedStore {
    path: PathBuf,
    key: LessSafeKey,
    fingerprint: String,
    random: SystemRandom,
    /// The file as last written; every change rewrites it.
    file: Mutex<SealedFile>,
}

impl fmt::Debug for SealedStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.file.lock().map(|file| file.secrets.len()).unwrap_or_default();
        formatter.debug_struct("SealedStore").field("path", &self.path).field("secrets", &count).finish()
    }
}

impl SealedStore {
    /// Opens (or starts) the store at `path` with the server secret `secret`.
    ///
    /// @throws SecretStoreError - when the secret is too short, the file cannot be read or
    ///         parsed, or it was sealed with another key
    pub fn open(path: &Path, secret: &str) -> Result<Self, SecretStoreError> {
        let key_bytes = derive_key(secret, "secrets-store-v1")?;
        let fingerprint_bytes = derive_key(secret, "secrets-store-v1-fingerprint")?;
        let fingerprint = fingerprint_bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
        let unbound = UnboundKey::new(&AES_256_GCM, &key_bytes)
            .map_err(|_| SecretStoreError::new("could not set up the secret store key"))?;
        let file = match std::fs::read(path) {
            Ok(bytes) => serde_json::from_slice::<SealedFile>(&bytes)
                .map_err(|error| SecretStoreError::new(format!("{} is not a secret store: {error}", path.display())))?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => SealedFile::default(),
            Err(error) => {
                return Err(SecretStoreError::new(format!("could not read {}: {error}", path.display())));
            }
        };
        if let Some(stored) = &file.key_fingerprint {
            if *stored != fingerprint && !file.secrets.is_empty() {
                return Err(SecretStoreError::new(format!(
                    "{} was sealed with another key: set the same STUDIO_SECRETS_KEY as before",
                    path.display()
                )));
            }
        }
        Ok(Self {
            path: path.to_owned(),
            key: LessSafeKey::new(unbound),
            fingerprint,
            random: SystemRandom::new(),
            file: Mutex::new(file),
        })
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, SealedFile>, SecretStoreError> {
        self.file.lock().map_err(|_| SecretStoreError::new("secret store lock poisoned"))
    }

    fn seal(&self, account: &str, value: &str) -> Result<Sealed, SecretStoreError> {
        let mut nonce_bytes = [0_u8; NONCE_LEN];
        self.random.fill(&mut nonce_bytes).map_err(|_| SecretStoreError::new("no random numbers"))?;
        let mut in_out = value.as_bytes().to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce_bytes),
                Aad::from(aad(account).as_bytes()),
                &mut in_out,
            )
            .map_err(|_| SecretStoreError::new("could not seal the value"))?;
        Ok(Sealed { nonce: STANDARD.encode(nonce_bytes), ciphertext: STANDARD.encode(in_out) })
    }

    fn open_sealed(&self, account: &str, sealed: &Sealed) -> Result<String, SecretStoreError> {
        let broken = || SecretStoreError::new(format!("the stored value of {account} cannot be read"));
        let nonce_bytes: [u8; NONCE_LEN] =
            STANDARD.decode(&sealed.nonce).ok().and_then(|bytes| bytes.try_into().ok()).ok_or_else(broken)?;
        let mut in_out = STANDARD.decode(&sealed.ciphertext).map_err(|_| broken())?;
        let plain = self
            .key
            .open_in_place(Nonce::assume_unique_for_key(nonce_bytes), Aad::from(aad(account).as_bytes()), &mut in_out)
            .map_err(|_| broken())?;
        String::from_utf8(plain.to_vec()).map_err(|_| broken())
    }

    /// Writes `file` next to the store, then replaces the store with it.
    fn write(&self, file: &SealedFile) -> Result<(), SecretStoreError> {
        let failed =
            |error: std::io::Error| SecretStoreError::new(format!("could not write {}: {error}", self.path.display()));
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(failed)?;
        }
        let bytes = serde_json::to_vec_pretty(file)
            .map_err(|error| SecretStoreError::new(format!("could not encode the secret store: {error}")))?;
        let temporary = self.path.with_extension(format!("tmp-{}", uuid::Uuid::new_v4()));
        write_private(&temporary, &bytes).map_err(failed)?;
        std::fs::rename(&temporary, &self.path).map_err(|error| {
            let _removed = std::fs::remove_file(&temporary);
            failed(error)
        })
    }
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

fn aad(account: &str) -> String {
    format!("{AAD_PREFIX}{account}")
}

impl SecretStore for SealedStore {
    fn read(&self, account: &str) -> Result<Option<String>, SecretStoreError> {
        let file = self.lock()?;
        match file.secrets.get(account) {
            Some(sealed) => self.open_sealed(account, sealed).map(Some),
            None => Ok(None),
        }
    }

    fn save(&self, account: &str, value: &str) -> Result<(), SecretStoreError> {
        if value.len() > MAX_VALUE_BYTES {
            return Err(SecretStoreError::new(format!("the value of {account} is too long")));
        }
        let sealed = self.seal(account, value)?;
        let mut file = self.lock()?;
        let mut next = file.clone();
        next.key_fingerprint = Some(self.fingerprint.clone());
        next.secrets.insert(account.to_owned(), sealed);
        self.write(&next)?;
        *file = next;
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), SecretStoreError> {
        let mut file = self.lock()?;
        if !file.secrets.contains_key(account) {
            return Ok(());
        }
        let mut next = file.clone();
        next.secrets.remove(account);
        self.write(&next)?;
        *file = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ01";

    fn store_in(dir: &Path) -> SealedStore {
        SealedStore::open(&dir.join(SEALED_FILE_NAME), SECRET).unwrap()
    }

    #[test]
    fn values_round_trip_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_in(dir.path());
        assert_eq!(store.read("openai").unwrap(), None);
        store.save("openai", "sk-value").unwrap();
        store.save("env:TOKEN", "t").unwrap();
        assert_eq!(store.read("openai").unwrap().as_deref(), Some("sk-value"));
        let reopened = store_in(dir.path());
        assert_eq!(reopened.read("openai").unwrap().as_deref(), Some("sk-value"));
        reopened.delete("openai").unwrap();
        reopened.delete("never-set").unwrap();
        assert_eq!(store_in(dir.path()).read("openai").unwrap(), None);
        assert_eq!(store_in(dir.path()).read("env:TOKEN").unwrap().as_deref(), Some("t"));
    }

    #[test]
    fn the_file_never_holds_the_value() {
        let dir = tempfile::tempdir().unwrap();
        store_in(dir.path()).save("openai", "sk-very-secret-value").unwrap();
        let text = std::fs::read_to_string(dir.path().join(SEALED_FILE_NAME)).unwrap();
        assert!(!text.contains("sk-very-secret-value"), "{text}");
        assert!(!format!("{:?}", store_in(dir.path())).contains("sk-very"));
    }

    #[test]
    fn another_key_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        store_in(dir.path()).save("openai", "v").unwrap();
        let other = SealedStore::open(&dir.path().join(SEALED_FILE_NAME), &SECRET.replace('0', "9"));
        assert!(other.unwrap_err().message.contains("another key"));
    }

    #[test]
    fn a_value_cannot_move_to_another_account() {
        let dir = tempfile::tempdir().unwrap();
        let store = store_in(dir.path());
        store.save("a", "value-of-a").unwrap();
        let mut file = store.lock().unwrap().clone();
        let sealed = file.secrets.get("a").cloned().unwrap();
        file.secrets.insert("b".into(), sealed);
        store.write(&file).unwrap();
        let reopened = store_in(dir.path());
        assert!(reopened.read("b").is_err());
        assert_eq!(reopened.read("a").unwrap().as_deref(), Some("value-of-a"));
    }

    #[test]
    fn short_secrets_are_refused_and_purposes_differ() {
        assert!(derive_key("short", "x").is_err());
        assert_ne!(derive_key(SECRET, "a").unwrap(), derive_key(SECRET, "b").unwrap());
        assert_eq!(derive_key(SECRET, "a").unwrap(), derive_key(SECRET, "a").unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        store_in(dir.path()).save("a", "v").unwrap();
        let mode = std::fs::metadata(dir.path().join(SEALED_FILE_NAME)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
