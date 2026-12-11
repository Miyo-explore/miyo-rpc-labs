//! [`GetLedgersCheck`]: the built-in `getLedgers` check.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{
    fail_result, fail_result_with_duration, parse_ledger_sequence, parse_u64_field,
};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Maximum number of ledgers fetched per page by the built-in `getLedgers`
/// check. The Stellar RPC limit is 1–200 (default 50); 2 keeps the
/// diagnostic response small — each ledger carries base64 XDR header +
/// metadata, so a check proves the method works, it does not stream history.
pub const GET_LEDGERS_PAGE_LIMIT: u64 = 2;

/// A built-in check for the Stellar RPC `getLedgers` method.
///
/// Like `getEvents`, `getLedgers` requires a `startLedger` inside the
/// endpoint's retention window, so the check first asks `getLatestLedger`
/// for the latest sequence and then requests a single page
/// (`pagination.limit` = [`GET_LEDGERS_PAGE_LIMIT`], starting at that
/// ledger — the latest ledger itself is always in range). The response
/// `cursor` is reported as `has_cursor` but is never followed: a
/// diagnostics check fetches one page, it does not stream history.
/// Details carry `start_ledger`, `ledgers_returned`, `latest_ledger`,
/// `oldest_ledger`, and `has_cursor`; an empty page is a Pass. If
/// `getLatestLedger` fails, `getLedgers` fails instead of probing with a
/// guessed ledger. No user-supplied params are involved — `--params` is
/// still ignored for built-in methods.
#[derive(Debug, Clone, Copy, Default)]
pub struct GetLedgersCheck;

impl RpcCheck for GetLedgersCheck {
    fn name(&self) -> &str {
        "getLedgers"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "getLedgers";

            // 1. Resolve startLedger from the shared latest ledger: the
            // request is rejected when startLedger is outside the
            // retained window, so a hardcoded ledger would rot. The
            // latest ledger is always in range (startLedger is
            // inclusive). The resolution is shared with every other
            // check in the run, so all of them observe the same ledger.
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
                            "Call getLatestLedger to resolve the startLedger for getLedgers."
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
                        "Call getLatestLedger to resolve the startLedger for getLedgers before calling getLedgers."
                            .to_string(),
                    );
                }
            };

            // 2. Fetch one page of ledgers starting at the latest ledger.
            // The page is shared with the retention window check, which
            // requests the same page (same start ledger, same limit).
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getLedgers' and params {{startLedger: {sequence}, pagination: {{limit: {GET_LEDGERS_PAGE_LIMIT}}}}} (startLedger resolved from getLatestLedger)."
            );
            match ctx.ledgers_page(client).await {
                Ok(page) => {
                    let result = &page.result;
                    let ledgers = match result.get("ledgers").and_then(Value::as_array) {
                        Some(ledgers) => ledgers,
                        None => {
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
                    };
                    // `duration_ms` sums both RPC calls in this check
                    // (audit F11): the `getLatestLedger` resolution
                    // plus the `getLedgers` page fetch.
                    let duration_ms = latest_ms + page.duration_ms;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String(
                            "Ledger headers starting at the latest ledger (one page).".to_string(),
                        ),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(page.http_status)),
                    );
                    details.insert(
                        "start_ledger".to_string(),
                        Value::Number(serde_json::Number::from(sequence)),
                    );
                    details.insert(
                        "ledgers_returned".to_string(),
                        Value::Number(serde_json::Number::from(ledgers.len())),
                    );
                    if let Some(latest) = parse_u64_field(result, "latestLedger") {
                        details.insert(
                            "latest_ledger".to_string(),
                            Value::Number(serde_json::Number::from(latest)),
                        );
                    }
                    if let Some(oldest) = parse_u64_field(result, "oldestLedger") {
                        details.insert(
                            "oldest_ledger".to_string(),
                            Value::Number(serde_json::Number::from(oldest)),
                        );
                    }
                    details.insert(
                        "has_cursor".to_string(),
                        Value::Bool(
                            result
                                .get("cursor")
                                .and_then(Value::as_str)
                                .is_some_and(|c| !c.is_empty()),
                        ),
                    );

                    CheckResult {
                        name: method.to_string(),
                        status: CheckStatus::Pass,
                        timestamp,
                        duration_ms: Some(duration_ms),
                        http_status: Some(page.http_status),
                        endpoint: endpoint.clone(),
                        details: Some(details),
                        error: None,
                        error_message: None,
                        evidence: Some(evidence),
                    }
                }
                Err(e) => fail_result_with_duration(
                    method,
                    &endpoint,
                    timestamp,
                    &e,
                    evidence,
                    Some(latest_ms),
                ),
            }
        })
    }
}
