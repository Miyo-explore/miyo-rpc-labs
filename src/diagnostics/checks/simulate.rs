//! [`SimulateTransactionCheck`]: the built-in `simulateTransaction`
//! check, replaying the embedded Testnet probe transaction.

use crate::client::RpcClient;
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{fail_result, fail_result_with_duration, parse_u64_field};
use crate::diagnostics::types::{CheckResult, CheckStatus, RpcCheck};
use crate::error::MiyoError;
use serde_json::Value;

/// Base64 transaction envelope of a real `InvokeHostFunction`
/// transaction observed on Testnet (hash
/// `305ac69b7e3dfd6cbdfc1545ae65482b2a9ea89270ca27c9bcf508a93c4ac16e`,
/// ledger 5980821, 2026-11-29), used as the probe for the
/// `simulateTransaction` built-in check.
///
/// The transaction invokes the no-op `ping` function of contract
/// `CB6IEH5JLANS2BYMOCHGZXJJ5YNI4TINI2MJUPZURM4GNA2F533U2C4U`.
/// A no-op was chosen deliberately: unlike the 26 Nov 2026 probe
/// (`withdraw_collateral_and_redeem`, tx `bbcc753b...`), which read
/// obligation state that was later consumed on-chain and started failing
/// ~1 in 9 runs with `HostError: Error(Contract, #37)`, `ping` does not
/// depend on mutable contract state, so replaying it stays deterministic.
/// Verified live 5/5 consecutive simulations on 2026-11-29
/// (`minResourceFee` 8724, 1 result, no error).
///
/// Simulation ignores signatures and sequence numbers, so replaying an
/// already-applied transaction is valid: the RPC re-executes the
/// invocation against current ledger state.
///
/// The probe is Testnet-specific: the invoked contract only exists on
/// Testnet. If the invocation ever stops simulating, the check Fails with
/// the simulation error — replace this envelope with a fresh
/// single-`InvokeHostFunction` transaction from Testnet. Prefer a
/// state-independent call (a no-op like `ping`, or a view call if one is
/// ever submitted on-chain); avoid calls that consume on-chain state
/// (withdraw/redeem/repay), which go stale as that state is consumed.
/// Find candidates by scanning recent `invoke_host_function` operations
/// (e.g. Horizon, newest first) and replaying them through
/// `simulateTransaction` until one succeeds repeatedly.
pub const SIMULATE_TRANSACTION_TESTNET_PROBE_ENVELOPE: &str = "AAAAAgAAAADIlDNPAAs4QSVeI5HuE2iZnF5jNGh03Oi0UnEobx+KOAABqLMAW0BTAAAAEAAAAAEAAAAAAAAAAAAAAABrC679AAAAAAAAAAEAAAAAAAAAGAAAAAAAAAABfIIfqVgbLQcMcI5s3SnuGo5NDUaYmj80izhmg0Xu900AAAAEcGluZwAAAAIAAAASAAAAAAAAAADIlDNPAAs4QSVeI5HuE2iZnF5jNGh03Oi0UnEobx+KOAAAAA8AAAAHRVVSX1VTRAAAAAABAAAAAAAAAAAAAAABfIIfqVgbLQcMcI5s3SnuGo5NDUaYmj80izhmg0Xu900AAAAEcGluZwAAAAIAAAASAAAAAAAAAADIlDNPAAs4QSVeI5HuE2iZnF5jNGh03Oi0UnEobx+KOAAAAA8AAAAHRVVSX1VTRAAAAAAAAAAAAQAAAAAAAAABAAAABxnWdgl/2wcG6j/DiyS8NZLR7khu/XE75Lh33h27oMrGAAAAAQAAAAYAAAABfIIfqVgbLQcMcI5s3SnuGo5NDUaYmj80izhmg0Xu900AAAAUAAAAAQAITSAAAAAAAAABWAAAAAAAACITAAAAAW8fijgAAABAr+GlDSa+OsXTlc+w2zfw9ry+ag8q1YHA7w9WLiEsBYAJeVnOuoC0xeCjI32OEoNLigvFfA+r9uQ30RINWrGsBQ==";

