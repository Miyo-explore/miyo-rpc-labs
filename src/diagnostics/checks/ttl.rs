//! [`ContractTtlCheck`]: the built-in `contractTtl` check.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{
    fail_result, fail_result_with_duration, parse_ledger_sequence, parse_u64_field,
};
use crate::diagnostics::types::{CheckResult, CheckStatus, IssueCategory, RpcCheck};
use crate::diagnostics::xdr::{
    contract_code_ledger_key, contract_instance_ledger_key, parse_instance_executable,
    InstanceExecutable,
};
use crate::error::MiyoError;
use serde_json::Value;

/// Default TTL threshold in ledgers for the `contractTtl` check
/// (17280 ≈ 1 day at ~5 s per ledger), following the evergreen
/// convention. Remaining ledgers at or below this threshold report
/// `Warn`; the boundary is inclusive.
pub const DEFAULT_TTL_THRESHOLD: u64 = 17280;

/// Configuration for the `contractTtl` check: which contract to check
/// and the Warn threshold in ledgers.
#[derive(Debug, Clone, Copy)]
pub struct TtlCheckConfig {
    /// The contract to check, as 32 raw ID bytes.
    pub contract_id: [u8; 32],
    /// Warn threshold in ledgers (inclusive).
    pub threshold: u64,
}

/// A built-in check for a contract's TTL (time-to-live) on the ledger.
///
/// Reads the contract's instance entry and its Wasm code entry via
/// `getLedgerEntries` and reports how many ledgers remain until each
/// expires: `liveUntilLedgerSeq` minus the latest ledger sequence
/// (resolved via `getLatestLedger`, like the other derived checks).
///
/// Key construction (both keys are base64 XDR, see
/// [`contract_instance_ledger_key`] / [`contract_code_ledger_key`]):
/// the instance key is `ContractData` for the contract address with the
/// `LedgerKeyContractInstance` key and `PERSISTENT` durability; the code
/// key is `ContractCode` for the Wasm hash taken from the instance
/// entry's executable. The Wasm hash is parsed out of the instance
/// entry's `xdr` value (see [`parse_instance_executable`]).
///
/// Verdicts: a missing instance entry is a `Fail` (the contract is
/// archived, expired, or never deployed); a missing code entry is a
/// `Fail` as well. A Stellar Asset Contract (or an external reference)
/// has no Wasm and therefore no code entry by design: the check then
/// reports `code_remaining_ledgers` as `null` and judges by the instance
/// entry alone. Remaining ledgers at or below `--ttl-threshold`
/// (default [`DEFAULT_TTL_THRESHOLD`]) report `Warn` — the boundary is
/// inclusive, consistent with the Warn tier: counted in `ran`, not in
/// `passed`, exit code unchanged. **Exception: zero remaining ledgers
/// is a `Fail`, not a `Warn` — the entry is already expired
/// (`liveUntilLedgerSeq` is below the latest ledger), so the contract
/// is gone, not merely close to expiry.**
///
/// The check only runs when a contract was supplied (`--contract`): with
/// no contract it reports `Skip`. In a filtered run it makes three RPC
/// calls (`getLatestLedger` + two `getLedgerEntries`), all read-only;
/// in a full run the `getLatestLedger` resolution is shared with the
/// other checks through the run context, so no extra call is made.
/// `duration_ms` is the sum of the calls that ran, not just the last
/// one (audit F11).
#[derive(Debug, Clone, Copy)]
pub struct ContractTtlCheck {
    /// The contract to check. `None` means no `--contract` was given:
    /// the check reports `Skip`.
    pub contract_id: Option<[u8; 32]>,
    /// Warn threshold in ledgers (inclusive).
    pub threshold: u64,
}

