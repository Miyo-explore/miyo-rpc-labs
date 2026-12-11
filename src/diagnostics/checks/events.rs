//! [`GetEventsCheck`]: the built-in `getEvents` check.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{
    fail_result, fail_result_with_duration, parse_ledger_sequence, parse_u64_field,
};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Maximum number of events fetched per page by the built-in `getEvents`
/// check. The Stellar RPC limit is 1–10000 (default 100); 10 keeps the
/// diagnostic response small — a check proves the method works, it does not
/// stream history.
pub const GET_EVENTS_PAGE_LIMIT: u64 = 10;

/// A built-in check for the Stellar RPC `getEvents` method.
///
/// Unlike the no-parameter checks, `getEvents` requires a `startLedger`
/// inside the endpoint's retention window, so the check first asks
/// `getLatestLedger` for the latest sequence and then requests a single
/// page (`pagination.limit` = [`GET_EVENTS_PAGE_LIMIT`], no filters — all
/// event types, all contracts) starting at that ledger. The response
/// `cursor` is reported as `has_cursor` (a continuation page exists) but
/// is never followed: a diagnostics check fetches one page, it does not
/// stream events. No user-supplied params are involved — `--params` is
/// still ignored for built-in methods.
#[derive(Debug, Clone, Copy, Default)]
pub struct GetEventsCheck;

impl RpcCheck for GetEventsCheck {
    fn name(&self) -> &str {
        "getEvents"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "getEvents";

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
                            "Call getLatestLedger to resolve the startLedger for getEvents."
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
                        "Call getLatestLedger to resolve the startLedger for getEvents before calling getEvents."
                            .to_string(),
                    );
                }
            };

            // 2. Fetch one page of events starting at the latest ledger.
            let params = serde_json::json!({
                "startLedger": sequence,
                "pagination": { "limit": GET_EVENTS_PAGE_LIMIT },
            });
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getEvents' and params {{startLedger: {sequence}, pagination: {{limit: {GET_EVENTS_PAGE_LIMIT}}}}} (startLedger resolved from getLatestLedger; no filters)."
            );
            match client.call::<Value>(method, Some(params)).await {
                Ok((info, result)) => {
                    let events = match result.get("events").and_then(Value::as_array) {
                        Some(events) => events,
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "getEvents result has no 'events' array".to_string(),
                                ),
                                evidence,
                                Some(latest_ms + info.duration.as_millis() as u64),
                            );
                        }
                    };
                    // `duration_ms` sums both RPC calls in this check
                    // (audit F11): the `getLatestLedger` resolution
                    // plus the `getEvents` page fetch.
                    let duration_ms = latest_ms + info.duration.as_millis() as u64;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String(
                            "Contract events in the latest ledger (one page, no filters)."
                                .to_string(),
                        ),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(info.status)),
                    );
                    details.insert(
                        "start_ledger".to_string(),
                        Value::Number(serde_json::Number::from(sequence)),
                    );
                    details.insert(
                        "events_returned".to_string(),
                        Value::Number(serde_json::Number::from(events.len())),
                    );
                    // Normalize `latestLedger` / `oldestLedger` to
                    // numbers via `parse_u64_field` (audit F12): the
                    // RPC serializes them as a string in some
                    // responses and as a number in others, and cloning
                    // the raw value leaked the string form into this
                    // check's report while `getLedgers` already
                    // normalized the same fields. An unparseable value
                    // omits the field, as in `getLedgers`.
                    if let Some(latest) = parse_u64_field(&result, "latestLedger") {
                        details.insert(
                            "latest_ledger".to_string(),
                            Value::Number(serde_json::Number::from(latest)),
                        );
                    }
                    if let Some(oldest) = parse_u64_field(&result, "oldestLedger") {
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
                        http_status: Some(info.status),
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
