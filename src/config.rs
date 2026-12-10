//! Non-secret settings (`~/.config/awin/config.json`). The API token is
//! never here: it is in the vault (`store`).

use pk_cli_core::CliError;
use serde::{Deserialize, Serialize};

pub const KEYS: &str = "publisher_id, timezone, region";

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Config {
    /// The publisher account commands act as unless `--account` says
    /// otherwise. Set by `auth login` when the token reaches one publisher,
    /// or by `accounts use <ID>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_id: Option<u64>,
    /// The timezone Awin reads `--since`/`--until` in, one of
    /// [`TIMEZONES`]. Default UTC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// The region the performance report covers, as a two-letter code
    /// (`US`, `GB`, `DE`, ...). Default US.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
}

pub const DEFAULT_TIMEZONE: &str = "UTC";
pub const DEFAULT_REGION: &str = "US";

impl Config {
    pub fn timezone(&self) -> &str {
        self.timezone.as_deref().unwrap_or(DEFAULT_TIMEZONE)
    }

    pub fn region(&self) -> &str {
        self.region.as_deref().unwrap_or(DEFAULT_REGION)
    }

    /// `config set <key> <value>`, checked before it is saved.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), CliError> {
        let value = value.trim();
        if value.is_empty() {
            return Err(CliError::Usage(format!("`{key}`: the value is empty")));
        }
        match key {
            "publisher_id" | "publisher-id" | "account" => {
                self.publisher_id = Some(parse_id(value, "publisher_id")?)
            }
            "timezone" => self.timezone = Some(check_timezone(value)?),
            "region" => self.region = Some(check_region(value)?),
            _ => {
                return Err(CliError::Usage(format!(
                    "unknown key `{key}` (keys: {KEYS})"
                )))
            }
        }
        Ok(())
    }

    pub fn unset(&mut self, key: &str) -> Result<(), CliError> {
        match key {
            "publisher_id" | "publisher-id" | "account" => self.publisher_id = None,
            "timezone" => self.timezone = None,
            "region" => self.region = None,
            _ => {
                return Err(CliError::Usage(format!(
                    "unknown key `{key}` (keys: {KEYS})"
                )))
            }
        }
        Ok(())
    }
}

/// An Awin id (publisher or advertiser): digits only. `what` names it in the
/// error.
pub fn parse_id(value: &str, what: &str) -> Result<u64, CliError> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| CliError::Usage(format!("{what} `{value}` is not an Awin id (digits)")))
}

/// The timezones Awin's legacy API takes, spelled exactly as its
/// timezones page lists them.
pub const TIMEZONES: &[&str] = &[
    "UTC",
    "Europe/London",
    "Europe/Dublin",
    "Europe/Paris",
    "Europe/Berlin",
    "Europe/Helsinki",
    "US/Eastern",
    "US/Central",
    "US/Mountain",
    "US/Pacific",
    "Canada/Eastern",
    "Canada/Central",
    "Canada/Mountain",
    "Canada/Pacific",
    "America/Sao_Paulo",
    "Australia/Sydney",
];

/// One of [`TIMEZONES`], matched without regard to case and given back as
/// Awin spells it.
pub fn check_timezone(value: &str) -> Result<String, CliError> {
    TIMEZONES
        .iter()
        .find(|z| z.eq_ignore_ascii_case(value.trim()))
        .map(|z| z.to_string())
        .ok_or_else(|| {
            CliError::Usage(format!(
                "timezone `{value}` is not one Awin takes: {}",
                TIMEZONES.join(", ")
            ))
        })
}

/// A two-letter region code, upper-cased.
pub fn check_region(value: &str) -> Result<String, CliError> {
    let up = value.trim().to_ascii_uppercase();
    if up.len() == 2 && up.chars().all(|c| c.is_ascii_uppercase()) {
        Ok(up)
    } else {
        Err(CliError::Usage(format!(
            "region `{value}` is not a two-letter country code such as US or GB"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_checks_each_key() {
        let mut c = Config::default();
        c.set("publisher_id", "1000001").unwrap();
        assert_eq!(c.publisher_id, Some(1_000_001));
        assert!(c.set("publisher_id", "abc").is_err());
        assert!(c.set("publisher_id", "0").is_err());
        c.set("timezone", "Europe/London").unwrap();
        assert_eq!(c.timezone(), "Europe/London");
        assert!(c.set("timezone", "Europe London").is_err());
        assert!(c.set("timezone", "America/New_York").is_err());
        c.set("timezone", "us/eastern").unwrap();
        assert_eq!(c.timezone(), "US/Eastern");
        c.set("region", "gb").unwrap();
        assert_eq!(c.region(), "GB");
        assert!(c.set("region", "USA").is_err());
        assert!(c.set("colour", "x").is_err());
        c.unset("timezone").unwrap();
        assert_eq!(c.timezone(), DEFAULT_TIMEZONE);
        c.unset("region").unwrap();
        assert_eq!(c.region(), DEFAULT_REGION);
    }
}
