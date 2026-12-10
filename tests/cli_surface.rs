//! Black-box tests of the binary's surface. None reaches Awin: each renders
//! help or info, or is refused by argument checks that run before the vault
//! or the network is read, or reads an empty test vault. The config
//! directory is a temp dir, never the developer's. `AWIN_KEYCHAIN_SERVICE`
//! is set, so the vault's key is a test file, never a keychain item, and
//! `AWIN_TEST_ROOT` points the API at a closed port.

mod support_bin;

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;

fn tmp() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "awin-surface-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn awin_in(dir: &std::path::Path) -> Command {
    let mut cmd = support_bin::command();
    cmd.env("AWIN_KEYCHAIN_SERVICE", "piekstra.awin.hermetic-tests")
        .env("XDG_CONFIG_HOME", dir)
        .env("AWIN_TEST_ROOT", "http://127.0.0.1:9")
        .env_remove("AWIN_TOKEN")
        .env_remove("AWIN_ACCOUNT")
        .env_remove("AWIN_CONFIG")
        .env_remove("NO_COLOR");
    cmd
}

fn awin() -> Command {
    awin_in(&tmp())
}

fn error_of(out: &assert_cmd::assert::Assert) -> Value {
    serde_json::from_slice(&out.get_output().stdout).expect("one JSON error document on stdout")
}

const COMMANDS: &[&str] = &[
    "auth login",
    "auth status",
    "auth logout",
    "auth set-credential",
    "auth key",
    "accounts",
    "accounts list",
    "accounts use",
    "programmes",
    "programme",
    "commission-groups",
    "link",
    "link-quota",
    "transactions",
    "report",
    "offers",
    "feeds",
    "api",
    "config path",
    "config show",
    "config set",
    "config unset",
    "self-update",
    "completions",
    "info",
];

#[test]
fn every_command_renders_help() {
    for c in COMMANDS {
        let args: Vec<&str> = c.split(' ').chain(["--help"]).collect();
        awin().args(&args).assert().success();
    }
}

#[test]
fn help_says_unofficial() {
    let out = awin().arg("--help").assert().success();
    let text = String::from_utf8_lossy(&out.get_output().stdout).to_string();
    assert!(
        text.contains("Unofficial; not affiliated with or endorsed by Awin"),
        "{text}"
    );
}

#[test]
fn version_names_the_build() {
    awin()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("awin "));
    awin()
        .arg("-V")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("awin 0."));
}

#[test]
fn info_is_cli_info_v1() {
    let out = awin().arg("info").assert().success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["schema"], "cli-info/v1");
    assert_eq!(v["name"], "awin");
    assert_eq!(v["spec"], "piekstra-cli/1");
    assert_eq!(v["repo"], "https://github.com/piekstra/awin-cli");
    assert_eq!(v["auth"]["required"], true);
    let caps: Vec<&str> = v["capabilities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for c in ["link", "transactions", "report", "programmes"] {
        assert!(caps.contains(&c), "{c} missing from {caps:?}");
    }
    assert!(v["build"].is_object(), "info carries the build: {v}");
}

#[test]
fn completions_render() {
    for shell in ["bash", "zsh", "fish"] {
        awin()
            .args(["completions", shell])
            .assert()
            .success()
            .stdout(predicate::str::contains("awin"));
    }
}

#[test]
fn no_color_is_accepted() {
    awin().env("NO_COLOR", "1").arg("info").assert().success();
}

#[test]
fn logged_out_status_reads_nothing_and_says_so() {
    let out = awin().args(["auth", "status", "--json"]).assert().success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["schema"], "auth-status/v1");
    assert_eq!(v["required"], true);
    assert_eq!(v["authenticated"], false);
    assert_eq!(v["credential_in_keychain"], false);
    assert!(v.get("token_source").is_none(), "{v}");
    awin()
        .args(["auth", "status"])
        .assert()
        .success()
        .stdout(predicate::str::contains("auth login --stdin"));
}

#[test]
fn a_read_without_a_token_is_exit_3_naming_login() {
    let dir = tmp();
    awin_in(&dir)
        .args(["config", "set", "publisher_id", "1000001"])
        .assert()
        .success();
    for args in [
        &["accounts", "--json"][..],
        &["programmes", "--json"],
        &["programme", "105457", "--json"],
        &["transactions", "--json"],
        &["report", "--json"],
        &["link", "105457", "https://www.example.com/p", "--json"],
    ] {
        let out = awin_in(&dir).args(args).assert().code(3);
        let e = error_of(&out);
        assert_eq!(e["error"]["code"], "auth", "{args:?}: {e}");
        assert_eq!(e["error"]["reason"], "no_credential", "{args:?}: {e}");
        assert!(
            e["error"]["remedy"]
                .as_str()
                .unwrap()
                .contains("auth login --stdin"),
            "{e}"
        );
    }
}