/// Hash of the transaction whose envelope
/// [`SIMULATE_TRANSACTION_TESTNET_PROBE_ENVELOPE`] replays, for evidence.
pub const SIMULATE_TRANSACTION_TESTNET_PROBE_TX_HASH: &str =
    "305ac69b7e3dfd6cbdfc1545ae65482b2a9ea89270ca27c9bcf508a93c4ac16e";

/// Built-in check for `simulateTransaction`.
///
/// `simulateTransaction` needs a transaction envelope, and a diagnostics
/// check cannot invent a valid Soroban invocation: the envelope must
/// reference a real contract on the endpoint's network. This check
/// therefore resolves the network via `getNetwork` and replays the
/// embedded Testnet probe envelope
/// ([`SIMULATE_TRANSACTION_TESTNET_PROBE_ENVELOPE`]) — but only on
/// Testnet. On any other network it Skips with evidence explaining that
/// the probe is Testnet-specific (no invoke activity was found on
/// Futurenet in a 5000-ledger scan on 2026-11-26, and no single-invoke
/// transaction was found on Mainnet in a 250-transaction scan the same
/// day, so no probe envelope exists for those networks). To simulate on
/// another network, probe with your own transaction via the arbitrary
/// method path (`--method simulateTransaction --params`).
///
/// A successful simulation (a `results` array, no `error`) is a Pass;
/// details carry `min_resource_fee`, `results_count`, `latest_ledger`,
/// and the probe `tx_hash`. A result-level `error` means the probe
/// invocation no longer simulates — a Fail, since the check cannot prove
/// the method works. If `getNetwork` fails, the check fails instead of
/// guessing the network. No user-supplied params are involved —
/// `--params` is still ignored for built-in methods. Read-only by
/// design: simulation never submits a transaction (`sendTransaction`
/// stays out of scope, see `ROADMAP.md`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SimulateTransactionCheck;

impl RpcCheck for SimulateTransactionCheck {
    fn name(&self) -> &str {
        "simulateTransaction"
    }

