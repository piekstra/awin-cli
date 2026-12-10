//! Command implementations. [`run`] builds a [`Ctx`] and dispatches.

pub mod accounts;
pub mod api;
pub mod auth;
pub mod config;
pub mod link;
pub mod offers;
pub mod programmes;
pub mod report;
pub mod setup;
pub mod transactions;

use std::path::PathBuf;

use clap::CommandFactory;
use pk_cli_config::ConfigStore;
use pk_cli_core::{CliError, CommonArgs, Reason};
use pk_cli_http::BlockingTransport;
use pk_cli_secrets::Secret;
use pk_cli_selfupdate::Updater;
use serde_json::Value;

use crate::cli::{Cli, Command};
use crate::client::{self, Client};
use crate::config::Config;
use crate::store::{self, Source, Store};
use crate::{BIN, REPO};

/// Points the API at another root, for the tests and the smoke run. Honored
/// only with `AWIN_KEYCHAIN_SERVICE` set, so it can never send the owner's
/// real token elsewhere.
pub const TEST_ROOT_ENV: &str = "AWIN_TEST_ROOT";

pub fn run(cli: &Cli) -> Result<(), CliError> {
    let ctx = Ctx::new(cli.common.clone(), cli.config.clone(), cli.account.clone());
    match &cli.command {
        Command::Auth(cmd) => auth::run(&ctx, cmd),
        Command::Accounts(a) => accounts::run(&ctx, a),
        Command::Programmes(a) => programmes::list(&ctx, a),
        Command::Programme(a) => programmes::get(&ctx, a),
        Command::CommissionGroups(a) => programmes::commission_groups(&ctx, a),
        Command::Link(a) => link::run(&ctx, a),
        Command::LinkQuota => link::quota(&ctx),
        Command::Transactions(a) => transactions::run(&ctx, a),
        Command::Report(a) => report::run(&ctx, a),
        Command::Offers(a) => offers::run(&ctx, a),
        Command::Feeds(a) => offers::feeds(&ctx, a),
        Command::Api(a) => api::run(&ctx, a),
        Command::Config(cmd) => config::run(&ctx, cmd),
        Command::SelfUpdate(args) => Updater {
            repo: REPO.into(),
            binary: BIN.into(),
            target: env!("BUILD_TARGET").into(),
            current: env!("CARGO_PKG_VERSION").into(),
        }
        .run(args, ctx.json(), ctx.common.quiet),
        Command::Completions { shell } => {
            clap_complete::generate(*shell, &mut Cli::command(), BIN, &mut std::io::stdout());
            Ok(())
        }
        Command::Info => setup::info(&ctx),
    }
}

pub struct Ctx {
    pub common: CommonArgs,
    pub store_cfg: ConfigStore,
    /// `--account` / `AWIN_ACCOUNT`: the publisher id for this run.
    pub account: Option<String>,
}

impl Ctx {
    pub fn new(common: CommonArgs, config: Option<PathBuf>, account: Option<String>) -> Self {
        Ctx {
            common,
            store_cfg: ConfigStore::new(BIN).with_override(config),
            account,
        }
    }

    pub fn json(&self) -> bool {
        self.common.json
    }

    /// A note for people on stderr, unless `--quiet`.
    pub fn note(&self, msg: impl AsRef<str>) {
        if !self.common.quiet {
            eprintln!("{}", msg.as_ref());
        }
    }

    pub fn config(&self) -> Result<Config, CliError> {
        self.store_cfg.load()
    }

    pub fn save_config(&self, cfg: &Config) -> Result<(), CliError> {
        self.store_cfg.save(cfg)
    }

    /// The vault. Opening it reads no keychain item.
    pub fn store(&self) -> Result<Store, CliError> {
        Store::open()
    }

    /// Awin's API root, or the test root.
    pub fn api_root(&self) -> String {
        std::env::var(TEST_ROOT_ENV)
            .ok()
            .filter(|r| !r.trim().is_empty() && store::hermetic())
            .map(|r| r.trim_end_matches('/').to_string())
            .unwrap_or_else(|| client::API_ROOT.to_string())
    }

    /// The publisher id a command acts as: `--account`, else `AWIN_ACCOUNT`
    /// (clap reads both into one), else the config's `publisher_id`. Checked
    /// before the token is read.
    pub fn publisher_id(&self, cfg: &Config) -> Result<u64, CliError> {
        if let Some(a) = &self.account {
            return crate::config::parse_id(a, "--account");
        }
        cfg.publisher_id.ok_or_else(|| {
            CliError::Usage("no publisher account is chosen".into()).with_remedy(format!(
                "`{BIN} accounts` lists the ones the token reaches; `{BIN} accounts use <ID>` \
                 picks one, or pass --account <ID>"
            ))
        })
    }

    /// The token and where it came from: `AWIN_TOKEN`, else the vault.
    /// Checks the vault holds one before reading its key, so a run with
    /// nothing stored raises no keychain dialog.
    pub fn token(&self) -> Result<(Secret, Source), CliError> {
        if let Some(t) = store::env_token() {
            return Ok((t, Source::Env));
        }
        let not_logged_in = || {
            CliError::Auth("no Awin API token is stored".into())
                .because(Reason::NoCredential)
                .with_remedy(client::login_remedy())
        };
        let store = self.store()?;
        if !store.has_token()? {
            return Err(not_logged_in());
        }
        let token = store.token()?.ok_or_else(not_logged_in)?;
        Ok((token, Source::Vault))
    }

    pub fn transport(&self) -> Result<BlockingTransport, CliError> {
        BlockingTransport::new()
    }

    /// A client over `transport` with the token.
    pub fn client<'a>(
        &self,
        transport: &'a BlockingTransport,
    ) -> Result<Client<'a, BlockingTransport>, CliError> {
        let (token, _) = self.token()?;
        Ok(Client::new(transport, self.api_root(), token).verbose(self.common.verbose))
    }
}

/// A DTO as JSON.
pub fn to_json<T: serde::Serialize>(dto: &T) -> Result<Value, CliError> {
    serde_json::to_value(dto).map_err(|e| CliError::Other(format!("serializing the output: {e}")))
}

/// `text` on one line, cut to `max` characters: names and descriptions are
/// Awin's and advertisers' words, printed after the command's own.
pub fn one_line(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        flat
    } else {
        let cut: String = flat.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_flattens_and_cuts() {
        assert_eq!(one_line("a\nb\tc", 10), "a b c");
        assert_eq!(one_line("abcdefghij", 5), "abcd…");
    }
}
