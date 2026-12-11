//! [`GetTransactionsCheck`] and [`GetTransactionCheck`]: the built-in
//! `getTransactions` (plural) and `getTransaction` (singular) checks.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{
    fail_result, fail_result_with_duration, parse_ledger_sequence, parse_u64_field,
};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Maximum number of transactions fetched per page by the built-in
/// `getTransactions` check. The Stellar RPC limit is 1–200 (default 50);
/// 2 keeps the diagnostic response small — each transaction carries base64
/// XDR envelope + result + metadata, so a check proves the method works,
/// it does not stream history.
pub const GET_TRANSACTIONS_PAGE_LIMIT: u64 = 2;

/// A built-in check for the Stellar RPC `getTransactions` method.
///
/// Like `getEvents` and `getLedgers`, `getTransactions` requires a
/// `startLedger` inside the endpoint's retention window, so the check first
/// asks `getLatestLedger` for the latest sequence and then requests a single
/// page (`pagination.limit` = [`GET_TRANSACTIONS_PAGE_LIMIT`], starting at
/// that ledger — the latest ledger itself is always in range). No
/// `includeFailed` is sent, so the server default applies (failed
/// transactions included). The response `cursor` is reported as `has_cursor`
/// but is never followed: a diagnostics check fetches one page, it does not
/// stream history. Details carry `start_ledger`, `transactions_returned`,
/// `latest_ledger`, `oldest_ledger`, and `has_cursor`; an empty page is a
/// Pass. If `getLatestLedger` fails, `getTransactions` fails instead of
/// probing with a guessed ledger. No user-supplied params are involved —
/// `--params` is still ignored for built-in methods.
#[derive(Debug, Clone, Copy, Default)]
pub struct GetTransactionsCheck;

impl RpcCheck for GetTransactionsCheck {
    fn name(&self) -> &str {
        "getTransactions"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "getTransactions";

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
                            "Call getLatestLedger to resolve the startLedger for getTransactions."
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
                        "Call getLatestLedger to resolve the startLedger for getTransactions before calling getTransactions."
                            .to_string(),
                    );
                }
            };

            // 2. Fetch one page of transactions starting at the latest
            // ledger. The page is shared with the `getTransaction`
            // check, which reads the first hash out of the same page.
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getTransactions' and params {{startLedger: {sequence}, pagination: {{limit: {GET_TRANSACTIONS_PAGE_LIMIT}}}}} (startLedger resolved from getLatestLedger)."
            );
            match ctx.transactions_page(client).await {
                Ok(page) => {
                    let result = &page.result;
                    let transactions = match result.get("transactions").and_then(Value::as_array) {
                        Some(transactions) => transactions,
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "getTransactions result has no 'transactions' array"
                                        .to_string(),
                                ),
                                evidence,
                                Some(latest_ms + page.duration_ms),
                            );
                        }
                    };
                    // `duration_ms` sums both RPC calls in this check
                    // (audit F11): the `getLatestLedger` resolution
                    // plus the `getTransactions` page fetch.
                    let duration_ms = latest_ms + page.duration_ms;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String("Transactions in the latest ledger (one page).".to_string()),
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
                        "transactions_returned".to_string(),
                        Value::Number(serde_json::Number::from(transactions.len())),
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

/// Built-in check for `getTransaction` (singular).
///
/// Distinct from the `getTransactions` (plural) check: `getTransaction`
/// fetches one transaction by hash, so this check first resolves the
/// latest ledger, fetches one page of transactions from it
/// (`pagination.limit` = [`GET_TRANSACTIONS_PAGE_LIMIT`]), and calls
/// `getTransaction` with the first returned hash. Details carry
/// `tx_hash`, `status`, `ledger`, `fee_charged`, and XDR-presence flags
/// (`has_envelope_xdr`, `has_result_xdr`, `has_result_meta_xdr`).
///
/// An empty page is a Skip, not a Fail: there is no transaction to
/// fetch, so the method was never exercised. If `getLatestLedger` or
/// `getTransactions` fails, the check fails instead of probing with a
/// guessed ledger or hash. No user-supplied params are involved —
/// `--params` is still ignored for built-in methods.
#[derive(Debug, Clone, Copy, Default)]
pub struct GetTransactionCheck;

