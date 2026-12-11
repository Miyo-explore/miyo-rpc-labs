//! Core diagnostic types: check statuses and results, the [`RpcCheck`]
//! trait, and the aggregate [`DiagnosticReport`] shape.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::error::MiyoError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The outcome of a diagnostic check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    /// The check completed and the endpoint behaved as expected.
    Pass,
    /// The check completed but the endpoint did not behave as expected.
    Fail,
    /// The check completed, but the result is suspicious enough to flag
    /// without failing the run: the endpoint answered, yet the observed
    /// state (e.g. a ledger that does not advance across `--runs N`)
    /// suggests it is stale or inconsistent. Warn never changes the exit
    /// code — only `Fail` does.
    Warn,
    /// The check could not be performed (e.g., a prior check failed and this
    /// check depends on it, or the method is not applicable).
    Skip,
}

/// Determine the worst (highest-precedence) status from a set of results.
///
/// Precedence: Fail > Warn > Skip > Pass. A `Fail` in any run must never be
/// hidden by `Warn`, `Skip`, or `Pass` in another run, and a `Warn` must
/// never be hidden by `Skip` or `Pass` — but a `Warn` is not a failure, so
/// it never outranks `Fail` and never changes the exit code.
pub fn worst_status(statuses: &[CheckStatus]) -> CheckStatus {
    if statuses.contains(&CheckStatus::Fail) {
        CheckStatus::Fail
    } else if statuses.contains(&CheckStatus::Warn) {
        CheckStatus::Warn
    } else if statuses.contains(&CheckStatus::Skip) {
        CheckStatus::Skip
    } else {
        CheckStatus::Pass
    }
}

/// Coarse category of an issue when a check fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueCategory {
    /// DNS, connection, timeout.
    Transport,
    /// HTTP 4xx or 5xx status.
    HttpError,
    /// HTTP 429: the endpoint is reachable but is rate-limiting this client.
    RateLimited,
    /// Response body was not valid JSON / malformed RPC structure.
    MalformedResponse,
    /// JSON-RPC error object returned by the server.
    JsonRpcError,
    /// Method not available on this endpoint.
    UnsupportedMethod,
    /// A `simulateTransaction` result-level error: the method answered but
    /// the invocation failed to simulate.
    SimulationError,
    /// Response field missing or wrong type.
    MissingField,
    /// Any other issue.
    Other,
}

impl IssueCategory {
    pub fn from_error(err: &MiyoError) -> Self {
        use crate::error::ErrorCategory;
        match err.category() {
            ErrorCategory::Transport => IssueCategory::Transport,
            ErrorCategory::ServerError => IssueCategory::HttpError,
            ErrorCategory::ClientError => IssueCategory::HttpError,
            ErrorCategory::RateLimited => IssueCategory::RateLimited,
            ErrorCategory::MalformedResponse => IssueCategory::MalformedResponse,
            ErrorCategory::UnsupportedMethod => IssueCategory::UnsupportedMethod,
            ErrorCategory::SimulationError => IssueCategory::SimulationError,
            ErrorCategory::JsonRpcError => IssueCategory::JsonRpcError,
            ErrorCategory::Configuration => IssueCategory::Other,
            ErrorCategory::Unknown => IssueCategory::Other,
        }
    }
}

/// The result of a single diagnostic check.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    /// Name of the check (e.g., "getHealth").
    pub name: String,
    /// Overall status.
    pub status: CheckStatus,
    /// When the check was performed (ISO 8601).
    pub timestamp: String,
    /// Duration of the underlying request. Only present if a request was made.
    pub duration_ms: Option<u64>,
    /// HTTP status code if an HTTP response was received.
    pub http_status: Option<u16>,
    /// Sanitized endpoint identifier (no secrets).
    pub endpoint: String,
    /// For Pass/Skip: summary fields from the response.
    /// For Fail: structured error details.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<IssueCategory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// Steps to reproduce the observed behavior.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

/// A single diagnostic check. Implementors define the `run` method.
///
/// `run` receives the per-run [`RunContext`](crate::diagnostics::RunContext)
/// alongside the client. Checks that need a shared resolution (latest
/// ledger, network identity, a ledger/transaction page) read it from the
/// context instead of issuing their own call, so every check in one run
/// observes the same answer. Checks that do not need a shared value
/// ignore the context.
pub trait RpcCheck {
    /// Human-readable name of this check.
    fn name(&self) -> &str;

    /// Run the check against the given client. Returns a [`CheckResult`].
    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>>;
}

/// Aggregate report of all checks run against an endpoint.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticReport {
    /// Tool version.
    pub tool_version: String,
    /// Sanitized endpoint URL.
    pub endpoint: String,
    /// Number of diagnostic runs performed (1 for a single pass).
    pub runs: usize,
    /// All individual check results.
    pub checks: Vec<CheckResult>,
    /// Overall summary.
    pub summary: ReportSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportSummary {
    /// Total checks executed (not skipped).
    pub ran: u32,
    /// Number of passing checks.
    pub passed: u32,
    /// Number of failing checks.
    pub failed: u32,
    /// Number of checks that passed with a warning (counted in `ran`,
    /// not in `passed`). Warn never changes the exit code.
    pub warned: u32,
    /// Number of skipped checks.
    pub skipped: u32,
    /// Total number of diagnostic runs.
    pub total_runs: u32,
}
