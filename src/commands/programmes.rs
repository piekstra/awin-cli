//! `awin programmes`, `awin programme <ID>`, `awin commission-groups <ID>`.

use pk_cli_core::{output, CliError, Paged};
use serde_json::Value;

use super::{one_line, Ctx};
use crate::awin;
use crate::cli::{ProgrammeArgs, ProgrammesArgs, Relationship};
use crate::config::{check_region, parse_id};

pub fn list(ctx: &Ctx, a: &ProgrammesArgs) -> Result<(), CliError> {
    let country = a.country.as_deref().map(check_region).transpose()?;
    if a.include_hidden && a.relationship != Relationship::Any {
        return Err(CliError::Usage(
            "--include-hidden goes with --relationship any: Awin applies it only to the whole \
             directory"
                .into(),
        ));
    }
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let relationship = match a.relationship {
        Relationship::Any => None,
        r => Some(r.as_awin()),
    };
    let mut rows = awin::programmes(
        &client,
        publisher,
        relationship,
        country.as_deref(),
        a.include_hidden,
    )?;
    if let Some(needle) = &a.name {
        let needle = needle.to_lowercase();
        rows.retain(|r| {
            r["name"]
                .as_str()
                .is_some_and(|n| n.to_lowercase().contains(&needle))
        });
    }
    let total = rows.len();
    if let Some(n) = a.limit {
        rows.truncate(n);
    }
    let mut page = Paged::new("programme", rows);
    page.total = Some(total as u64);
    if ctx.json() {
        page.emit(true);
    } else {
        let view: Vec<Value> = page
            .items
            .iter()
            .map(|r| {
                let mut v = r.clone();
                if let Some(n) = v["name"].as_str() {
                    v["name"] = one_line(n, 40).into();
                }
                v
            })
            .collect();
        output::table(&output::table_view(
            &view,
            &[
                "advertiser_id",
                "name",
                "status",
                "region",
                "currency",
                "sector",
            ],
        ));
        if total > page.items.len() {
            eprintln!("{} of {total} shown", page.items.len());
        }
    }
    Ok(())
}

pub fn get(ctx: &Ctx, a: &ProgrammeArgs) -> Result<(), CliError> {
    let advertiser = parse_id(&a.advertiser_id, "the advertiser id")?;
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let mut details = awin::programme_details(&client, publisher, advertiser)?;
    // Commission groups answer only for a joined programme; elsewhere the
    // range in the details stands alone.
    let joined = details["membership"].as_str() == Some("joined");
    if joined {
        match awin::commission_groups(&client, publisher, advertiser) {
            Ok(groups) if !groups.is_empty() => {
                details["commission_groups"] = Value::Array(groups);
            }
            Ok(_) => {}
            Err(e) if ctx.common.verbose => eprintln!("commission groups: {e}"),
            Err(_) => {}
        }
    }
    output::emit(ctx.json(), "programme", details, |v| {
        let mut shown = v.clone();
        if let Some(o) = shown.as_object_mut() {
            o.remove("description");
            if let Some(d) = v["description"].as_str() {
                o.insert("description".into(), one_line(d, 200).into());
            }
            if v.get("commission").is_none() {
                // Awin gave a pending programme an empty commissionRange.
                o.insert(
                    "commission".into(),
                    "none in Awin's answer; see the profile page".into(),
                );
            }
            o.insert(
                "cookie_length".into(),
                "not in Awin's API; see the profile page".into(),
            );
        }
        output::kv(&shown, 0);
    });
    Ok(())
}

pub fn commission_groups(ctx: &Ctx, a: &ProgrammeArgs) -> Result<(), CliError> {
    let advertiser = parse_id(&a.advertiser_id, "the advertiser id")?;
    let cfg = ctx.config()?;
    let publisher = ctx.publisher_id(&cfg)?;
    let transport = ctx.transport()?;
    let client = ctx.client(&transport)?;
    let groups = awin::commission_groups(&client, publisher, advertiser)?;
    let mut page = Paged::new("commission-group", groups);
    page.total = Some(page.items.len() as u64);
    if ctx.json() {
        page.emit(true);
    } else {
        output::table(&output::table_view(
            &page.items,
            &["group_id", "code", "name", "rate"],
        ));
    }
    Ok(())
}
