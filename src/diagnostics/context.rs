//! Per-run shared resolution cache for diagnostic checks.
//!
//! Several built-in checks need the same upstream answers: the latest
//! ledger sequence (for `startLedger`), the network passphrase (for the
//! Testnet-only simulate probe), and the single page of `getLedgers` /
//! `getTransactions` that two checks each read with identical params.
//! Asking the endpoint again for each check wasted calls and let derived
//! checks observe different ledgers inside one run.
//!
//! A [`RunContext`] is created fresh for every run by the report
//! orchestration and handed to each check through
//! [`RpcCheck::run`](crate::diagnostics::RpcCheck::run). Each
//! shared value resolves at most once per run, lazily, on first use:
//! a check that a `--method` filter excluded never triggers its
//! resolution, so filtered runs make exactly the calls they made before.
//! A fresh context per run means the ledger is always re-resolved for
//! the next run — there is no cache across runs, and a context is never
//! shared across endpoints (batch builds one per endpoint report).
//!
//! A failed resolution is cached like a successful one: every dependent
//! check fails with the same error instead of re-asking the endpoint.
//! That matches the checks' existing contract — a failed resolution
//! fails the dependent checks, never silently Skips them or guesses a
//! ledger.

use crate::client::RpcClient;
use crate::diagnostics::checks::{GET_LEDGERS_PAGE_LIMIT, GET_TRANSACTIONS_PAGE_LIMIT};
use crate::diagnostics::helpers::parse_ledger_sequence;
use crate::error::MiyoError;
use serde_json::{json, Value};
use tokio::sync::OnceCell;

/// The outcome of one shared RPC call, kept so every check that depends
/// on the call reads the same answer: how long it took, the HTTP status,
/// and the parsed JSON-RPC `result`.
#[derive(Debug, Clone)]
pub struct SharedCall {
    /// Duration of the underlying request, in milliseconds.
    pub duration_ms: u64,
    /// HTTP status code of the response.
    pub http_status: u16,
    /// The parsed JSON-RPC `result` value.
    pub result: Value,
}

/// Shared resolutions for one diagnostic run.
///
/// Each slot resolves lazily on first use and is then reused by every
/// check in the same run. Slots are independent: resolving the ledgers
/// page also resolves the latest ledger (the page needs its sequence),
/// but a check that only needs the latest ledger never triggers a page
/// fetch.
pub struct RunContext {
    latest_ledger: OnceCell<Result<SharedCall, MiyoError>>,
    network: OnceCell<Result<SharedCall, MiyoError>>,
    ledgers_page: OnceCell<Result<SharedCall, MiyoError>>,
    transactions_page: OnceCell<Result<SharedCall, MiyoError>>,
}

impl RunContext {
    /// An empty context: nothing resolved yet.
    pub fn new() -> Self {
        Self {
            latest_ledger: OnceCell::new(),
            network: OnceCell::new(),
            ledgers_page: OnceCell::new(),
            transactions_page: OnceCell::new(),
        }
    }

    /// The latest ledger, resolved once per run and shared by the
    /// standalone check and every derived check that needs a
    /// `startLedger`.
    pub async fn latest_ledger(&self, client: &RpcClient) -> Result<SharedCall, MiyoError> {
        self.latest_ledger
            .get_or_init(|| async {
                client
                    .call::<Value>("getLatestLedger", None)
                    .await
                    .map(|(info, result)| SharedCall {
                        duration_ms: info.duration.as_millis() as u64,
                        http_status: info.status,
                        result,
                    })
            })
            .await
            .clone()
    }

    /// The network identity, resolved once per run and shared by the
    /// standalone check and the simulate probe.
    pub async fn network(&self, client: &RpcClient) -> Result<SharedCall, MiyoError> {
        self.network
            .get_or_init(|| async {
                client
                    .call::<Value>("getNetwork", None)
                    .await
                    .map(|(info, result)| SharedCall {
                        duration_ms: info.duration.as_millis() as u64,
                        http_status: info.status,
                        result,
                    })
            })
            .await
            .clone()
    }

    /// One page of ledgers starting at the latest ledger, resolved once
    /// per run and shared by the `getLedgers` check and the retention
    /// window check (both request the same page: the same start ledger
    /// and the same limit).
    pub async fn ledgers_page(&self, client: &RpcClient) -> Result<SharedCall, MiyoError> {
        self.ledgers_page
            .get_or_init(|| async {
                let latest = self.latest_ledger(client).await?;
                let sequence = parse_ledger_sequence(&latest.result).ok_or_else(|| {
                    MiyoError::MalformedStructure(
                        "getLatestLedger result has no usable 'sequence' field".to_string(),
                    )
                })?;
                let params = json!({
                    "startLedger": sequence,
                    "pagination": { "limit": GET_LEDGERS_PAGE_LIMIT },
                });
                client
                    .call::<Value>("getLedgers", Some(params))
                    .await
                    .map(|(info, result)| SharedCall {
                        duration_ms: info.duration.as_millis() as u64,
                        http_status: info.status,
                        result,
                    })
            })
            .await
            .clone()
    }

    /// One page of transactions starting at the latest ledger, resolved
    /// once per run and shared by the `getTransactions` check and the
    /// `getTransaction` check (both request the same page: the same
    /// start ledger and the same limit; the singular check reads the
    /// first hash out of it).
    pub async fn transactions_page(&self, client: &RpcClient) -> Result<SharedCall, MiyoError> {
        self.transactions_page
            .get_or_init(|| async {
                let latest = self.latest_ledger(client).await?;
                let sequence = parse_ledger_sequence(&latest.result).ok_or_else(|| {
                    MiyoError::MalformedStructure(
                        "getLatestLedger result has no usable 'sequence' field".to_string(),
                    )
                })?;
                let params = json!({
                    "startLedger": sequence,
                    "pagination": { "limit": GET_TRANSACTIONS_PAGE_LIMIT },
                });
                client
                    .call::<Value>("getTransactions", Some(params))
                    .await
                    .map(|(info, result)| SharedCall {
                        duration_ms: info.duration.as_millis() as u64,
                        http_status: info.status,
                        result,
                    })
            })
            .await
            .clone()
    }
}

impl Default for RunContext {
    fn default() -> Self {
        Self::new()
    }
}
