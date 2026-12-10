//! The binary end to end against the stub Awin in `tests/support`: every
//! command that reads, the link builder, the 31-day split, retries and the
//! errors. Nothing reaches Awin or the keychain: `AWIN_KEYCHAIN_SERVICE`
//! keeps the vault's key in a test file and `AWIN_TEST_ROOT` points the API
//! at the stub.

mod support;
mod support_bin;

use assert_cmd::Command;
use serde_json::Value;
use support::{Stub, PUBLISHER, TOKEN};

fn tmp() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "awin-e2e-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A config directory and a stub, with the token stored through `auth login`.
struct World {
    dir: std::path::PathBuf,
    stub: Stub,
}

impl World {
    fn new() -> World {
        let w = World::empty();
        w.awin()
            .args(["auth", "login", "--stdin", "--json"])
            .write_stdin(format!("{TOKEN}\n"))
            .assert()
            .success();
        w
    }

    fn empty() -> World {
        World {
            dir: tmp(),
            stub: Stub::start(),
        }
    }

    fn awin(&self) -> Command {
        let mut cmd = support_bin::command();
        cmd.env("AWIN_KEYCHAIN_SERVICE", "piekstra.awin.hermetic-tests")
            .env("XDG_CONFIG_HOME", &self.dir)
            .env("AWIN_TEST_ROOT", &self.stub.root)
            .env_remove("AWIN_TOKEN")
            .env_remove("AWIN_ACCOUNT")
            .env_remove("AWIN_CONFIG")
            .env_remove("NO_COLOR");
        cmd
    }

    fn json(&self, args: &[&str]) -> Value {
        let out = self
            .awin()
            .args(args)
            .arg("--json")
            .assert()
            .success()
            .get_output()
            .stdout
            .clone();
        serde_json::from_slice(&out).expect("one JSON document")
    }

    fn fails(&self, args: &[&str], code: i32) -> Value {
        let out = self
            .awin()
            .args(args)
            .arg("--json")
            .assert()
            .code(code)
            .get_output()
            .stdout
            .clone();
        serde_json::from_slice(&out).expect("one JSON error document")
    }
}

#[test]
fn login_checks_the_token_and_picks_the_one_publisher() {
    let w = World::empty();
    let out = w
        .awin()
        .args(["auth", "login", "--stdin", "--json"])
        .write_stdin(format!("  {TOKEN}  \n"))
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(v["schema"], "auth-login/v1");
    assert_eq!(v["stored"], true);
    assert_eq!(v["verified"], true);
    assert_eq!(v["publisher_id"], 1000001);
    let r = &w.stub.to("/accounts")[0];
    assert_eq!(r.header("Authorization"), Some("Bearer synthetic-token"));
    assert!(r.query.is_empty(), "the token never goes in the query");

    let status = w.json(&["auth", "status", "--check"]);
    assert_eq!(status["authenticated"], true);
    assert_eq!(status["session_valid"], true);
    assert_eq!(status["account"], "1000001");
    assert_eq!(status["publishers"], serde_json::json!([1000001]));
}

#[test]
fn a_refused_token_is_never_stored() {
    let w = World::empty();
    let out = w
        .awin()
        .args(["auth", "login", "--stdin", "--json"])
        .write_stdin("synthetic-wrong-token\n")
        .assert()
        .code(3);
    let e: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(e["error"]["reason"], "credential_refused");
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("invalid_token: Invalid access token"),
        "{e}"
    );
    let status = w.json(&["auth", "status"]);
    assert_eq!(status["credential_in_keychain"], false);
}

#[test]
fn two_publishers_wait_for_accounts_use() {
    let w = World::empty();
    w.stub.state.lock().unwrap().two_publishers = true;
    let out = w
        .awin()
        .args(["auth", "login", "--stdin", "--json"])
        .write_stdin(format!("{TOKEN}\n"))
        .assert()
        .success();
    let v: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert!(
        v.get("publisher_id").is_none() || v["publisher_id"].is_null(),
        "{v}"
    );
    w.fails(&["programmes"], 2);

    let list = w.json(&["accounts"]);
    assert_eq!(list["schema"], "account-list/v1");
    assert_eq!(list["items"].as_array().unwrap().len(), 2);
    assert_eq!(list["items"][0]["in_use"], false);

    w.fails(&["accounts", "use", "1000009"], 4);
    let used = w.json(&["accounts", "use", "1000002"]);
    assert_eq!(used["publisher_id"], 1000002);
    assert_eq!(used["verified"], true);
    let list = w.json(&["accounts"]);
    assert_eq!(list["items"][1]["in_use"], true);
    // The stub serves 1000001 only: --account overrides the setting.
    let progs = w.json(&["--account", PUBLISHER, "programmes"]);
    assert_eq!(progs["items"].as_array().unwrap().len(), 2);
    let e = w.fails(&["programmes"], 3);
    assert_eq!(e["error"]["reason"], "forbidden");
}