impl RpcCheck for ContractTtlCheck {
    fn name(&self) -> &str {
        "contractTtl"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "contractTtl";

            let contract_id = match self.contract_id {
                Some(id) => id,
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
                            "No --contract given: pass --contract <C...> to check a contract's instance and code TTL."
                                .to_string(),
                        ),
                    };
                }
            };
            let contract_strkey = crate::network::encode_contract_id(&contract_id);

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
                            "Call getLatestLedger to resolve the latest ledger for contractTtl."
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
                        "Call getLatestLedger to resolve the latest ledger for contractTtl before calling getLedgerEntries."
                            .to_string(),
                    );
                }
            };

            // 2. Fetch the instance entry.
            let instance_key = contract_instance_ledger_key(&contract_id);
            let instance_params = serde_json::json!({
                "keys": [instance_key],
            });
            let instance_evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getLedgerEntries' and params {{keys: [<LedgerKey ContractData for contract {contract_strkey}, instance, persistent>]}}."
            );
            let (info, result) = match client
                .call::<Value>("getLedgerEntries", Some(instance_params))
                .await
            {
                Ok(v) => v,
                Err(e) => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &e,
                        instance_evidence,
                        Some(latest_ms),
                    );
                }
            };
            // Duration so far: the `getLatestLedger` resolution plus
            // this `getLedgerEntries` call (audit F11/F8).
            let instance_ms = latest_ms + info.duration.as_millis() as u64;
            let entries = match result.get("entries").and_then(Value::as_array) {
                Some(entries) => entries,
                None => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &MiyoError::MalformedStructure(
                            "getLedgerEntries result has no 'entries' array".to_string(),
                        ),
                        instance_evidence,
                        Some(instance_ms),
                    );
                }
            };
            let instance = entries
                .iter()
                .find(|e| e.get("key").and_then(Value::as_str) == Some(instance_key.as_str()));
            let instance = match instance {
                Some(entry) => entry,
                None => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &MiyoError::MissingField(format!(
                            "contract instance entry not found for {contract_strkey} (contract may be archived, expired, or never deployed)"
                        )),
                        instance_evidence,
                        Some(instance_ms),
                    );
                }
            };
            let instance_live = match parse_u64_field(instance, "liveUntilLedgerSeq") {
                Some(live) => live,
                None => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &MiyoError::MalformedStructure(
                            "contract instance entry has no usable 'liveUntilLedgerSeq' field"
                                .to_string(),
                        ),
                        instance_evidence,
                        Some(instance_ms),
                    );
                }
            };
            let instance_remaining = instance_live.saturating_sub(sequence);
            let instance_xdr = instance.get("xdr").and_then(Value::as_str).unwrap_or("");
            let executable = match parse_instance_executable(instance_xdr) {
                Some(executable) => executable,
                None => {
                    return fail_result_with_duration(
                        method,
                        &endpoint,
                        timestamp,
                        &MiyoError::MalformedStructure(
                            "contract instance entry 'xdr' does not parse as a contract instance entry"
                                .to_string(),
                        ),
                        instance_evidence,
                        Some(instance_ms),
                    );
                }
            };

            // 3. Fetch the code entry — only Wasm executables have one.
            // `duration_ms` accumulates all calls so far (audit F11):
            // the `getLatestLedger` resolution plus the instance fetch;
            // the code fetch below adds to it instead of replacing it.
            let mut duration_ms = instance_ms;
            let mut http_status = info.status;
            let (code_remaining, code_live, code_wasm_hash, code_executable) = match executable {
                InstanceExecutable::Wasm(wasm_hash) => {
                    let code_key = contract_code_ledger_key(&wasm_hash);
                    let code_params = serde_json::json!({
                        "keys": [code_key],
                    });
                    let code_evidence = format!(
                            "Sent JSON-RPC 2.0 POST to {endpoint} with method 'getLedgerEntries' and params {{keys: [<LedgerKey ContractCode for wasm hash {}>]}}.",
                            wasm_hash.iter().map(|b| format!("{b:02x}")).collect::<String>()
                        );
                    let (code_info, code_result) = match client
                        .call::<Value>("getLedgerEntries", Some(code_params))
                        .await
                    {
                        Ok(v) => v,
                        Err(e) => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &e,
                                code_evidence,
                                Some(duration_ms),
                            );
                        }
                    };
                    // Add, don't replace: the code fetch is the third
                    // call of this check (audit F11).
                    duration_ms += code_info.duration.as_millis() as u64;
                    http_status = code_info.status;
                    let code_ms = duration_ms;
                    let code_entries = match code_result.get("entries").and_then(Value::as_array) {
                        Some(entries) => entries,
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "getLedgerEntries result has no 'entries' array".to_string(),
                                ),
                                code_evidence,
                                Some(code_ms),
                            );
                        }
                    };
                    let code = code_entries
                        .iter()
                        .find(|e| e.get("key").and_then(Value::as_str) == Some(code_key.as_str()));
                    let code = match code {
                        Some(entry) => entry,
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MissingField(format!(
                                    "contract code entry not found for wasm hash {}",
                                    wasm_hash
                                        .iter()
                                        .map(|b| format!("{b:02x}"))
                                        .collect::<String>()
                                )),
                                code_evidence,
                                Some(code_ms),
                            );
                        }
                    };
                    let code_live = match parse_u64_field(code, "liveUntilLedgerSeq") {
                        Some(live) => live,
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "contract code entry has no usable 'liveUntilLedgerSeq' field"
                                        .to_string(),
                                ),
                                code_evidence,
                                Some(code_ms),
                            );
                        }
                    };
                    (
                        Some(code_live.saturating_sub(sequence)),
                        Some(code_live),
                        Some(
                            wasm_hash
                                .iter()
                                .map(|b| format!("{b:02x}"))
                                .collect::<String>(),
                        ),
                        "wasm",
                    )
                }
                InstanceExecutable::StellarAsset => (None, None, None, "stellar_asset"),
                InstanceExecutable::ExternalRef => (None, None, None, "external_ref"),
            };

            // 4. Verdict: the smallest remaining value decides; the
            // threshold boundary is inclusive (remaining <= threshold
            // warns), consistent with the Warn tier. Zero remaining is
            // a Fail, not a Warn: the entry is already expired
            // (liveUntilLedgerSeq below the latest ledger).
            let min_remaining = [Some(instance_remaining), code_remaining]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(u64::MAX);
            let status = if min_remaining == 0 {
                CheckStatus::Fail
            } else if min_remaining <= self.threshold {
                CheckStatus::Warn
            } else {
                CheckStatus::Pass
            };
            // A verdict Fail is a client-side judgement on data the
            // endpoint returned (like the --expected-network mismatch
            // downgrade), not a provider error shape: it carries no
            // `error_shape` in `details`, only an `error_message`
            // naming the expired entry.
            let (error, error_message) = if status == CheckStatus::Fail {
                let expired = [
                    ("instance", instance_remaining),
                    ("code", code_remaining.unwrap_or(u64::MAX)),
                ]
                .iter()
                .filter(|(_, remaining)| *remaining == 0)
                .map(|(which, _)| *which)
                .collect::<Vec<_>>()
                .join(" and ");
                (
                    Some(IssueCategory::Other),
                    Some(format!(
                        "contract {contract_strkey} already expired: {expired} entry liveUntilLedgerSeq is below the latest ledger {sequence} (0 ledgers remaining)"
                    )),
                )
            } else {
                (None, None)
            };

            let mut details = serde_json::Map::new();
            details.insert(
                "description".to_string(),
                Value::String(
                    "Contract instance and code TTL (remaining ledgers until expiry).".to_string(),
                ),
            );
            details.insert(
                "http_status".to_string(),
                Value::Number(serde_json::Number::from(http_status)),
            );
            details.insert(
                "contract".to_string(),
                Value::String(contract_strkey.clone()),
            );
            details.insert(
                "latest_ledger".to_string(),
                Value::Number(serde_json::Number::from(sequence)),
            );
            details.insert(
                "ttl_threshold".to_string(),
                Value::Number(serde_json::Number::from(self.threshold)),
            );
            details.insert(
                "instance_live_ledger".to_string(),
                Value::Number(serde_json::Number::from(instance_live)),
            );
            details.insert(
                "instance_remaining_ledgers".to_string(),
                Value::Number(serde_json::Number::from(instance_remaining)),
            );
            details.insert(
                "code_executable".to_string(),
                Value::String(code_executable.to_string()),
            );
            match (code_live, code_remaining) {
                (Some(live), Some(remaining)) => {
                    details.insert(
                        "code_live_ledger".to_string(),
                        Value::Number(serde_json::Number::from(live)),
                    );
                    details.insert(
                        "code_remaining_ledgers".to_string(),
                        Value::Number(serde_json::Number::from(remaining)),
                    );
                }
                _ => {
                    details.insert("code_remaining_ledgers".to_string(), Value::Null);
                }
            }
            if let Some(hash) = &code_wasm_hash {
                details.insert("code_wasm_hash".to_string(), Value::String(hash.clone()));
            }

            let evidence = match (code_live, code_remaining) {
                (Some(live), Some(remaining)) => format!(
                    "Checked contract {contract_strkey} TTL: getLatestLedger (latest {sequence}), getLedgerEntries with LedgerKey ContractData (instance, persistent; liveUntilLedgerSeq {instance_live}, {instance_remaining} ledgers remaining) and LedgerKey ContractCode (liveUntilLedgerSeq {live}, {remaining} ledgers remaining)."
                ),
                _ => format!(
                    "Checked contract {contract_strkey} TTL: getLatestLedger (latest {sequence}), getLedgerEntries with LedgerKey ContractData (instance, persistent; liveUntilLedgerSeq {instance_live}, {instance_remaining} ledgers remaining); no ContractCode entry exists for a {code_executable} executable, judged by the instance entry alone."
                ),
            };
            let evidence = if status == CheckStatus::Fail {
                format!("{evidence} The contract is already expired (0 ledgers remaining).")
            } else {
                evidence
            };

            CheckResult {
                name: method.to_string(),
                status,
                timestamp,
                duration_ms: Some(duration_ms),
                http_status: Some(http_status),
                endpoint: endpoint.clone(),
                details: Some(details),
                error,
                error_message,
                evidence: Some(evidence),
            }
        })
    }
}
