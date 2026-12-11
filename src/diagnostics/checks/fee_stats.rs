//! [`GetFeeStatsCheck`]: the built-in `getFeeStats` check.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{fail_result, parse_u64_field};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Built-in check for `getFeeStats`.
///
/// Sends a `getFeeStats` JSON-RPC request with no params and surfaces the
/// fee statistics in `details`: the Soroban inclusion-fee mode / p95 /
/// transaction count, the classic inclusion-fee mode / p95, and the
/// `latestLedger` the statistics were computed over.
///
/// Response shape (verified live against soroban-testnet.stellar.org):
/// `result` carries `sorobanInclusionFee`, `inclusionFee`, and
/// `latestLedger`; each fee object holds percentiles (`max`, `min`,
/// `mode`, `p10` … `p99`) plus `transactionCount` and `ledgerCount`.
/// There is no `feeCharged` percentile and no `ledgerCapacityUsage` field
/// in the current response — older descriptions of this method mention
/// them, but the live wire format does not return them.
///
/// A JSON-RPC error (including `-32601` on an endpoint that does not
/// implement the method) is a Fail with
/// [`IssueCategory::UnsupportedMethod`], like the other built-in method
/// checks — no built-in check Skips on `-32601` today.
#[derive(Debug, Clone, Copy, Default)]
pub struct GetFeeStatsCheck;

impl RpcCheck for GetFeeStatsCheck {
    fn name(&self) -> &str {
        "getFeeStats"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        // This check makes a single self-contained call and needs no
        // shared resolution; the context is accepted for the trait
        // contract and ignored.
        _ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "getFeeStats";
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getFeeStats' and no params."
            );

            match client.call::<Value>(method, None).await {
                Ok((info, result)) => {
                    // Read one percentile out of a nested fee object, e.g.
                    // result["sorobanInclusionFee"]["mode"]. Both number
                    // and numeric-string forms are accepted.
                    let fee_stat = |fee_key: &str, stat_key: &str| -> Option<u64> {
                        result
                            .get(fee_key)
                            .and_then(|fee| parse_u64_field(fee, stat_key))
                    };
                    let soroban_mode = fee_stat("sorobanInclusionFee", "mode");
                    let soroban_p95 = fee_stat("sorobanInclusionFee", "p95");
                    let soroban_tx_count = fee_stat("sorobanInclusionFee", "transactionCount");
                    let inclusion_mode = fee_stat("inclusionFee", "mode");
                    let inclusion_p95 = fee_stat("inclusionFee", "p95");

                    // The fee objects are the substance of the response:
                    // a result without either of them is malformed, not a
                    // Pass. `latestLedger` is optional context, not proof.
                    if soroban_mode.is_none() && inclusion_mode.is_none() {
                        return fail_result(
                            method,
                            &endpoint,
                            timestamp,
                            &MiyoError::MalformedStructure(
                                "getFeeStats result has neither 'sorobanInclusionFee' nor 'inclusionFee' fee object"
                                    .to_string(),
                            ),
                            evidence,
                        );
                    }

                    let duration_ms = info.duration.as_millis() as u64;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String(
                            "Fee statistics for recent ledgers (inclusion fee percentiles)."
                                .to_string(),
                        ),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(info.status)),
                    );
                    if let Some(mode) = soroban_mode {
                        details.insert(
                            "soroban_inclusion_fee_mode".to_string(),
                            Value::Number(serde_json::Number::from(mode)),
                        );
                    }
                    if let Some(p95) = soroban_p95 {
                        details.insert(
                            "soroban_inclusion_fee_p95".to_string(),
                            Value::Number(serde_json::Number::from(p95)),
                        );
                    }
                    if let Some(count) = soroban_tx_count {
                        details.insert(
                            "soroban_inclusion_fee_transaction_count".to_string(),
                            Value::Number(serde_json::Number::from(count)),
                        );
                    }
                    if let Some(mode) = inclusion_mode {
                        details.insert(
                            "inclusion_fee_mode".to_string(),
                            Value::Number(serde_json::Number::from(mode)),
                        );
                    }
                    if let Some(p95) = inclusion_p95 {
                        details.insert(
                            "inclusion_fee_p95".to_string(),
                            Value::Number(serde_json::Number::from(p95)),
                        );
                    }
                    if let Some(latest) = parse_u64_field(&result, "latestLedger") {
                        details.insert(
                            "latest_ledger".to_string(),
                            Value::Number(serde_json::Number::from(latest)),
                        );
                    }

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
                Err(e) => fail_result(method, &endpoint, timestamp, &e, evidence),
            }
        })
    }
}