impl RpcCheck for GetTransactionCheck {
    fn name(&self) -> &str {
        "getTransaction"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "getTransaction";

            // 1. Resolve startLedger from the shared latest ledger (same
            // as the getTransactions check: a hardcoded ledger would
            // rot).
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
                            "Call getLatestLedger to resolve the startLedger for getTransaction."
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
                        "Call getLatestLedger to resolve the startLedger for getTransaction before calling getTransactions."
                            .to_string(),
                    );
                }
            };

            // 2. Fetch one page of transactions starting at the latest
            // ledger and take the first hash. The page is shared with
            // the `getTransactions` check, which requests the same page.
            let page_evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getTransactions' and params {{startLedger: {sequence}, pagination: {{limit: {GET_TRANSACTIONS_PAGE_LIMIT}}}}} (startLedger resolved from getLatestLedger)."
            );
            // Duration so far (audit F11/F8): the `getLatestLedger`
            // resolution, plus the `getTransactions` page fetch once it
            // completes.
            let mut page_ms = latest_ms;
            let tx_hash = match ctx.transactions_page(client).await {
                Ok(page) => {
                    page_ms += page.duration_ms;
                    let result = &page.result;
                    match result.get("transactions").and_then(Value::as_array) {
                        Some(transactions) => match transactions.first() {
                            // Live `getTransactions` pages carry the hash as
                            // `txHash`; older RPC versions returned `hash`.
                            // Accept both, preferring the live field.
                            Some(tx) => match tx
                                .get("txHash")
                                .or_else(|| tx.get("hash"))
                                .and_then(Value::as_str)
                            {
                                Some(hash) => hash.to_string(),
                                None => {
                                    return fail_result_with_duration(
                                    method,
                                    &endpoint,
                                    timestamp,
                                    &MiyoError::MalformedStructure(
                                        "getTransactions page has a transaction with no 'txHash' (or legacy 'hash') string"
                                            .to_string(),
                                    ),
                                    page_evidence,
                                    Some(page_ms),
                                );
                                }
                            },
                            None => {
                                // No transaction exists to fetch: the method
                                // was never exercised, so Skip, not Fail.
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
                                evidence: Some(format!(
                                    "{page_evidence} The latest ledger ({sequence}) holds no transactions, so there is no hash to call getTransaction with."
                                )),
                            };
                            }
                        },
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "getTransactions result has no 'transactions' array"
                                        .to_string(),
                                ),
                                page_evidence,
                                Some(page_ms),
                            );
                        }
                    }
                }
                Err(e) => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &e,
                        page_evidence,
                        Some(latest_ms),
                    );
                }
            };

            // 3. Fetch the single transaction by hash.
            let params = serde_json::json!({ "hash": tx_hash });
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getTransaction' and params {{hash: {tx_hash}}} (hash taken from the first transaction in the latest ledger, {sequence})."
            );
            match client.call::<Value>(method, Some(params)).await {
                Ok((info, result)) => {
                    let status = result.get("status").and_then(Value::as_str);
                    let fee_charged = match result.get("feeCharged") {
                        Some(Value::String(s)) => Some(s.clone()),
                        Some(Value::Number(n)) => Some(n.to_string()),
                        _ => None,
                    };
                    // The status is the substance of the response: a
                    // result without it is malformed, not a Pass.
                    let Some(status) = status else {
                        return fail_result_with_duration(
                            method,
                            &endpoint,
                            timestamp,
                            &MiyoError::MalformedStructure(
                                "getTransaction result has no 'status' string".to_string(),
                            ),
                            evidence,
                            Some(page_ms + info.duration.as_millis() as u64),
                        );
                    };

                    // `duration_ms` sums all three RPC calls in this
                    // check (audit F11): the `getLatestLedger`
                    // resolution, the `getTransactions` page fetch, and
                    // the `getTransaction` call itself.
                    let duration_ms = page_ms + info.duration.as_millis() as u64;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String(
                            "Single transaction by hash (first transaction in the latest ledger)."
                                .to_string(),
                        ),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(info.status)),
                    );
                    details.insert("tx_hash".to_string(), Value::String(tx_hash));
                    details.insert("status".to_string(), Value::String(status.to_string()));
                    if let Some(ledger) = parse_u64_field(&result, "ledger") {
                        details.insert(
                            "ledger".to_string(),
                            Value::Number(serde_json::Number::from(ledger)),
                        );
                    }
                    if let Some(fee) = fee_charged {
                        details.insert("fee_charged".to_string(), Value::String(fee));
                    }
                    details.insert(
                        "has_envelope_xdr".to_string(),
                        Value::Bool(
                            result
                                .get("envelopeXdr")
                                .and_then(Value::as_str)
                                .is_some_and(|x| !x.is_empty()),
                        ),
                    );
                    details.insert(
                        "has_result_xdr".to_string(),
                        Value::Bool(
                            result
                                .get("resultXdr")
                                .and_then(Value::as_str)
                                .is_some_and(|x| !x.is_empty()),
                        ),
                    );
                    details.insert(
                        "has_result_meta_xdr".to_string(),
                        Value::Bool(
                            result
                                .get("resultMetaXdr")
                                .and_then(Value::as_str)
                                .is_some_and(|x| !x.is_empty()),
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
                    Some(page_ms),
                ),
            }
        })
    }
}
