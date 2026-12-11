//! Built-in check registry: the default check list, the built-in
//! method table, and `--params` validation.

pub mod arbitrary;
pub mod connectivity;
pub mod events;
pub mod fee_stats;
pub mod ledger_entries;
pub mod ledgers;
pub mod retention;
pub mod simple;
pub mod simulate;
pub mod transactions;
pub mod ttl;

pub use arbitrary::ArbitraryMethodCheck;
pub use connectivity::http_connectivity_check;
pub(crate) use connectivity::http_connectivity_check_with_validated;
pub use events::{GetEventsCheck, GET_EVENTS_PAGE_LIMIT};
pub use fee_stats::GetFeeStatsCheck;
pub use ledger_entries::{GetLedgerEntriesCheck, GET_LEDGER_ENTRIES_PROBE_KEY};
pub use ledgers::{GetLedgersCheck, GET_LEDGERS_PAGE_LIMIT};
pub use retention::{RetentionWindowCheck, DEFAULT_MIN_RETENTION, LEDGERS_PER_DAY};
pub use simple::{ResultValidation, SimpleMethodCheck};
pub use simulate::{
    SimulateTransactionCheck, SIMULATE_TRANSACTION_TESTNET_PROBE_ENVELOPE,
    SIMULATE_TRANSACTION_TESTNET_PROBE_TX_HASH,
};
pub use transactions::{GetTransactionCheck, GetTransactionsCheck, GET_TRANSACTIONS_PAGE_LIMIT};
pub use ttl::{ContractTtlCheck, TtlCheckConfig, DEFAULT_TTL_THRESHOLD};

use crate::diagnostics::types::RpcCheck;
use serde_json::Value;

/// All built-in checks that the `check` command runs by default.
///
/// Four are no-parameter method checks; `getEvents`, `getLedgers`, and
/// `getTransactions` derive their own `startLedger` from `getLatestLedger`
/// and fetch one page each (see [`GetEventsCheck`], [`GetLedgersCheck`],
/// and [`GetTransactionsCheck`]); `getLedgerEntries` probes a fixed
/// synthetic key (see [`GetLedgerEntriesCheck`]); `getFeeStats` sends no
/// params (see [`GetFeeStatsCheck`]); `getTransaction` fetches the first
/// transaction of the latest ledger by hash (see [`GetTransactionCheck`]);
/// `simulateTransaction` replays an embedded Testnet probe transaction
/// (see [`SimulateTransactionCheck`]); `retentionWindow` derives the
/// retained-ledger window from `getLedgers` (see [`RetentionWindowCheck`]).
///
/// `contractTtl` is NOT in this list: it only runs when a contract was
/// supplied (`--contract`) or explicitly requested (`--method
/// contractTtl`) — see [`all_checks_with_options`]. Default runs therefore
/// keep exactly the 13 checks they had before the TTL check existed.
pub fn all_checks() -> Vec<Box<dyn RpcCheck + Send + Sync>> {
    all_checks_with_retention(DEFAULT_MIN_RETENTION)
}

/// The default check list with an explicit `retentionWindow` threshold.
fn all_checks_with_retention(threshold: u64) -> Vec<Box<dyn RpcCheck + Send + Sync>> {
    vec![
        Box::new(SimpleMethodCheck {
            method_name: "getHealth",
            description: "Node health status and ledger window bounds.",
            primary_field: Some("status"),
            // Only a result whose `status` is exactly "healthy" proves
            // the node healthy: an unhealthy, missing, or mistyped
            // status must fail, not pass on a 200 alone.
            result_validation: ResultValidation::StringEquals {
                field: "status",
                expected: "healthy",
            },
        }),
        Box::new(SimpleMethodCheck {
            method_name: "getNetwork",
            description: "Network passphrase and protocol version.",
            primary_field: Some("passphrase"),
            // `passphrase` is required: without it the check cannot
            // prove the endpoint's network identity.
            result_validation: ResultValidation::StringField("passphrase"),
        }),
        Box::new(SimpleMethodCheck {
            method_name: "getLatestLedger",
            description: "Latest known ledger sequence, hash, and close time.",
            primary_field: Some("sequence"),
            // `sequence` must be numeric. Live endpoints return a
            // number; a string that parses as an integer is also
            // accepted, matching the ledger-health normalization.
            result_validation: ResultValidation::NumericField("sequence"),
        }),
        Box::new(SimpleMethodCheck {
            method_name: "getVersionInfo",
            description: "RPC server version and Captive Core version.",
            primary_field: Some("version"),
            result_validation: ResultValidation::NonEmptyStringField("version"),
        }),
        Box::new(GetEventsCheck),
        Box::new(GetLedgerEntriesCheck),
        Box::new(GetLedgersCheck),
        Box::new(RetentionWindowCheck { threshold }),
        Box::new(GetTransactionsCheck),
        Box::new(GetFeeStatsCheck),
        Box::new(GetTransactionCheck),
        Box::new(SimulateTransactionCheck),
    ]
}

/// The default check list plus the `contractTtl` check, when it applies,
/// with the `retentionWindow` threshold overridden when given.
///
/// The TTL check is appended when a contract was supplied (`ttl` is
/// `Some`) or when it was explicitly requested (`method_filter` is
/// `Some("contractTtl")` — in which case it runs unconfigured and
/// reports `Skip`). Otherwise the list is exactly [`all_checks`], so
/// default runs keep their 13 checks. `retention_threshold` overrides
/// [`DEFAULT_MIN_RETENTION`] for the `retentionWindow` check; `None`
/// keeps the default.
pub fn all_checks_with_options(
    ttl: Option<TtlCheckConfig>,
    method_filter: Option<&str>,
    retention_threshold: Option<u64>,
) -> Vec<Box<dyn RpcCheck + Send + Sync>> {
    let mut checks =
        all_checks_with_retention(retention_threshold.unwrap_or(DEFAULT_MIN_RETENTION));
    if ttl.is_some() || method_filter == Some("contractTtl") {
        checks.push(Box::new(ContractTtlCheck {
            contract_id: ttl.map(|t| t.contract_id),
            threshold: ttl.map(|t| t.threshold).unwrap_or(DEFAULT_TTL_THRESHOLD),
        }));
    }
    checks
}

/// Names of the methods that have a dedicated built-in check.
pub const BUILTIN_METHODS: &[&str] = &[
    "getHealth",
    "getNetwork",
    "getLatestLedger",
    "getVersionInfo",
    "getEvents",
    "getLedgerEntries",
    "getLedgers",
    "retentionWindow",
    "getTransactions",
    "getFeeStats",
    "getTransaction",
    "simulateTransaction",
    "contractTtl",
];

/// Whether `name` refers to one of the built-in checks ([`BUILTIN_METHODS`]).
pub fn is_builtin_method(name: &str) -> bool {
    BUILTIN_METHODS.contains(&name)
}

/// Validate a JSON-RPC `params` payload supplied as text.
///
/// Accepts a JSON object, array, or `null` (null maps to `Ok(None)`, meaning
/// "no params"). Returns a human-readable error for malformed JSON or a scalar
/// shape (JSON-RPC params must be an object or array).
pub fn validate_params(text: &str) -> Result<Option<Value>, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("--params is not valid JSON: {e}"))?;
    match value {
        Value::Null => Ok(None),
        Value::Object(_) | Value::Array(_) => Ok(Some(value)),
        _ => Err("--params must be a JSON object, array, or null".to_string()),
    }
}
