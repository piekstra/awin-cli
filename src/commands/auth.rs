//! `awin auth login|status|logout|set-credential|key`.

use pk_cli_auth::{AuthMethod, AuthStatus};
use pk_cli_core::{output, CliError, Reason};
use pk_cli_secrets::Secret;
use serde_json::{json, Value};

use super::Ctx;
use crate::awin::{self, Account};
use crate::cli::{AuthCmd, LoginCmd, StatusArgs};
use crate::client::Client;
use crate::store::{self, Source};
use crate::BIN;

pub fn run(ctx: &Ctx, cmd: &AuthCmd) -> Result<(), CliError> {
    match cmd {
        AuthCmd::Login(a) => login(ctx, a),
        AuthCmd::Status(a) => status(ctx, a),
        AuthCmd::Logout(a) => logout(ctx, a.forget),
        AuthCmd::SetCredential(a) => {
            let store = ctx.store()?;
            if store.has_token()? && !a.overwrite {
                return Err(already_stored());
            }
            let token = clean(a.source.read(None)?)?;
            store.set_token(&token)?;
            output::emit(
                ctx.json(),
                "auth-login",
                json!({"stored": true, "verified": false}),
                |_| ctx.note("Token stored in the keychain vault, not checked with Awin."),
            );
            Ok(())
        }
        AuthCmd::Key(a) => {
            let store = ctx.store()?;
            let code = store.vault().check_key(a)?.emit(ctx.json());
            if code != 0 {
                // The report is the one document; an error would be another.
                std::process::exit(code);
            }
            Ok(())
        }
    }
}

fn already_stored() -> CliError {
    CliError::Usage("a token is already stored".into())
        .with_remedy("pass --overwrite to replace it")
}

/// A token as pasted: surrounding whitespace dropped, and refused when empty
/// or when it holds whitespace inside, which no Awin token does.
fn clean(token: Secret) -> Result<Secret, CliError> {
    let t = token.expose().trim();
    if t.is_empty() {
        return Err(CliError::Usage("the token is empty".into()));
    }
    if t.chars().any(char::is_whitespace) {
        return Err(CliError::Usage(
            "the token holds whitespace; paste the token alone".into(),
        ));
    }
    Ok(Secret::new(t))
}

fn login(ctx: &Ctx, a: &LoginCmd) -> Result<(), CliError> {
    let args = &a.login;
    let explicit = args.source.stdin || args.source.from_env.is_some();
    if !explicit && (args.non_interactive || !ctx.common.interactive()) {
        return Err(CliError::Usage(
            "no token given: pipe it in with --stdin, or name a variable with --from-env".into(),
        )
        .with_remedy(format!(
            "copy the token from Awin's API Credentials page, then `pbpaste | {BIN} auth login \
             --stdin`"
        )));
    }
    let store = ctx.store()?;
    if store.has_token()? && !args.overwrite {
        return Err(already_stored());
    }
    let prompt = if explicit {
        None
    } else {
        Some("Awin API token")
    };
    let token = clean(args.source.read(prompt)?)?;

    if args.no_verify {
        store.set_token(&token)?;
        output::emit(
            ctx.json(),
            "auth-login",
            json!({"stored": true, "verified": false}),
            |_| ctx.note("Token stored in the keychain vault, not checked with Awin."),
        );
        return Ok(());
    }

    // Read the accounts with the new token before storing it, so a token
    // Awin refuses is never kept.
    let transport = ctx.transport()?;
    let client = Client::new(&transport, ctx.api_root(), Secret::new(token.expose()))
        .verbose(ctx.common.verbose);
    let accounts = awin::accounts(&client)?;
    store.set_token(&token)?;

    let publishers: Vec<&Account> = accounts.iter().filter(|a| a.is_publisher()).collect();
    let mut cfg = ctx.config()?;
    let chosen_still_reached = cfg
        .publisher_id
        .is_some_and(|id| publishers.iter().any(|p| p.account_id == id));
    if !chosen_still_reached {
        cfg.publisher_id = match publishers.as_slice() {
            [one] => Some(one.account_id),
            _ => None,
        };
        ctx.save_config(&cfg)?;
    }
    let listed: Vec<Value> = accounts.iter().map(Account::to_json).collect();
    output::emit(
        ctx.json(),
        "auth-login",
        json!({
            "stored": true,
            "verified": true,
            "publisher_id": cfg.publisher_id,
            "accounts": listed,
        }),
        |v| {
            println!("Token stored; Awin accepted it.");
            match v["publisher_id"].as_u64() {
                Some(id) => println!("Publisher account: {id}"),
                None if publishers.is_empty() => {
                    println!("The token reaches no publisher account; awin's commands need one.")
                }
                None => println!(
                    "The token reaches {} publisher accounts: pick one with `{BIN} accounts use \
                     <ID>`.",
                    publishers.len()
                ),
            }
        },
    );
    Ok(())
}

