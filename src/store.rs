//! Where the API token is kept: the one seam that knows.
//!
//! awin keeps one secret, the Publisher API token, in its vault
//! (`pk_cli_auth::vault`, cli-common DESIGN.md §2.5): an encrypted owner-only
//! file under `~/.config/awin/vault/`, sealed with one key, the keychain item
//! `vault-key` in `piekstra.awin`. A run with nothing stored reads no
//! keychain item at all.
//!
//! [`TOKEN_ENV`] overrides the vault for one run (an MCP bundle, CI, `op run
//! --`): environment before keychain, as the family's precedence says.
//!
//! [`KEYCHAIN_SERVICE_ENV`] is for the tests and the smoke run: while it is
//! set, the vault is under `$XDG_CONFIG_HOME/awin/vault`, which must then be
//! set, and its key is a file beside it ([`TestFileKeys`]), not a keychain
//! item. No test reads or writes the keychain.

use std::path::PathBuf;
use std::sync::Arc;

use pk_cli_auth::vault::{self, KeyStore, Vault};
use pk_cli_core::{CliError, Reason};
use pk_cli_secrets::Secret;

use crate::BIN;

/// Names the keychain service holding the vault's key instead of
/// `piekstra.awin`, and moves the vault under `$XDG_CONFIG_HOME`. For the
/// tests and the smoke run only.
pub const KEYCHAIN_SERVICE_ENV: &str = "AWIN_KEYCHAIN_SERVICE";

/// The API token for one run, read before the vault.
pub const TOKEN_ENV: &str = "AWIN_TOKEN";

/// The vault entry holding the API token.
pub const TOKEN: &str = "api-token";

/// Where a token came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Env,
    Vault,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Env => "env",
            Source::Vault => "keychain",
        }
    }
}

/// awin's vault.
#[derive(Clone)]
pub struct Store {
    vault: Arc<Vault>,
}

impl Store {
    /// The store every command uses: the vault of `piekstra.awin`, or with
    /// [`KEYCHAIN_SERVICE_ENV`] a test's.
    pub fn open() -> Result<Store, CliError> {
        let vault = if hermetic() {
            let dir = test_vault_dir()?;
            Vault::new(
                TestFileKeys {
                    dir: dir.with_file_name("test-keys"),
                },
                dir,
            )
        } else {
            Vault::for_binary(BIN)?
        };
        Ok(Store {
            vault: Arc::new(vault),
        })
    }

    /// A store over `vault`: the unit tests' in-memory one.
    pub fn with_vault(vault: Vault) -> Store {
        Store {
            vault: Arc::new(vault),
        }
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    /// Whether a token is stored, read without the key (no keychain read).
    pub fn has_token(&self) -> Result<bool, CliError> {
        self.vault.contains(TOKEN)
    }

    /// The stored token, `None` when there is none.
    pub fn token(&self) -> Result<Option<Secret>, CliError> {
        self.vault.get(TOKEN).map_err(remedied)
    }

    pub fn set_token(&self, token: &Secret) -> Result<(), CliError> {
        self.vault.put(TOKEN, token).map_err(remedied)
    }

    /// Remove the token; whether there was one. Reads no keychain item.
    pub fn delete_token(&self) -> Result<bool, CliError> {
        self.vault.delete(TOKEN)
    }

    /// Remove every entry and the vault's key; how many entries there were.
    pub fn clear(&self) -> Result<usize, CliError> {
        self.vault.clear()
    }
}

/// The token from [`TOKEN_ENV`], when set and not blank.
pub fn env_token() -> Option<Secret> {
    std::env::var(TOKEN_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(Secret::new)
}

/// The vault's errors with awin's own commands as their remedies.
fn remedied(e: CliError) -> CliError {
    match e.remedy() {
        Some(vault::REMEDY_DELETE_ENTRY) => e
            .with_remedy(format!("`{BIN} auth logout`, then `{BIN} auth login`"))
            .because(Reason::CredentialUnreadable),
        Some(vault::REMEDY_CLEAR) => e.with_remedy(format!(
            "`{BIN} auth logout --forget` removes the token and the vault's key; then `{BIN} \
             auth login`"
        )),
        _ => e,
    }
}

/// The vault's key as an owner-only file, for the tests and the smoke run
/// alone ([`KEYCHAIN_SERVICE_ENV`]): each `awin` a test runs is a new process
/// on a freshly built binary, which a keychain item would make ask for
/// approval.
struct TestFileKeys {
    dir: PathBuf,
}

impl TestFileKeys {
    fn path(&self, account: &str) -> PathBuf {
        self.dir.join(account.replace(['/', '\\'], "_"))
    }
}

impl KeyStore for TestFileKeys {
    fn get(&self, account: &str) -> Result<Option<Secret>, CliError> {
        match std::fs::read_to_string(self.path(account)) {
            Ok(v) => Ok(Some(Secret::new(v))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(CliError::Keychain(format!("reading the test key: {e}"))),
        }
    }

    fn set(&self, account: &str, value: &Secret) -> Result<(), CliError> {
        let io = |e: std::io::Error| CliError::Keychain(format!("writing the test key: {e}"));
        pk_cli_core::private_file::create_dir_all(&self.dir).map_err(io)?;
        pk_cli_core::private_file::write(
            &self.path(account),
            value.expose().as_bytes(),
            pk_cli_core::private_file::Replace::Always,
        )
        .map_err(io)
    }

    fn delete(&self, account: &str) -> Result<bool, CliError> {
        match std::fs::remove_file(self.path(account)) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(CliError::Keychain(format!("removing the test key: {e}"))),
        }
    }
}

/// Whether [`KEYCHAIN_SERVICE_ENV`] points the store elsewhere: a test or the
/// smoke run. A value that is not UTF-8 still counts as set, so it never
/// falls back to the real service; a blank one names no service.
pub fn hermetic() -> bool {
    std::env::var_os(KEYCHAIN_SERVICE_ENV)
        .map(|v| v.to_string_lossy().trim().to_string())
        .is_some_and(|v| !v.is_empty())
}

/// A test's vault: under `$XDG_CONFIG_HOME/awin`, which must be set, so a
/// test never opens the owner's `~/.config/awin/vault`.
fn test_vault_dir() -> Result<PathBuf, CliError> {
    match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(base) => Ok(PathBuf::from(base).join(BIN).join("vault")),
        None => Err(CliError::Usage(format!(
            "{KEYCHAIN_SERVICE_ENV} is for tests and goes with XDG_CONFIG_HOME, so a test's \
             vault is never the owner's"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pk_cli_auth::vault::MemoryKeys;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("awin-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn a_token_round_trips_and_is_deleted() {
        let dir = tmp("token");
        let keys = MemoryKeys::new();
        let store = Store::with_vault(Vault::new(keys, &dir));
        assert!(!store.has_token().unwrap());
        assert!(store.token().unwrap().is_none());
        store
            .set_token(&Secret::new("synthetic-token-0001"))
            .unwrap();
        assert!(store.has_token().unwrap());
        assert_eq!(
            store.token().unwrap().unwrap().expose(),
            "synthetic-token-0001"
        );
        assert!(store.delete_token().unwrap());
        assert!(!store.delete_token().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
