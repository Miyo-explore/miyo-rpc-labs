//! [`GetLedgerEntriesCheck`]: the built-in `getLedgerEntries` check.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{fail_result, parse_u64_field};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Base64-encoded XDR of the `LedgerKey` probed by the built-in
/// `getLedgerEntries` check: an Account key for the all-zero ed25519 key
/// (union discriminant 0 = ACCOUNT, key type 0 = ED25519, 32 zero bytes).
///
/// A fixed synthetic key keeps the check network-agnostic: it needs no
/// account that exists on every network and invents no wallet address.
/// Verified live 2026-11-21 against soroban-testnet.stellar.org: the RPC
/// accepts the key and returns the entry (`lastModifiedLedgerSeq`
/// 5629649); on a network where the account does not exist it returns an
/// empty `entries` array, which is also a Pass — the check proves the
/// method works, it does not assert that the account exists.
pub const GET_LEDGER_ENTRIES_PROBE_KEY: &str =
    "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA==";

/// A built-in check for the Stellar RPC `getLedgerEntries` method.
///
/// The method needs at least one ledger key, so the check sends the fixed
/// synthetic probe key [`GET_LEDGER_ENTRIES_PROBE_KEY`] — an Account key
/// for the all-zero ed25519 key, which no real wallet owns. No
/// `getLatestLedger` round-trip is needed: keys are absolute, not
/// ledger-relative. Details carry `entries_returned` and `latest_ledger`;
/// an empty `entries` array is a Pass (the account simply does not exist
/// on this network). No user-supplied params are involved — `--params` is
/// still ignored for built-in methods.
#[derive(Debug, Clone, Copy, Default)]
pub struct GetLedgerEntriesCheck;

impl RpcCheck for GetLedgerEntriesCheck {
    fn name(&self) -> &str {
        "getLedgerEntries"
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
            let method = "getLedgerEntries";

            let params = serde_json::json!({
                "keys": [GET_LEDGER_ENTRIES_PROBE_KEY],
            });
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getLedgerEntries' and params {{keys: [<probe LedgerKey>]}} (fixed synthetic all-zero Account key; no account is assumed to exist)."
            );
            match client.call::<Value>(method, Some(params)).await {
                Ok((info, result)) => {
                    let entries = match result.get("entries").and_then(Value::as_array) {
                        Some(entries) => entries,
                        None => {
                            return fail_result(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "getLedgerEntries result has no 'entries' array".to_string(),
                                ),
                                evidence,
                            );
                        }
                    };
                    let duration_ms = info.duration.as_millis() as u64;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String(
                            "Ledger entries for a fixed probe key (read-only).".to_string(),
                        ),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(info.status)),
                    );
                    details.insert(
                        "entries_returned".to_string(),
                        Value::Number(serde_json::Number::from(entries.len())),
                    );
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