    fn run<'a>(
        &'a self,
        client: &'a RpcClient,
        ctx: &'a RunContext,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = CheckResult> + Send + 'a>> {
        Box::pin(async move {
            let endpoint = client.sanitized_url();
            let timestamp = chrono::Utc::now().to_rfc3339();
            let method = "simulateTransaction";

            // 1. Resolve the network from the shared resolution: the
            // probe envelope is only valid on Testnet.
            let (net_ms, passphrase) = match ctx.network(client).await {
                Ok(shared) => match shared.result.get("passphrase").and_then(Value::as_str) {
                    Some(passphrase) => (shared.duration_ms, passphrase.to_string()),
                    None => {
                        return fail_result(
                            method,
                            &endpoint,
                            timestamp,
                            &MiyoError::MalformedStructure(
                                "getNetwork result has no 'passphrase' string".to_string(),
                            ),
                            "Call getNetwork to determine the endpoint's network before simulating the Testnet probe transaction."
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
                        "Call getNetwork to determine the endpoint's network before simulating the Testnet probe transaction."
                            .to_string(),
                    );
                }
            };
            let testnet_passphrase =
                crate::network::network_passphrase("testnet").expect("testnet is a known network");
            if passphrase != testnet_passphrase {
                let network_name = crate::network::NETWORK_PASSPHRASES
                    .iter()
                    .find(|(_, p)| *p == passphrase)
                    .map(|(n, _)| *n)
                    .unwrap_or("unrecognized");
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
                        "Endpoint is on network '{network_name}', not Testnet: the simulateTransaction probe replays a real InvokeHostFunction transaction observed on Testnet (hash {SIMULATE_TRANSACTION_TESTNET_PROBE_TX_HASH}), which references a contract that only exists there. To simulate on this network, probe with your own transaction via --method simulateTransaction --params."
                    )),
                };
            }

            // 2. Replay the embedded Testnet probe envelope.
            let params = serde_json::json!({
                "transaction": SIMULATE_TRANSACTION_TESTNET_PROBE_ENVELOPE,
            });
            let evidence = format!(
                "Sent JSON-RPC 2.0 POST to {endpoint} with method 'simulateTransaction' and the embedded Testnet probe transaction (hash {SIMULATE_TRANSACTION_TESTNET_PROBE_TX_HASH}, replayed — simulation ignores signatures and sequence numbers)."
            );
            match client.call::<Value>(method, Some(params)).await {
                Ok((info, result)) => {
                    // `duration_ms` sums both RPC calls in this check
                    // (audit F11): the `getNetwork` resolution plus the
                    // `simulateTransaction` call.
                    let call_ms = net_ms + info.duration.as_millis() as u64;
                    // A result-level `error` means the invocation itself
                    // failed (e.g. the probe's on-chain state moved on):
                    // the method answered, but the check cannot prove it
                    // simulates a real invocation. This is a dedicated
                    // failure, not an unsupported method — the endpoint
                    // supports `simulateTransaction`; the probe
                    // invocation is what no longer simulates.
                    if let Some(error) = result.get("error").and_then(Value::as_str) {
                        return fail_result_with_duration(
                            method,
                            &endpoint,
                            timestamp,
                            &MiyoError::SimulationFailed(format!(
                                "simulation of the Testnet probe transaction failed: {error}"
                            )),
                            evidence,
                            Some(call_ms),
                        );
                    }
                    let results = match result.get("results").and_then(Value::as_array) {
                        Some(results) => results,
                        None => {
                            return fail_result_with_duration(
                                method,
                                &endpoint,
                                timestamp,
                                &MiyoError::MalformedStructure(
                                    "simulateTransaction result has neither 'results' nor 'error'"
                                        .to_string(),
                                ),
                                evidence,
                                Some(call_ms),
                            );
                        }
                    };

                    let duration_ms = call_ms;
                    let mut details = serde_json::Map::new();
                    details.insert(
                        "description".to_string(),
                        Value::String(
                            "Simulated a real InvokeHostFunction transaction (Testnet probe, replayed)."
                                .to_string(),
                        ),
                    );
                    details.insert(
                        "http_status".to_string(),
                        Value::Number(serde_json::Number::from(info.status)),
                    );
                    details.insert(
                        "tx_hash".to_string(),
                        Value::String(SIMULATE_TRANSACTION_TESTNET_PROBE_TX_HASH.to_string()),
                    );
                    if let Some(fee) = parse_u64_field(&result, "minResourceFee") {
                        details.insert(
                            "min_resource_fee".to_string(),
                            Value::Number(serde_json::Number::from(fee)),
                        );
                    }
                    details.insert(
                        "results_count".to_string(),
                        Value::Number(serde_json::Number::from(results.len())),
                    );
                    if let Some(latest) = parse_u64_field(&result, "latestLedger") {
                        details.insert(
                            "latest_ledger".to_string(),
                            Value::Number(serde_json::Number::from(latest)),
                        );
                    }
                    if let Some(cost) = result.get("cost") {
                        if let Some(cpu) = parse_u64_field(cost, "cpuInsns") {
                            details.insert(
                                "cost_cpu_insns".to_string(),
                                Value::Number(serde_json::Number::from(cpu)),
                            );
                        }
                        if let Some(mem) = parse_u64_field(cost, "memBytes") {
                            details.insert(
                                "cost_mem_bytes".to_string(),
                                Value::Number(serde_json::Number::from(mem)),
                            );
                        }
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
                Err(e) => fail_result_with_duration(
                    method,
                    &endpoint,
                    timestamp,
                    &e,
                    evidence,
                    Some(net_ms),
                ),
            }
        })
    }
}
