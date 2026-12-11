//! [`RetentionWindowCheck`]: the built-in `retentionWindow` check.

use super::ledgers::GET_LEDGERS_PAGE_LIMIT;
use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{
    fail_result, fail_result_with_duration, parse_ledger_sequence, parse_u64_field,
};
use crate::diagnostics::types::{CheckResult, CheckStatus, IssueCategory, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Ledgers per day at ~5 s per ledger close (17280). The unit the
/// `retentionWindow` check reports `retained_days_approx` in, and the
/// value of [`DEFAULT_MIN_RETENTION`].
pub const LEDGERS_PER_DAY: u64 = 17_280;

/// Default minimum-retention threshold in ledgers for the
/// `retentionWindow` check (17280 ≈ 1 day). Retained ledgers at or
/// below this threshold report `Warn`; the boundary is inclusive.
///
/// Measured live 2026-11-27: Testnet retains ~120,959 ledgers
/// (~7.0 days), Futurenet ~31,346 (~1.8 days). Futurenet's whole
/// history is only ~31k ledgers, so any threshold above that would
/// Warn on a healthy official network; 17280 clears both with margin
/// while still catching an endpoint that keeps less than a day of
/// history. Mainnet was unmeasurable from this VM at measurement time
/// (transport failure to soroban-mainnet.stellar.org); the threshold
/// choice does not depend on it, since Futurenet is the binding
/// constraint. Same 1-day convention as [`DEFAULT_TTL_THRESHOLD`].
pub const DEFAULT_MIN_RETENTION: u64 = LEDGERS_PER_DAY;

/// A built-in check for the endpoint's ledger retention window.
///
/// Reuses the data the `getLedgers` check already fetches: it first asks
/// `getLatestLedger` for the latest sequence, then requests one page of
/// ledgers (`pagination.limit` = [`GET_LEDGERS_PAGE_LIMIT`], starting at
/// that ledger) and reads `latestLedger` / `oldestLedger` from the
/// response. The verdict is `retained_ledgers = latestLedger -
/// oldestLedger`, reported alongside `retained_days_approx`
/// (retained / [`LEDGERS_PER_DAY`], ~5 s per ledger).
///
/// Verdicts: retained ledgers at or below `--min-retention` (default
/// [`DEFAULT_MIN_RETENTION`]) report `Warn` — the boundary is inclusive,
/// consistent with the Warn tier: counted in `ran`, not in `passed`,
/// exit code unchanged. **Exception: zero retained ledgers is a `Fail`,
/// not a `Warn` — an endpoint keeping no history at all is not merely
/// short on history.** A response with no usable `latestLedger` or
/// `oldestLedger` is a `Skip` (the window cannot be computed), not a
/// Fail — the old code silently substituted the `getLatestLedger`
/// sequence for a missing `latestLedger`, which masked a malformed
/// response and could misstate the window (audit F10). An RPC or
/// transport error, or a malformed response, is a `Fail` like the other
/// checks. Runs by default — it needs no new input, unlike
/// `contractTtl`. In a filtered run it makes two RPC calls
/// (`getLatestLedger` + `getLedgers`), all read-only; in a full run both
/// are shared with the other checks through the run context, so no
/// extra call is made. `duration_ms` is the sum of both calls, not just
/// the last one (audit F11).
#[derive(Debug, Clone, Copy)]
pub struct RetentionWindowCheck {
    /// Warn threshold in ledgers (inclusive).
    pub threshold: u64,
}

impl RpcCheck for RetentionWindowCheck {
    fn name(&self) -> &str {
        "retentionWindow"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "retentionWindow";

            // 1. Resolve the latest ledger sequence from the shared
            // resolution.
            let (latest_ms, sequence) = match ctx.latest_ledger(client).await {
                Ok(shared) => match parse_ledger_sequence(&shared.result) {
                    Some(seq) => (shared.duration_ms, seq),
                    None => {
                        return fail_result(
                            method,
                            &endpoint,
                            timestamp,
                            &MiyoError::MalformedStructure(
                                "getLatestLedger result has no usable 'sequence' field".to_string(),
                            ),
                            "Call getLatestLedger to resolve the latest ledger for retentionWindow."
                                .to_string(),
                        );
                    }
                },
                Err(e) => {
                    return fail_result(
                        method,
                        &endpoint,
                        timestamp,
                        &e,
                        "Call getLatestLedger to resolve the latest ledger for retentionWindow before calling getLedgers."
                            .to_string(),
                    );
                }
            };

            // 2. Fetch one page of ledgers starting at the latest ledger.
            // The page is shared with the `getLedgers` check, which
            // requests the same page (same start ledger, same limit).
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getLedgers' and params {{startLedger: {sequence}, pagination: {{limit: {GET_LEDGERS_PAGE_LIMIT}}}}} (startLedger resolved from getLatestLedger)."
            );
            let page = match ctx.ledgers_page(client).await {
                Ok(page) => page,
                Err(e) => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &e,
                        evidence,
                        Some(latest_ms),
                    );
                }
            };
            let result = &page.result;
            if result.get("ledgers").and_then(Value::as_array).is_none() {
                return fail_result_with_duration(
                    method,
                    &endpoint,
                    timestamp,
                    &MiyoError::MalformedStructure(
                        "getLedgers result has no 'ledgers' array".to_string(),
                    ),
                    evidence,
                    Some(latest_ms + page.duration_ms),
                );
            }
            // A missing `latestLedger` is a Skip, not a silent fallback
            // to the `getLatestLedger` sequence (audit F10): the
            // fallback substituted a different ledger for the page's
            // own latest ledger, masking a malformed response — and
            // the sibling `oldestLedger` field one branch below
            // already Skips when unusable.
            let latest = match parse_u64_field(result, "latestLedger") {
                Some(latest) => latest,
                None => {
                    return CheckResult {
                        name: method.to_string(),
                        status: CheckStatus::Skip,
                        timestamp,
                        duration_ms: None,
                        http_status: None,
                        endpoint: endpoint.clone(),
                        details: None,
                        error: None,
                        error_message: None,
                        evidence: Some(
                            "getLedgers result has no 'latestLedger' field: the retention window cannot be computed."
                                .to_string(),
                        ),
                    };
                }
            };
            let oldest = match parse_u64_field(result, "oldestLedger") {
                Some(oldest) => oldest,
                None => {
                    return CheckResult {
                        name: method.to_string(),
                        status: CheckStatus::Skip,
                        timestamp,
                        duration_ms: None,
                        http_status: None,
                        endpoint: endpoint.clone(),
                        details: None,
                        error: None,
                        error_message: None,
                        evidence: Some(
                            "getLedgers result has no 'oldestLedger' field: the retention window cannot be computed."
                                .to_string(),
                        ),
                    };
                }
            };

            // 3. Verdict: retained ledgers at or below the threshold warn;
            // the boundary is inclusive, consistent with the Warn tier.
            // Zero retained is a Fail, not a Warn: an endpoint keeping
            // no history at all is not merely short on history.
            let retained = latest.saturating_sub(oldest);
            let retained_days = (retained as f64 / LEDGERS_PER_DAY as f64 * 100.0).round() / 100.0;
            let status = if retained == 0 {
                CheckStatus::Fail
            } else if retained <= self.threshold {
                CheckStatus::Warn
            } else {
                CheckStatus::Pass
            };
            // A verdict Fail is a client-side judgement on data the
            // endpoint returned (like the --expected-network mismatch
            // downgrade), not a provider error shape: it carries no
            // `error_shape` in `details`, only an `error_message`.
            let (error, error_message) = if status == CheckStatus::Fail {
                (
                    Some(IssueCategory::Other),
                    Some(format!(
                        "endpoint retains no history: retained 0 ledgers (oldestLedger {oldest} == latestLedger {latest})"
                    )),
                )
            } else {
                (None, None)
            };

            // `duration_ms` sums both RPC calls in this check
            // (audit F11): the `getLatestLedger` resolution plus the
            // `getLedgers` page fetch.
            let duration_ms = latest_ms + page.duration_ms;
            let mut details = serde_json::Map::new();
            details.insert(
                "description".to_string(),
                Value::String(
                    "Ledger retention window (latest minus oldest retained ledger).".to_string(),
                ),
            );
            details.insert(
                "http_status".to_string(),
                Value::Number(serde_json::Number::from(page.http_status)),
            );
            details.insert(
                "latest_ledger".to_string(),
                Value::Number(serde_json::Number::from(latest)),
            );
            details.insert(
                "oldest_ledger".to_string(),
                Value::Number(serde_json::Number::from(oldest)),
            );
            details.insert(
                "retained_ledgers".to_string(),
                Value::Number(serde_json::Number::from(retained)),
            );
            details.insert(
                "retained_days_approx".to_string(),
                Value::Number(
                    serde_json::Number::from_f64(retained_days).expect("retained days is finite"),
                ),
            );
            details.insert(
                "min_retention".to_string(),
                Value::Number(serde_json::Number::from(self.threshold)),
            );

            CheckResult {
                name: method.to_string(),
                status,
                timestamp,
                duration_ms: Some(duration_ms),
                http_status: Some(page.http_status),
                endpoint: endpoint.clone(),
                details: Some(details),
                error,
                error_message,
                evidence: Some(format!(
                    "Checked retention window: getLatestLedger (latest {sequence}), getLedgers starting at {sequence} (oldestLedger {oldest}, latestLedger {latest}): {retained} ledgers retained (~{retained_days} days); threshold {} ledgers.",
                    self.threshold
                )),
            }
        })
    }
}