#[test]
fn programmes_by_relationship() {
    let w = World::new();
    let v = w.json(&["programmes"]);
    assert_eq!(v["schema"], "programme-list/v1");
    assert_eq!(v["total"], 2);
    let first = &v["items"][0];
    assert_eq!(first["advertiser_id"], 2000001);
    assert_eq!(first["relationship"], "joined");
    assert_eq!(first["status"], "active", "lower case, as Awin's is not");
    assert_eq!(first["region"], "US");
    assert_eq!(
        first["domains"],
        serde_json::json!(["www.example.com", "shop.example.com"])
    );
    assert!(
        v["items"][1].get("link_status").is_none(),
        "null is omitted"
    );
    let r = w.stub.to("/programmes").pop().unwrap();
    assert_eq!(r.q("relationship"), Some("joined"));

    w.json(&[
        "programmes",
        "--relationship",
        "notjoined",
        "--country",
        "us",
    ]);
    let r = w.stub.to("/programmes").pop().unwrap();
    assert_eq!(r.q("relationship"), Some("notjoined"));
    assert_eq!(r.q("countryCode"), Some("US"));

    w.json(&["programmes", "--relationship", "any", "--include-hidden"]);
    let r = w.stub.to("/programmes").pop().unwrap();
    assert_eq!(r.q("relationship"), None);
    assert_eq!(r.q("includeHidden"), Some("true"));
    w.fails(&["programmes", "--include-hidden"], 2);

    let v = w.json(&["programmes", "--name", "gadget"]);
    assert_eq!(v["items"][0]["advertiser_id"], 2000002);
    let v = w.json(&["programmes", "--limit", "1"]);
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
    assert_eq!(v["total"], 2);
}

#[test]
fn a_joined_programme_with_its_commission_groups() {
    let w = World::new();
    let v = w.json(&["programme", "2000001"]);
    assert_eq!(v["schema"], "programme/v1");
    assert_eq!(v["advertiser_id"], 2000001);
    assert_eq!(v["membership"], "joined");
    assert_eq!(v["commission"], serde_json::json!(["5%"]));
    assert_eq!(v["kpi"]["validation_days"], 30);
    assert_eq!(
        v["profile_url"],
        "https://ui.awin.com/merchant-profile/2000001"
    );
    assert_eq!(v["commission_groups"][0]["rate"], "5%");
    assert_eq!(v["commission_groups"][1]["rate"], "1.00 USD");
    assert_eq!(
        v["commission_groups"][1]["amount"],
        serde_json::json!({"amount": "1.00", "currency": "USD"})
    );
    let r = w.stub.to("/programmedetails").pop().unwrap();
    assert_eq!(r.q("relationship"), Some("any"));

    let text = w.awin().args(["programme", "2000001"]).assert().success();
    let text = String::from_utf8_lossy(&text.get_output().stdout).to_string();
    assert!(text.contains("not in Awin's API"), "{text}");
}

#[test]
fn a_programme_not_joined_reads_without_its_groups() {
    let w = World::new();
    let v = w.json(&["programme", "2000002"]);
    assert_eq!(v["membership"], "notjoined");
    assert_eq!(v["commission"], serde_json::json!(["2-8.5%", "1 GBP"]));
    assert!(v.get("kpi").is_none(), "an all-null kpi is omitted: {v}");
    assert!(v.get("commission_groups").is_none());
    assert!(
        w.stub.to("/commissiongroups").is_empty(),
        "not asked when not joined"
    );
    let e = w.fails(&["programme", "2000009"], 4);
    assert!(e["error"]["message"]
        .as_str()
        .unwrap()
        .contains("missing.relationship"));
    // Awin answers 401 here; that is no reason to sign in again.
    let e = w.fails(&["commission-groups", "2000002"], 4);
    assert!(
        e["error"]["remedy"].as_str().unwrap().contains("programme"),
        "{e}"
    );
    assert!(e["error"].get("reason").is_none(), "{e}");
    let v = w.json(&["commission-groups", "2000001"]);
    assert_eq!(v["schema"], "commission-group-list/v1");
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
}

