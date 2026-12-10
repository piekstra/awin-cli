//! `awin accounts [list]` and `awin accounts use <ID>`.

use pk_cli_core::{output, CliError, Paged};
use serde_json::{json, Value};

use super::Ctx;
use crate::awin;
use crate::cli::{AccountsArgs, AccountsCmd};
use crate::config::parse_id;
use crate::BIN;

pub fn run(ctx: &Ctx, a: &AccountsArgs) -> Result<(), CliError> {
    match &a.cmd {
        None | Some(AccountsCmd::List) => list(ctx),
        Some(AccountsCmd::Use { id, no_verify }) => use_account(ctx, id, *no_verify),
    }
}

fn list(ctx: &Ctx) -> Result<(), CliError> {
    let cfg = ctx.config()?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let accounts = awin::accounts(&client)?;
    let chosen = ctx
        .account
        .as_deref()
        .and_then(|a| parse_id(a, "--account").ok())
        .or(cfg.publisher_id);
    let items: Vec<Value> = accounts
        .iter()
        .map(|a| {
            let mut v = a.to_json();
            if a.is_publisher() {
                v["in_use"] = (Some(a.account_id) == chosen).into();
            }
            v
        })
        .collect();
    let mut page = Paged::new("account", items);
    page.total = Some(accounts.len() as u64);
    if !accounts.iter().any(awin::Account::is_publisher) {
        page.warn(
            "no-publisher",
            "the token reaches no publisher account; awin's commands need one",
        );
    }
    page.emit(ctx.json());
    Ok(())
}

fn use_account(ctx: &Ctx, id: &str, no_verify: bool) -> Result<(), CliError> {
    let id = parse_id(id, "the publisher id")?;
    let mut name = None;
    if !no_verify {
        let transport = ctx.transport()?;
        let client = ctx.client(&transport)?;
        let accounts = awin::accounts(&client)?;
        let found = accounts
            .iter()
            .find(|a| a.account_id == id && a.is_publisher())
            .ok_or_else(|| {
                CliError::NotFound(format!("the token reaches no publisher account {id}"))
                    .with_remedy(format!("`{BIN} accounts` lists the ones it reaches"))
            })?;
        name = Some(found.name.clone());
    }
    let mut cfg = ctx.config()?;
    cfg.publisher_id = Some(id);
    ctx.save_config(&cfg)?;
    output::emit(
        ctx.json(),
        "account-use",
        json!({"publisher_id": id, "name": name, "verified": !no_verify}),
        |_| ctx.note(format!("Acting as publisher {id} from now on.")),
    );
    Ok(())
}
