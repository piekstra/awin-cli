//! `awin link <ADVERTISER_ID> <URL> [--clickref REF] [--shorten]` and
//! `awin link-quota`.
//!
//! Awin's link builder makes a tracking link and changes nothing in the
//! account, so `link` asks no confirmation. `--dry-run` shows the request
//! and reads no token. `--local` builds the link in Awin's documented
//! `cread.php` form without a request, for an advertiser that refuses the
//! link builder or a run without a token.

use pk_cli_core::transport::percent_encode;
use pk_cli_core::{output, CliError};
use serde_json::{json, Map, Value};

use super::Ctx;
use crate::awin;
use crate::cli::LinkArgs;
use crate::config::parse_id;

/// Awin: "Limit ClickRef names to 50 characters or you won't see the full
/// reference in your Click Reference report."
pub const MAX_CLICKREF: usize = 50;

/// The tracking host Awin's documented links use.
pub const CREAD: &str = "https://www.awin1.com/cread.php";

pub fn run(ctx: &Ctx, a: &LinkArgs) -> Result<(), CliError> {
    let advertiser = parse_id(&a.advertiser_id, "the advertiser id")?;
    if let Some(d) = &a.destination {
        check_destination(d)?;
    }
    if let Some(r) = &a.clickref {
        check_clickref(r, "--clickref")?;
    }
    if let Some(c) = &a.campaign {
        check_clickref(c, "--campaign")?;
    }
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    if a.local {
        let url = local_link(
            advertiser,
            publisher,
            a.destination.as_deref(),
            a.clickref.as_deref(),
            a.campaign.as_deref(),
        );
        return emit(ctx, advertiser, publisher, a, &url, None, "local");
    }
    let body = awin::link_body(
        advertiser,
        a.destination.as_deref(),
        a.clickref.as_deref(),
        a.campaign.as_deref(),
        a.shorten,
    );
    let path = format!("/publishers/{publisher}/linkbuilder/generate");
    if a.dry_run {
        output::emit(
            ctx.json(),
            "tracking-link",
            json!({
                "dry_run": true,
                "method": "POST",
                "url": format!("{}{path}", crate::client::API_ROOT),
                "body": body,
            }),
            |v| {
                println!("Would send POST {}", v["url"].as_str().unwrap_or(""));
                println!("{}", v["body"]);
            },
        );
        return Ok(());
    }
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let (url, short) = awin::generate_link(&client, publisher, &body)?;
    if a.shorten && short.is_none() {
        ctx.note("Awin gave no short link (the 24-hour quota may be used up: `awin link-quota`).");
    }
    emit(
        ctx,
        advertiser,
        publisher,
        a,
        &url,
        short.as_deref(),
        "link-builder",
    )
}

fn emit(
    ctx: &Ctx,
    advertiser: u64,
    publisher: u64,
    a: &LinkArgs,
    url: &str,
    short: Option<&str>,
    source: &str,
) -> Result<(), CliError> {
    let mut o = Map::new();
    o.insert("advertiser_id".into(), advertiser.into());
    o.insert("publisher_id".into(), publisher.into());
    if let Some(d) = &a.destination {
        o.insert("destination".into(), d.clone().into());
    }
    if let Some(r) = &a.clickref {
        o.insert("clickref".into(), r.clone().into());
    }
    if let Some(c) = &a.campaign {
        o.insert("campaign".into(), c.clone().into());
    }
    o.insert("url".into(), url.into());
    if let Some(s) = short {
        o.insert("short_url".into(), s.into());
    }
    o.insert("source".into(), source.into());
    output::emit(ctx.json(), "tracking-link", Value::Object(o), |v| {
        // The link alone on stdout, so `$(awin link …)` is the link.
        let pick = v["short_url"].as_str().or(v["url"].as_str()).unwrap_or("");
        println!("{pick}");
    });
    Ok(())
}