#[test]
fn a_pending_programme_has_no_commission_yet() {
    let w = World::new();
    let v = w.json(&["programme", "2000003"]);
    assert_eq!(v["membership"], "pending");
    assert_eq!(v["link_status"], "offline");
    assert!(v.get("commission").is_none(), "{v}");
    assert!(v.get("commission_groups").is_none());
    assert!(w.stub.to("/commissiongroups").is_empty());
}

#[test]
fn api_shows_awins_own_error_body() {
    let w = World::new();
    let out = w
        .awin()
        .args([
            "api",
            "GET",
            "/publishers/1000001/programmedetails",
            "--query",
            "advertiserId=2000009",
        ])
        .assert()
        .code(4);
    let body: Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(body["error"], "missing.relationship");
    // Under --json the one document is the error.
    let e = w.fails(
        &[
            "api",
            "GET",
            "/publishers/1000001/programmedetails",
            "--query",
            "advertiserId=2000009",
        ],
        4,
    );
    assert_eq!(e["error"]["code"], "not_found");
    let e = w.fails(
        &[
            "api",
            "GET",
            "/publishers/1000001/transactions/",
            "--query",
            "startDate=2026-01-01T00:00:00",
            "--query",
            "endDate=2026-03-01T00:00:00",
        ],
        5,
    );
    assert!(e["error"]["message"]
        .as_str()
        .unwrap()
        .contains("date range of 31 days"));
}

#[test]
fn link_makes_a_tracking_link_for_scripts() {
    let w = World::new();
    let v = w.json(&[
        "link",
        "2000001",
        "https://www.example.com/products/pixel-64",
        "--clickref",
        "tiktok-post-1",
    ]);
    assert_eq!(v["schema"], "tracking-link/v1");
    assert_eq!(v["source"], "link-builder");
    assert!(v["url"]
        .as_str()
        .unwrap()
        .starts_with("https://www.awin1.com/cread.php?awinmid=2000001"));
    assert!(v.get("short_url").is_none() || v["short_url"].is_null());
    let r = w.stub.to("/linkbuilder/generate").pop().unwrap();
    assert_eq!(r.method, "POST");
    let body = r.json();
    assert_eq!(body["advertiserId"], 2000001);
    assert_eq!(
        body["destinationUrl"],
        "https://www.example.com/products/pixel-64"
    );
    assert_eq!(body["parameters"]["clickref"], "tiktok-post-1");
    assert_eq!(body["shorten"], false);

    // Text mode prints the link alone, so $(awin link …) is the link.
    let out = w
        .awin()
        .args([
            "link",
            "2000001",
            "https://www.example.com/products/pixel-64",
            "--shorten",
        ])
        .assert()
        .success();
    assert_eq!(
        String::from_utf8_lossy(&out.get_output().stdout),
        "https://tidd.ly/synthetic1\n"
    );
    assert_eq!(
        w.stub.to("/linkbuilder/generate").pop().unwrap().json()["shorten"],
        true
    );

    let e = w.fails(&["link", "2000002", "https://gadgets.example.com/"], 5);
    assert!(
        e["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Unknown error"),
        "{e}"
    );

    let quota = w.json(&["link-quota"]);
    assert_eq!(quota["schema"], "link-quota/v1");
    assert_eq!(quota["remaining"], 93);
}

#[test]
fn link_explains_an_advertiser_without_deep_links() {
    let w = World::new();
    let e = w.fails(&["link", "2000003", "https://www.example.com/lamps"], 5);
    let msg = e["error"]["message"].as_str().unwrap();
    assert!(msg.contains("destinationUrl: deeplinkNotPermitted"), "{e}");
    assert!(
        e["error"]["remedy"]
            .as_str()
            .unwrap()
            .contains("leave out the destination"),
        "{e}"
    );
    let v = w.json(&["link", "2000003", "--clickref", "bio"]);
    assert!(v.get("destination").is_none());
    let body = w.stub.to("/linkbuilder/generate").pop().unwrap().json();
    assert!(body.get("destinationUrl").is_none(), "{body}");
    assert_eq!(body["parameters"]["clickref"], "bio");
}

