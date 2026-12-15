//! The command tree.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use clap_complete::Shell;
use pk_cli_core::CommonArgs;
use pk_cli_selfupdate::SelfUpdateArgs;

/// An Awin publisher account through Awin's official Publisher API: the
/// programmes and their commission, tracking links, transactions, and the
/// performance report. Unofficial; not affiliated with or endorsed by Awin.
#[derive(Parser, Debug)]
#[command(name = "awin", version, long_version = pk_cli_core::version!(), long_about = None)]
pub struct Cli {
    #[command(flatten)]
    pub common: CommonArgs,

    /// The publisher account to act as (default: the `publisher_id`
    /// setting, which `auth login` sets when the token reaches one).
    #[arg(
        short = 'a',
        long,
        global = true,
        value_name = "PUBLISHER_ID",
        env = "AWIN_ACCOUNT"
    )]
    pub account: Option<String>,

    /// Config file location (default ~/.config/awin/config.json).
    #[arg(long, global = true, value_name = "PATH", env = "AWIN_CONFIG")]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// The API token: store it, check it, remove it.
    #[command(subcommand)]
    Auth(AuthCmd),
    /// The accounts the token reaches (account-list/v1); `accounts use <ID>`
    /// picks the publisher account commands act as.
    Accounts(AccountsArgs),
    /// Advertiser programmes by relationship: joined, pending, not joined
    /// (programme-list/v1).
    #[command(visible_alias = "programs")]
    Programmes(ProgrammesArgs),
    /// One advertiser's programme: membership, commission, region, KPIs, and
    /// the profile page that shows the cookie length, which Awin's API does
    /// not give (programme/v1).
    #[command(visible_alias = "program")]
    Programme(ProgrammeArgs),
    /// One advertiser's commission groups: what each kind of sale pays
    /// (commission-group-list/v1).
    CommissionGroups(ProgrammeArgs),
    /// A tracking link to a page on an advertiser's site, through Awin's link
    /// builder (tracking-link/v1). `--json` gives the link as `.url`.
    Link(LinkArgs),
    /// How many short links the link builder may still make in the last 24
    /// hours (link-quota/v1).
    LinkQuota,
    /// Transactions (sales and leads) in a date range, with their commission
    /// (transaction-list/v1). Ranges over 31 days are fetched 31 days at a
    /// time.
    Transactions(TransactionsArgs),
    /// Clicks, sales and commission per advertiser in a date range
    /// (advertiser-report/v1).
    Report(ReportArgs),
    /// Advertisers' promotions and voucher codes (offer-list/v1).
    Offers(OffersArgs),
    /// The products in a joined advertiser's product feed (Awin's Enhanced
    /// feed), with their tracking links (product-list/v1).
    Feeds(FeedsArgs),
    /// One request to Awin's API with the token: `awin api GET /accounts`.
    /// Anything but GET asks first unless --force.
    Api(ApiCmd),
    /// Non-secret settings: publisher_id, timezone, region.
    #[command(subcommand)]
    Config(ConfigCmd),
    /// Update to the latest release from GitHub.
    SelfUpdate(SelfUpdateArgs),
    /// Print a shell completion script.
    Completions { shell: Shell },
    /// Machine-readable capability discovery (cli-info/v1).
    Info,
}

#[derive(Subcommand, Debug)]
pub enum AuthCmd {
    /// Store the API token from Awin's API Credentials page, read from
    /// standard input (--stdin), an environment variable (--from-env) or a
    /// hidden prompt, after Awin accepts it.
    Login(LoginCmd),
    /// Whether a token is stored (auth-status/v1). Reads no keychain item;
    /// --check also asks Awin whether it accepts the token.
    Status(StatusArgs),
    /// Remove the stored token; --forget also removes the vault's key and
    /// the settings.
    Logout(pk_cli_auth::LogoutArgs),
    /// Store a token without checking it with Awin (--stdin or --from-env).
    SetCredential(pk_cli_auth::SetCredentialArgs),
    /// Read the vault's key from the keychain past every cache and say
    /// whether macOS had to ask (auth-key/v1). The first command to run after
    /// an install; answer its dialog with Always Allow.
    Key(pk_cli_auth::KeyArgs),
}

#[derive(Args, Debug)]
pub struct LoginCmd {
    #[command(flatten)]
    pub login: pk_cli_auth::LoginArgs,
}