fn status(ctx: &Ctx, a: &StatusArgs) -> Result<(), CliError> {
    let cfg = ctx.config()?;
    let env = store::env_token().is_some();
    let stored = ctx.store()?.has_token()?;
    let mut st = AuthStatus::new(true, env || stored, AuthMethod::Password);
    st.credential_in_keychain = Some(stored);
    st.account = ctx
        .account
        .clone()
        .or_else(|| cfg.publisher_id.map(|id| id.to_string()));
    let mut v = st.to_json();
    v["token_source"] = match (env, stored) {
        (true, _) => Source::Env.as_str().into(),
        (false, true) => Source::Vault.as_str().into(),
        (false, false) => Value::Null,
    };
    if v["token_source"].is_null() {
        v.as_object_mut().map(|o| o.remove("token_source"));
    }
    if a.check && (env || stored) {
        let transport = ctx.transport()?;
        let client = ctx.client(&transport)?;
        match awin::accounts(&client) {
            Ok(accounts) => {
                v["session_valid"] = true.into();
                v["publishers"] = accounts
                    .iter()
                    .filter(|a| a.is_publisher())
                    .map(|a| a.account_id)
                    .collect::<Vec<_>>()
                    .into();
            }
            Err(e) if e.is_auth() => {
                v["session_valid"] = false.into();
                v["authenticated"] = false.into();
            }
            Err(e) => return Err(e),
        }
    }
    output::emit(ctx.json(), "auth-status", v, |v| {
        println!(
            "Authenticated: {}",
            if v["authenticated"] == true {
                "yes"
            } else {
                "no"
            }
        );
        println!(
            "Token:         {}",
            match v["token_source"].as_str() {
                Some("env") => "from AWIN_TOKEN",
                Some(_) => "stored in the keychain vault",
                None => "none stored",
            }
        );
        if let Some(acct) = v["account"].as_str() {
            println!("Publisher:     {acct}");
        }
        if let Some(valid) = v["session_valid"].as_bool() {
            println!(
                "Awin:          {}",
                if valid {
                    "accepts the token"
                } else {
                    "refuses the token"
                }
            );
        }
        if v["authenticated"] != true {
            println!("Next:          `{BIN} auth login --stdin` with the token on standard input");
        }
    });
    Ok(())
}

fn logout(ctx: &Ctx, forget: bool) -> Result<(), CliError> {
    let store = ctx.store()?;
    let removed = store.delete_token()?;
    let mut cleared = 0;
    if forget {
        cleared = store.clear()?;
        ctx.store_cfg.clear()?;
    }
    output::emit(
        ctx.json(),
        "auth-logout",
        json!({"removed": removed, "forgot": forget, "entries_cleared": cleared}),
        |_| {
            ctx.note(match (removed, forget) {
                (true, false) => "Token removed.",
                (false, false) => "No token was stored.",
                (_, true) => "Token, vault key and settings removed.",
            });
            if store::env_token().is_some() {
                ctx.note("AWIN_TOKEN is still set in this shell and still works.");
            }
        },
    );
    Ok(())
}

/// The refusal a command gets when the token reaches no publisher account,
/// shared with `accounts`.
pub fn no_publisher() -> CliError {
    CliError::Auth("the token reaches no publisher account".into())
        .because(Reason::Forbidden)
        .with_remedy(
            "make the token as a user of the publisher account, on its API Credentials page",
        )
}