#[test]
fn link_local_builds_awins_documented_form_without_a_request() {
    let w = World::empty();
    w.awin()
        .args(["config", "set", "publisher_id", PUBLISHER])
        .assert()
        .success();
    let out = w
        .awin()
        .args([
            "link",
            "2000001",
            "https://www.example.com/products/pixel-64",
            "--clickref",
            "tiktok-post-1",
            "--local",
        ])
        .assert()
        .success();
    assert_eq!(
        String::from_utf8_lossy(&out.get_output().stdout),
        "https://www.awin1.com/cread.php?awinmid=2000001&awinaffid=1000001&clickref=tiktok-post-1\
         &ued=https%3A%2F%2Fwww.example.com%2Fproducts%2Fpixel-64\n"
    );
    let v = w.json(&["link", "2000001", "--local"]);
    assert_eq!(v["source"], "local");
    assert!(w.stub.requests().is_empty(), "no request, no token");
    w.fails(&["link", "2000001", "--local", "--shorten"], 2);
    w.fails(&["link", "2000001", "--clickref", "TikTok", "--local"], 2);
}

#[test]
fn link_dry_run_sends_nothing_and_needs_no_token() {
    let w = World::empty();
    w.awin()
        .args(["config", "set", "publisher_id", PUBLISHER])
        .assert()
        .success();
    let v = w.json(&[
        "link",
        "2000001",
        "https://www.example.com/",
        "--clickref",
        "x",
        "--dry-run",
    ]);
    assert_eq!(v["dry_run"], true);
    assert_eq!(v["body"]["parameters"]["clickref"], "x");
    assert!(v["url"]
        .as_str()
        .unwrap()
        .ends_with("/publishers/1000001/linkbuilder/generate"));
    assert!(w.stub.requests().is_empty());
}

#[test]
fn transactions_split_a_long_range_into_31_day_calls() {
    let w = World::new();
    let v = w.json(&[
        "transactions",
        "--since",
        "2026-01-01",
        "--until",
        "2026-03-15",
    ]);
    assert_eq!(v["schema"], "transaction-list/v1");
    assert_eq!(v["calls"], 3);
    assert_eq!(v["total"], 3);
    let calls = w.stub.to("/transactions/");
    let windows: Vec<(String, String)> = calls
        .iter()
        .map(|r| {
            (
                r.q("startDate").unwrap().into(),
                r.q("endDate").unwrap().into(),
            )
        })
        .collect();
    assert_eq!(
        windows,
        vec![
            ("2026-01-01T00:00:00".into(), "2026-01-31T23:59:59".into()),
            ("2026-02-01T00:00:00".into(), "2026-03-03T23:59:59".into()),
            ("2026-03-04T00:00:00".into(), "2026-03-15T23:59:59".into()),
        ]
    );
    assert!(calls.iter().all(|r| r.q("timezone") == Some("UTC")));
    assert!(calls.iter().all(|r| r.q("dateType") == Some("transaction")));
    // Newest first, money as string decimals.
    let items = v["items"].as_array().unwrap();
    assert_eq!(items[0]["id"], 4000000002u64);
    assert_eq!(
        items[0]["commission"],
        serde_json::json!({"amount": "5.50", "currency": "USD"})
    );
    assert_eq!(items[0]["clickref"], "instagram-post-2");
    assert!(calls
        .iter()
        .all(|r| r.header("Accept") == Some("application/json")));
    assert_eq!(items[2]["id"], 4000000001u64);
    let totals = v["totals"].as_array().unwrap();
    assert_eq!(totals.len(), 3);
    let pending = totals.iter().find(|t| t["status"] == "pending").unwrap();
    assert_eq!(pending["commission"], "5.50");
}

#[test]
fn transactions_pass_their_filters() {
    let w = World::new();
    w.json(&[
        "transactions",
        "--since",
        "2026-02-01",
        "--until",
        "2026-02-28",
        "--status",
        "pending",
        "--advertiser",
        "2000001",
        "--date-type",
        "validation",
        "--timezone",
        "US/Eastern",
        "--limit",
        "1",
    ]);
    let r = w.stub.to("/transactions/").pop().unwrap();
    assert_eq!(r.q("status"), Some("pending"));
    assert_eq!(r.q("advertiserId"), Some("2000001"));
    assert_eq!(r.q("dateType"), Some("validation"));
    assert_eq!(r.q("timezone"), Some("US/Eastern"));
}