#[derive(Args, Debug)]
pub struct StatusArgs {
    /// Also ask Awin whether it accepts the token: one request, which reads
    /// the keychain.
    #[arg(long)]
    pub check: bool,
}

#[derive(Args, Debug)]
pub struct AccountsArgs {
    #[command(subcommand)]
    pub cmd: Option<AccountsCmd>,
}

#[derive(Subcommand, Debug)]
pub enum AccountsCmd {
    /// The accounts the token reaches (the default).
    #[command(visible_alias = "ls")]
    List,
    /// Act as this publisher account from now on (sets `publisher_id`).
    /// Checks the token reaches it unless --no-verify.
    Use {
        /// The publisher id, as `accounts` lists it.
        id: String,
        /// Set it without asking Awin.
        #[arg(long)]
        no_verify: bool,
    },
}

/// The relationship between the publisher and an advertiser's programme,
/// as Awin names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Relationship {
    Joined,
    Pending,
    Suspended,
    Rejected,
    #[value(name = "notjoined", alias = "not-joined")]
    NotJoined,
    /// Every programme in Awin's directory, in any state.
    Any,
}

impl Relationship {
    pub fn as_awin(self) -> &'static str {
        match self {
            Relationship::Joined => "joined",
            Relationship::Pending => "pending",
            Relationship::Suspended => "suspended",
            Relationship::Rejected => "rejected",
            Relationship::NotJoined => "notjoined",
            Relationship::Any => "any",
        }
    }
}

#[derive(Args, Debug)]
pub struct ProgrammesArgs {
    /// Which programmes: joined (default), pending, suspended, rejected,
    /// notjoined, or any (Awin's whole directory).
    #[arg(long, value_enum, default_value_t = Relationship::Joined)]
    pub relationship: Relationship,
    /// Only programmes in this country (two-letter code, e.g. US).
    #[arg(long, value_name = "CC")]
    pub country: Option<String>,
    /// Include programmes the advertiser keeps hidden from the directory
    /// (with --relationship any only, as Awin allows).
    #[arg(long)]
    pub include_hidden: bool,
    /// Only programmes whose name holds this text (case-insensitive).
    #[arg(long, value_name = "TEXT")]
    pub name: Option<String>,
    /// The most programmes to list.
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

#[derive(Args, Debug)]
pub struct ProgrammeArgs {
    /// The advertiser's id (Divoom's is 105457).
    pub advertiser_id: String,
}

#[derive(Args, Debug)]
pub struct LinkArgs {
    /// The advertiser's id (Divoom's is 105457).
    pub advertiser_id: String,
    /// The page the link lands on, on the advertiser's site (https://...).
    /// Without it the link lands on the advertiser's default page.
    pub destination: Option<String>,
    /// A click reference Awin reports back on the sale (clickref), to tell
    /// which post or page the click came from: up to 50 lowercase letters,
    /// digits, `-`, `_` or `.`.
    #[arg(long, value_name = "REF")]
    pub clickref: Option<String>,
    /// A campaign name Awin's campaign report groups clicks and sales by
    /// (same characters as --clickref).
    #[arg(long, value_name = "NAME")]
    pub campaign: Option<String>,
    /// Also ask Awin for a short link (tidd.ly/...), from a quota of short
    /// links per 24 hours (`awin link-quota`).
    #[arg(long, conflicts_with = "local")]
    pub shorten: bool,
    /// Build the link here in Awin's documented form
    /// (awin1.com/cread.php?awinmid=...&awinaffid=...&ued=...), with no
    /// request and no token: for an advertiser whose programme refuses the
    /// link builder.
    #[arg(long, conflicts_with = "dry_run")]
    pub local: bool,
    /// Show the request without sending it.
    #[arg(long)]
    pub dry_run: bool,
}

/// A transaction's state at Awin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TxStatus {
    Pending,
    Approved,
    Declined,
    Deleted,
}

impl TxStatus {
    pub fn as_awin(self) -> &'static str {
        match self {
            TxStatus::Pending => "pending",
            TxStatus::Approved => "approved",
            TxStatus::Declined => "declined",
            TxStatus::Deleted => "deleted",
        }
    }
}

/// Which date a range is read against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DateType {
    /// When the sale happened (default).
    Transaction,
    /// When the advertiser approved or declined it.
    Validation,
    /// When the advertiser last amended it.
    Amendment,
}

