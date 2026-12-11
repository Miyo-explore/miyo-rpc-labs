//! Diagnostic checks for Stellar JSON-RPC endpoints.
//!
//! Each check is a small, self-contained function that exercises one
//! aspect of the RPC endpoint (connectivity, a specific RPC method,
//! response structure validation, etc.).
//!
//! Checks are composable: [`RpcCheck::run_all`] runs every check in
//! sequence and collects the results.
//!
//! The implementation is split by domain:
//!
//! * `types` — core types: statuses, results, the [`RpcCheck`] trait,
//!   and the aggregate report shape.
//! * `checks` — one module per check family, plus the built-in check
//!   registry (`all_checks`, [`BUILTIN_METHODS`]).
//! * `report` — report orchestration: running, aggregation, summary,
//!   ledger-health analysis, and `--compare` logic.
//! * `xdr` — base64 / minimal XDR reading and ledger-key builders.
//! * `helpers` — shared parsing and failure-result helpers.
//!
//! Every public path that lived in this module before the split is
//! re-exported here, so existing callers (`crate::diagnostics::…`,
//! `miyo_rpc::diagnostics::…`) keep working unchanged.

pub(crate) mod checks;
pub mod context;
mod helpers;
mod report;
#[cfg(test)]
mod tests;
mod types;
mod xdr;

pub use context::{RunContext, SharedCall};

pub use checks::{
    all_checks, all_checks_with_options, http_connectivity_check, is_builtin_method,
    validate_params, ArbitraryMethodCheck, ContractTtlCheck, GetEventsCheck, GetFeeStatsCheck,
    GetLedgerEntriesCheck, GetLedgersCheck, GetTransactionCheck, GetTransactionsCheck,
    ResultValidation, RetentionWindowCheck, SimpleMethodCheck, SimulateTransactionCheck,
    TtlCheckConfig, BUILTIN_METHODS, DEFAULT_MIN_RETENTION, DEFAULT_TTL_THRESHOLD,
    GET_EVENTS_PAGE_LIMIT, GET_LEDGERS_PAGE_LIMIT, GET_LEDGER_ENTRIES_PROBE_KEY,
    GET_TRANSACTIONS_PAGE_LIMIT, LEDGERS_PER_DAY, SIMULATE_TRANSACTION_TESTNET_PROBE_ENVELOPE,
    SIMULATE_TRANSACTION_TESTNET_PROBE_TX_HASH,
};
pub use types::{
    worst_status, CheckResult, CheckStatus, DiagnosticReport, IssueCategory, ReportSummary,
    RpcCheck,
};
pub use xdr::{contract_code_ledger_key, contract_instance_ledger_key};
