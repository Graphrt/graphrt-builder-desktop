//! The OS keychain (macOS Keychain, Windows Credential Manager, the Secret Service on
//! Linux) as the desktop app's [`SecretStore`].

use std::fmt;

use super::{SecretStore, SecretStoreError};
use crate::error::CredentialStoreProblem;

/// Opens the keychain entry of `(service, account)`.
pub type OpenKeychainEntry = fn(&str, &str) -> keyring::Result<keyring::Entry>;

/// The OS keychain: one entry per account under `service`.
pub struct Keychain {
    service: String,
    /// `keyring::Entry::new` in the app; tests swap in a keychain that fails the way a
    /// broken one does.
    open_entry: OpenKeychainEntry,
}

impl Keychain {
    pub fn new(service: &str, open_entry: OpenKeychainEntry) -> Self {
        Self { service: service.to_owned(), open_entry }
    }

    /// The stored value of `account`, or `None` when there is none. A keychain that
    /// cannot hold anything yet (see [`CredentialStoreProblem::holds_no_secrets`]) has
    /// none either, so what needs no key keeps working there.
    fn read_entry(&self, account: &str) -> keyring::Result<Option<String>> {
        match (self.open_entry)(&self.service, account)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(error) if is_absent(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Saves or replaces the value of `account`.
    fn save_entry(&self, account: &str, value: &str) -> keyring::Result<()> {
        (self.open_entry)(&self.service, account)?.set_password(value)
    }

    /// Removes the value of `account`; succeeds if none was stored.
    fn delete_entry(&self, account: &str) -> keyring::Result<()> {
        match (self.open_entry)(&self.service, account)?.delete_credential() {
            Err(error) if is_absent(&error) => Ok(()),
            result => result,
        }
    }
}

/// Whether a read or delete failed only because nothing is stored: no such entry, or a
/// keychain that holds no secrets at all (logged once, since every read hits it).
fn is_absent(error: &keyring::Error) -> bool {
    if matches!(error, keyring::Error::NoEntry) {
        return true;
    }
    match credential_store_problem(error) {
        Some(problem) if problem.holds_no_secrets() => {
            static LOGGED: std::sync::Once = std::sync::Once::new();
            LOGGED.call_once(|| log::warn!("treating every key as not set: {} ({error})", problem.message()));
            true
        }
        _ => false,
    }
}

/// Why the Secret Service (Linux) cannot be used, if `error` is one of the known cases.
///
/// `keyring` reports them as generic storage failures wrapping the D-Bus client's error:
/// - no default collection: looking up an entry that does not exist falls back to the
///   default collection, and saving creates the item there (`NoResult`);
/// - no secret service, or no session bus to reach one (`ServiceUnknown` and the like);
/// - a locked collection, or an unlock prompt the user dismissed.
#[cfg(target_os = "linux")]
fn credential_store_problem(error: &keyring::Error) -> Option<CredentialStoreProblem> {
    use dbus_secret_service::Error as SecretServiceError;

    /// D-Bus errors that mean nothing answers on the secret service name, or there is no bus.
    const NOT_RUNNING_DBUS_ERRORS: [&str; 5] = [
        "org.freedesktop.DBus.Error.ServiceUnknown",
        "org.freedesktop.DBus.Error.NameHasNoOwner",
        "org.freedesktop.DBus.Error.FileNotFound",
        "org.freedesktop.DBus.Error.NoServer",
        "org.freedesktop.DBus.Error.NotSupported",
    ];

    let (keyring::Error::NoStorageAccess(source) | keyring::Error::PlatformFailure(source)) = error else {
        return None;
    };
    match source.downcast_ref::<SecretServiceError>()? {
        SecretServiceError::NoResult => Some(CredentialStoreProblem::NoDefaultKeyring),
        SecretServiceError::Locked | SecretServiceError::Prompt => Some(CredentialStoreProblem::Locked),
        SecretServiceError::Unavailable => Some(CredentialStoreProblem::NotRunning),
        SecretServiceError::Dbus(dbus_error) => {
            let name = dbus_error.name()?;
            let not_running =
                NOT_RUNNING_DBUS_ERRORS.contains(&name) || name.starts_with("org.freedesktop.DBus.Error.Spawn.");
            not_running.then_some(CredentialStoreProblem::NotRunning)
        }
        _ => None,
    }
}

/// macOS Keychain and Windows Credential Manager are always there; their failures stay
/// plain credential store errors.
#[cfg(not(target_os = "linux"))]
fn credential_store_problem(_error: &keyring::Error) -> Option<CredentialStoreProblem> {
    None
}

impl fmt::Debug for Keychain {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("Keychain").field("service", &self.service).finish()
    }
}

/// Never includes the value: `keyring::Error`'s `Display` does not show passwords.
fn store_error(error: &keyring::Error) -> SecretStoreError {
    SecretStoreError { message: error.to_string(), problem: credential_store_problem(error) }
}

impl SecretStore for Keychain {
    fn read(&self, account: &str) -> Result<Option<String>, SecretStoreError> {
        self.read_entry(account).map_err(|error| store_error(&error))
    }

    fn save(&self, account: &str, value: &str) -> Result<(), SecretStoreError> {
        self.save_entry(account, value).map_err(|error| store_error(&error))
    }

    fn delete(&self, account: &str) -> Result<(), SecretStoreError> {
        self.delete_entry(account).map_err(|error| store_error(&error))
    }
}
