//! awin: an Awin publisher account from the command line, through Awin's
//! official Publisher API. `main` parses the command tree and dispatches;
//! the modules hold the rest so the tests can reach them.

pub mod awin;
pub mod cli;
pub mod client;
pub mod commands;
pub mod config;
pub mod range;
pub mod store;

pub const BIN: &str = "awin";
pub const REPO: &str = "piekstra/awin-cli";

/// Unix seconds now.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
