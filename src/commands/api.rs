//! `awin api <METHOD> <PATH> [--query k=v] [--data JSON]`: one request to
//! Awin's API with the token. The path is relative to https://api.awin.com;
//! a full URL is refused, so the token never travels elsewhere.

use pk_cli_core::transport::HttpRequest;
use pk_cli_core::{confirm, output, CliError};
use serde_json::{json, Value};

use super::Ctx;
use crate::cli::ApiCmd;

pub fn run(ctx: &Ctx, a: &ApiCmd) -> Result<(), CliError> {
    let method = a.api.parsed_method()?.as_str().to_string();
    let body = a.api.parsed_body()?;
    if !a.api.path.starts_with('/') {
        return Err(CliError::Usage(
            "the path starts with `/` and is relative to https://api.awin.com (`/accounts`)".into(),
        ));
    }
    let query = a
        .query
        .iter()
        .map(|q| {
            q.split_once('=')
                .filter(|(k, _)| !k.is_empty())
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .ok_or_else(|| CliError::Usage(format!("--query `{q}` is not name=value")))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if a.dry_run {
        output::emit(
            ctx.json(),
            "api-request",
            json!({
                "dry_run": true,
                "method": method,
                "url": format!("{}{}", crate::client::API_ROOT, a.api.path),
                "query": query.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
                "body": body,
            }),
            |v| {
                println!(
                    "Would send {} {}",
                    v["method"].as_str().unwrap_or(""),
                    v["url"].as_str().unwrap_or("")
                );
                if !v["body"].is_null() {
                    println!("{}", v["body"]);
                }
            },
        );
        return Ok(());
    }
    if method != "GET" {
        confirm::gate(
            &ctx.common,
            a.force,
            &format!("Send {method} {} to Awin?", a.api.path),
        )?;
    }
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let url = client.url(&a.api.path);
    let text = body.as_ref().map(Value::to_string);
    let pairs: Vec<(&str, String)> = query.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    let resp = client.send(|| {
        let r = HttpRequest::new(method.clone(), url.clone()).query(&pairs);
        match &text {
            Some(t) => r.header("Content-Type", "application/json").body(t.clone()),
            None => r,
        }
    })?;
    match serde_json::from_str::<Value>(&resp.body) {
        Ok(v) => output::json(&v),
        Err(_) => println!("{}", resp.body),
    }
    Ok(())
}