#[test]
fn the_report_sums_clicks_sales_and_commission() {
    let w = World::new();
    let v = w.json(&["report", "--since", "2026-01-01", "--until", "2026-03-31"]);
    assert_eq!(v["schema"], "advertiser-report/v1");
    assert_eq!(v["region"], "US");
    let r = w.stub.to("/reports/advertiser").pop().unwrap();
    assert_eq!(r.q("startDate"), Some("2026-01-01"));
    assert_eq!(r.q("endDate"), Some("2026-03-31"));
    assert_eq!(r.q("region"), Some("US"));
    assert_eq!(r.q("timezone"), Some("UTC"));
    let row = &v["items"][0];
    assert_eq!(row["advertiser"], "Example Pixel Displays");
    assert_eq!(row["clicks"], 120);
    assert_eq!(row["sales"], 3);
    assert_eq!(
        row["commission"],
        serde_json::json!({"amount": "17.75", "currency": "USD"})
    );
    assert_eq!(row["pending_commission"]["amount"], "5.50");
    let t = &v["totals"][0];
    assert_eq!(t["clicks"], 128);
    assert_eq!(t["commission"], "17.75");

    w.awin()
        .args(["config", "set", "region", "gb"])
        .assert()
        .success();
    w.json(&["report"]);
    assert_eq!(
        w.stub.to("/reports/advertiser").pop().unwrap().q("region"),
        Some("GB")
    );
}

#[test]
fn offers_and_feeds() {
    let w = World::new();
    let v = w.json(&["offers", "--type", "voucher", "--region", "us"]);
    assert_eq!(v["schema"], "offer-list/v1");
    assert_eq!(v["total"], 2);
    assert_eq!(v["items"][0]["code"], "EXAMPLE10");
    assert_eq!(v["items"][0]["regions"], "US,CA");
    assert_eq!(v["items"][0]["ends"], "2026-12-31");
    assert_eq!(v["items"][1]["regions"], "all");
    let r = w.stub.to("/promotions").pop().unwrap();
    assert_eq!(
        r.path, "/publisher/1000001/promotions",
        "singular publisher"
    );
    let body = r.json();
    assert_eq!(body["filters"]["membership"], "joined");
    assert_eq!(body["filters"]["type"], "voucher");
    assert_eq!(body["filters"]["regionCodes"], serde_json::json!(["US"]));
    assert_eq!(body["pagination"]["pageSize"], 200);

    let f = w.json(&["feeds", "2000001"]);
    assert_eq!(f["schema"], "product-list/v1");
    let r = w.stub.to(".jsonl").pop().unwrap();
    assert_eq!(
        r.header("Accept"),
        Some("*/*"),
        "Awin answers a JSON Accept with a 406"
    );
    assert_eq!(f["items"][0]["id"], "SKU-0001");
    assert_eq!(f["items"][0]["price"], "99.00 USD");
    assert!(f["items"][0]["tracking_link"]
        .as_str()
        .unwrap()
        .contains("awinmid=2000001"));
    assert!(f.get("warnings").is_none());
    let f = w.json(&["feeds", "2000001", "--search", "16"]);
    assert_eq!(f["items"].as_array().unwrap().len(), 1);

    let f = w.json(&["feeds", "2000001", "--locale", "en_GB"]);
    assert_eq!(f["warnings"][0]["code"], "incomplete-feed");
    w.fails(&["feeds", "2000001", "--locale", "fr_FR"], 4);
    w.fails(&["feeds", "2000001", "--locale", "english"], 2);
}

#[test]
fn a_throttled_call_is_tried_again() {
    let w = World::new();
    w.stub.state.lock().unwrap().throttle_once = true;
    let v = w.json(&["accounts"]);
    assert_eq!(v["items"][0]["account_id"], 1000001);
    assert_eq!(w.stub.to("/accounts").len(), 3, "login, the 429, the retry");
}

#[test]
fn the_api_passthrough_reads_with_the_token() {
    let w = World::new();
    let v: Value = {
        let out = w
            .awin()
            .args(["api", "GET", "/accounts"])
            .assert()
            .success();
        serde_json::from_slice(&out.get_output().stdout).unwrap()
    };
    assert_eq!(v["userId"], 3000001);
    w.awin()
        .args([
            "api",
            "GET",
            "/publishers/1000001/programmes",
            "--query",
            "relationship=pending",
        ])
        .assert()
        .success();
    assert_eq!(
        w.stub.to("/programmes").pop().unwrap().q("relationship"),
        Some("pending")
    );
}

#[test]
fn logout_forget_clears_the_token_and_settings() {
    let w = World::new();
    let v = w.json(&["auth", "logout", "--forget"]);
    assert_eq!(v["removed"], true);
    let status = w.json(&["auth", "status"]);
    assert_eq!(status["authenticated"], false);
    assert!(status.get("account").is_none(), "{status}");
    w.fails(&["accounts"], 3);
}