#[test]
fn a_command_without_a_publisher_is_exit_2_naming_accounts_use() {
    let out = awin()
        .env("AWIN_TOKEN", "synthetic-token")
        .args(["programmes", "--json"])
        .assert()
        .code(2);
    let e = error_of(&out);
    assert!(
        e["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains("accounts use"),
        "{e}"
    );
}

#[test]
fn bad_arguments_are_exit_2_before_any_read() {
    for args in [
        &["programmes", "--relationship", "nope"][..],
        &[
            "transactions",
            "--since",
            "2026-02-01",
            "--until",
            "2026-01-01",
        ],
        &["transactions", "--since", "01/02/2026"],
        &["transactions", "--status", "paid"],
        &["report", "--until", "2026-13-01"],
        &["report", "--region", "USA"],
        &["programme", "divoom"],
        &["link", "105457", "not a url"],
        &["link", "105457", "ftp://www.example.com/"],
        &[
            "link",
            "105457",
            "https://www.example.com/",
            "--clickref",
            "has space",
        ],
        &["accounts", "use", "abc"],
        &["--account", "abc", "programmes"],
        &["config", "set", "colour", "red"],
        &["api", "GET", "https://elsewhere.example/accounts"],
    ] {
        let out = awin()
            .env("AWIN_TOKEN", "synthetic-token")
            .args(args)
            .arg("--json")
            .assert()
            .code(2);
        let e = error_of(&out);
        assert_eq!(e["error"]["code"], "usage", "{args:?}: {e}");
    }
}

#[test]
fn a_write_through_api_without_force_is_exit_6_before_the_token() {
    let out = awin()
        .args([
            "api",
            "POST",
            "/publishers/1000001/linkbuilder/generate",
            "--json",
        ])
        .assert()
        .code(6);
    assert_eq!(error_of(&out)["error"]["code"], "confirmation_required");
}

#[test]
fn api_dry_run_shows_the_request_and_sends_nothing() {
    let out = awin()
        .args([
            "api",
            "POST",
            "/publishers/1000001/linkbuilder/generate",
            "--data",
            r#"{"advertiserId":105457}"#,
            "--dry-run",
            "--json",
        ])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["dry_run"], true);
    assert_eq!(v["method"], "POST");
    assert_eq!(v["body"]["advertiserId"], 105457);
}

#[test]
fn login_takes_no_token_on_argv_and_refuses_an_empty_one() {
    // A token as an argument is a usage error, never stored.
    awin()
        .args(["auth", "login", "synthetic-token"])
        .assert()
        .code(2);
    let out = awin()
        .args(["auth", "login", "--stdin", "--no-verify", "--json"])
        .write_stdin("   \n")
        .assert()
        .code(2);
    assert!(error_of(&out)["error"]["message"]
        .as_str()
        .unwrap()
        .contains("empty"));
    // Without a source and without a terminal there is nothing to read.
    awin().args(["auth", "login", "--json"]).assert().code(2);
}

#[test]
fn a_token_stored_without_verify_is_reported_and_removed() {
    let dir = tmp();
    let out = awin_in(&dir)
        .args(["auth", "login", "--stdin", "--no-verify", "--json"])
        .write_stdin("synthetic-token-0001\n")
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["schema"], "auth-login/v1");
    assert_eq!(v["stored"], true);
    assert_eq!(v["verified"], false);

    let out = awin_in(&dir)
        .args(["auth", "status", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["authenticated"], true);
    assert_eq!(v["credential_in_keychain"], true);
    assert_eq!(v["token_source"], "keychain");

    // A second login without --overwrite is refused and keeps the first.
    awin_in(&dir)
        .args(["auth", "login", "--stdin", "--no-verify", "--json"])
        .write_stdin("synthetic-token-0002\n")
        .assert()
        .code(2);

    let out = awin_in(&dir)
        .args(["auth", "logout", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["removed"], true);
    let out = awin_in(&dir)
        .args(["auth", "status", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["authenticated"], false);
}

#[test]
fn the_env_token_counts_as_logged_in() {
    let out = awin()
        .env("AWIN_TOKEN", "synthetic-token")
        .args(["auth", "status", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["authenticated"], true);
    assert_eq!(v["token_source"], "env");
    assert_eq!(v["credential_in_keychain"], false);
}

#[test]
fn config_round_trips() {
    let dir = tmp();
    awin_in(&dir)
        .args(["config", "set", "region", "gb"])
        .assert()
        .success();
    awin_in(&dir)
        .args(["config", "set", "timezone", "Europe/London"])
        .assert()
        .success();
    let out = awin_in(&dir)
        .args(["config", "show", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["schema"], "config/v1");
    assert_eq!(v["region"], "GB");
    assert_eq!(v["timezone"], "Europe/London");
    awin_in(&dir)
        .args(["config", "unset", "region"])
        .assert()
        .success();
    let out = awin_in(&dir)
        .args(["config", "show", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["region"], "US");
    let out = awin_in(&dir)
        .args(["config", "path", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert!(v["path"].as_str().unwrap().ends_with("awin/config.json"));
}

#[test]
fn accounts_use_without_verify_sets_the_publisher() {
    let dir = tmp();
    awin_in(&dir)
        .args(["accounts", "use", "1000001", "--no-verify"])
        .assert()
        .success();
    let out = awin_in(&dir)
        .args(["config", "show", "--json"])
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["publisher_id"], 1000001);
}

#[test]
fn the_unreachable_api_is_exit_5() {
    // The closed port: the request fails with no HTTP answer.
    let out = awin()
        .env("AWIN_TOKEN", "synthetic-token")
        .args(["accounts", "--json"])
        .assert()
        .code(5);
    assert_eq!(error_of(&out)["error"]["code"], "upstream");
}