/// Awin's documented link: `awinmid`, `awinaffid`, then `campaign` and
/// `clickref` ("add ClickRefs before the destination URL"), then `ued`, the
/// destination encoded once; without `ued` the click lands on the
/// advertiser's default page.
pub fn local_link(
    advertiser: u64,
    publisher: u64,
    destination: Option<&str>,
    clickref: Option<&str>,
    campaign: Option<&str>,
) -> String {
    let mut url = format!("{CREAD}?awinmid={advertiser}&awinaffid={publisher}");
    if let Some(c) = campaign {
        url.push_str(&format!("&campaign={}", percent_encode(c)));
    }
    if let Some(r) = clickref {
        url.push_str(&format!("&clickref={}", percent_encode(r)));
    }
    if let Some(d) = destination {
        url.push_str(&format!("&ued={}", percent_encode(d)));
    }
    url
}

pub fn quota(ctx: &Ctx) -> Result<(), CliError> {
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let q = awin::link_quota(&client, publisher)?;
    output::emit(ctx.json(), "link-quota", q, |v| output::kv(v, 0));
    Ok(())
}

/// An http(s) address with a host: the page the link lands on.
pub fn check_destination(url: &str) -> Result<(), CliError> {
    let refuse = || {
        CliError::Usage(format!(
            "`{url}` is not a web address; give the page as https://..."
        ))
    };
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(refuse)?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    let ok = host.contains('.')
        && !host.starts_with('.')
        && !host.ends_with('.')
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && !url.chars().any(char::is_whitespace);
    if ok {
        Ok(())
    } else {
        Err(refuse())
    }
}

/// Lowercase letters, digits, `-`, `_` and `.`, at most [`MAX_CLICKREF`]:
/// inside Awin's approved characters, lowercase as Awin asks ("Always use
/// lowercase letters"), and needing no escaping.
pub fn check_clickref(r: &str, flag: &str) -> Result<(), CliError> {
    let ok = !r.is_empty()
        && r.len() <= MAX_CLICKREF
        && r.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "-_.".contains(c));
    if ok {
        Ok(())
    } else {
        Err(CliError::Usage(format!(
            "{flag} `{r}`: use 1 to {MAX_CLICKREF} lowercase letters, digits, `-`, `_` or `.`"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_are_web_addresses() {
        for ok in [
            "https://www.example.com/products/pixoo-64",
            "http://shop.example.com",
            "https://www.example.com:8443/a?b=c#d",
        ] {
            check_destination(ok).unwrap();
        }
        for bad in [
            "www.example.com",
            "ftp://www.example.com/",
            "https://localhost/",
            "https://exa mple.com/",
            "https:///path",
            "javascript:alert(1)",
        ] {
            assert_eq!(check_destination(bad).unwrap_err().exit_code(), 2, "{bad}");
        }
    }

    #[test]
    fn clickrefs_are_plain() {
        check_clickref("tiktok-2026-12-post_3.v2", "--clickref").unwrap();
        for bad in ["", "has space", "a&b", "ü", "TikTok"] {
            assert!(check_clickref(bad, "--clickref").is_err(), "{bad}");
        }
        check_clickref(&"x".repeat(MAX_CLICKREF), "--clickref").unwrap();
        assert!(check_clickref(&"x".repeat(MAX_CLICKREF + 1), "--clickref").is_err());
    }

    #[test]
    fn a_link_without_a_destination_lands_on_the_default_page() {
        assert_eq!(
            local_link(2_000_001, 1_000_001, None, Some("x"), None),
            "https://www.awin1.com/cread.php?awinmid=2000001&awinaffid=1000001&clickref=x"
        );
        let body = crate::awin::link_body(2_000_001, None, None, None, false);
        assert!(body.get("destinationUrl").is_none());
        assert!(body.get("parameters").is_none());
    }

    #[test]
    fn a_local_link_follows_awins_documented_form() {
        assert_eq!(
            local_link(
                2_000_001,
                1_000_001,
                Some("https://www.example.com/products/pixel-64?colour=black"),
                Some("tiktok-post-1"),
                Some("launch")
            ),
            "https://www.awin1.com/cread.php?awinmid=2000001&awinaffid=1000001&campaign=launch\
             &clickref=tiktok-post-1&ued=https%3A%2F%2Fwww.example.com%2Fproducts%2Fpixel-64%3F\
             colour%3Dblack"
        );
        assert_eq!(
            local_link(
                2_000_001,
                1_000_001,
                Some("https://www.example.com/"),
                None,
                None
            ),
            "https://www.awin1.com/cread.php?awinmid=2000001&awinaffid=1000001&ued=https%3A%2F%2F\
             www.example.com%2F"
        );
    }
}