impl DateType {
    pub fn as_awin(self) -> &'static str {
        match self {
            DateType::Transaction => "transaction",
            DateType::Validation => "validation",
            DateType::Amendment => "amendment",
        }
    }
}

#[derive(Args, Debug)]
pub struct TransactionsArgs {
    /// The first day, inclusive (YYYY-MM-DD; default 30 days before --until).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub since: Option<String>,
    /// The last day, inclusive (YYYY-MM-DD; default today, UTC).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub until: Option<String>,
    /// Only transactions in this state.
    #[arg(long, value_enum)]
    pub status: Option<TxStatus>,
    /// Only this advertiser's transactions.
    #[arg(long, value_name = "ID")]
    pub advertiser: Option<String>,
    /// Read the range against the sale's date (default) or its validation
    /// date.
    #[arg(long, value_enum, default_value_t = DateType::Transaction)]
    pub date_type: DateType,
    /// The timezone the dates are in (default: the `timezone` setting, else
    /// UTC).
    #[arg(long, value_name = "TZ")]
    pub timezone: Option<String>,
    /// The most transactions to list, newest first.
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

#[derive(Args, Debug)]
pub struct ReportArgs {
    /// The first day, inclusive (YYYY-MM-DD; default 30 days before --until).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub since: Option<String>,
    /// The last day, inclusive (YYYY-MM-DD; default today, UTC).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub until: Option<String>,
    /// The region the report covers (default: the `region` setting, else
    /// US).
    #[arg(long, value_name = "CC")]
    pub region: Option<String>,
    /// The timezone the dates are in (default: the `timezone` setting, else
    /// UTC).
    #[arg(long, value_name = "TZ")]
    pub timezone: Option<String>,
    /// Read the range against the sale's date (default) or its validation
    /// date.
    #[arg(long, value_enum, default_value_t = DateType::Transaction)]
    pub date_type: DateType,
}

#[derive(Args, Debug)]
pub struct OffersArgs {
    /// Only this advertiser's offers; repeat for more.
    #[arg(long = "advertiser", value_name = "ID")]
    pub advertisers: Vec<String>,
    /// Promotions, voucher codes, or both (default).
    #[arg(long = "type", value_enum, default_value_t = OfferType::All)]
    pub offer_type: OfferType,
    /// Running now (default), starting soon, or ending soon.
    #[arg(long, value_enum, default_value_t = OfferStatus::Active)]
    pub status: OfferStatus,
    /// Only offers for this region (two-letter code).
    #[arg(long, value_name = "CC")]
    pub region: Option<String>,
    /// Offers of joined programmes (default) or of every programme.
    #[arg(long)]
    pub all_programmes: bool,
    /// The most offers to list.
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OfferType {
    All,
    Promotion,
    Voucher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OfferStatus {
    Active,
    #[value(name = "expiring-soon")]
    ExpiringSoon,
    Upcoming,
}

#[derive(Args, Debug)]
pub struct FeedsArgs {
    /// The advertiser whose feed to read (Divoom's is 105457).
    pub advertiser_id: String,
    /// The feed's language and country, as Awin names it (en_US, en_GB,
    /// de_DE, ...).
    #[arg(long, value_name = "LOCALE", default_value = "en_US")]
    pub locale: String,
    /// Only products whose title holds this text (case-insensitive).
    #[arg(long, value_name = "TEXT")]
    pub search: Option<String>,
    /// The most products to list.
    #[arg(long, value_name = "N")]
    pub limit: Option<usize>,
}

#[derive(Args, Debug)]
pub struct ApiCmd {
    #[command(flatten)]
    pub api: pk_cli_http::ApiArgs,
    /// A query parameter, `name=value`; repeat for more.
    #[arg(long = "query", value_name = "NAME=VALUE")]
    pub query: Vec<String>,
    /// Send a request other than GET without asking.
    #[arg(long)]
    pub force: bool,
    /// Show the request without sending it.
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Subcommand, Debug)]
pub enum ConfigCmd {
    /// Print the resolved config file path.
    Path,
    /// Show the effective configuration.
    Show,
    /// Set a config key: publisher_id, timezone or region.
    Set { key: String, value: String },
    /// Remove a config key.
    Unset { key: String },
}
