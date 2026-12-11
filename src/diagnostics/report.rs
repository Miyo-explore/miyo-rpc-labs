//! Report orchestration: running the checks, aggregating multi-run
//! results, ledger-health analysis, network-identity enforcement, and
//! `--compare` logic.

use crate::client::{RpcClient, RpcClientConfig};
use crate::diagnostics::checks::{
    all_checks_with_options, http_connectivity_check_with_validated, ArbitraryMethodCheck,
    TtlCheckConfig,
};
use crate::diagnostics::context::RunContext;
use crate::diagnostics::helpers::{fail_result, skip_result};
use crate::diagnostics::types::{
    worst_status, CheckResult, CheckStatus, DiagnosticReport, IssueCategory, ReportSummary,
    RpcCheck,
};
use crate::error::MiyoError;
use crate::output::sanitize_url;
use crate::url_guard::{validate_url, GuardOptions, ValidatedEndpoint};
use serde_json::Value;
use std::time::Duration;

impl DiagnosticReport {
    /// Run all diagnostic checks against the endpoint and return a full report.
    ///
    /// A `runs` value of `0` is normalized to one real run: this API
    /// returns a report and has no error channel for a zero run, so
    /// returning an empty report that looks successful is not an option.
    /// (The CLI differs: it rejects `--runs 0` as a usage error, exit 2.)
    pub async fn run_all(
        url: &str,
        timeout: Duration,
        method_filter: Option<&str>,
        runs: usize,
    ) -> Self {
        Self::run_all_with_config(url, RpcClientConfig::new(timeout), method_filter, runs).await
    }

    /// Run all diagnostic checks with an explicit [`RpcClientConfig`].
    ///
    /// Same as [`run_all`](Self::run_all) but honors the config's
    /// `user_agent` and `max_response_bytes` overrides (used by the
    /// `--user-agent` / `--max-response-bytes` CLI flags). As with
    /// [`run_all`](Self::run_all), a `runs` value of `0` is normalized
    /// to one real run; the CLI rejects `--runs 0` with exit 2 instead.
    pub async fn run_all_with_config(
        url: &str,
        config: RpcClientConfig,
        method_filter: Option<&str>,
        runs: usize,
    ) -> Self {
        Self::run_all_with_config_and_contract(url, config, method_filter, runs, None, None).await
    }

    /// Run all diagnostic checks with an explicit [`RpcClientConfig`],
    /// an optional TTL check configuration, and an optional
    /// `retentionWindow` threshold override.
    ///
    /// Same as [`run_all_with_config`](Self::run_all_with_config), but
    /// when `ttl` is `Some` the `contractTtl` check runs against that
    /// contract (see [`all_checks_with_options`]), and when
    /// `retention_threshold` is `Some` it overrides
    /// `DEFAULT_MIN_RETENTION` for the `retentionWindow` check. As with
    /// [`run_all`](Self::run_all), a `runs` value of `0` is normalized
    /// to one real run; the CLI rejects `--runs 0` with exit 2 instead.
    pub async fn run_all_with_config_and_contract(
        url: &str,
        config: RpcClientConfig,
        method_filter: Option<&str>,
        runs: usize,
        ttl: Option<TtlCheckConfig>,
        retention_threshold: Option<u64>,
    ) -> Self {
        // Guard against a false "success" on an empty report: a run must
        // execute at least once. The CLI rejects zero runs as a usage
        // error; this keeps the library API safe for any caller that
        // passes 0 (same guard as `run_arbitrary_probe_with_config`).
        let runs = runs.max(1);
        let endpoint = sanitize_url(url);
        let validated = match validate_url(
            url,
            &GuardOptions {
                allow_private: config.allow_private,
            },
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                return Self::synthesized_validation_failure(
                    &endpoint,
                    &e,
                    "Validate endpoint URL",
                    method_filter,
                    ttl,
                    retention_threshold,
                );
            }
        };
        let client = match RpcClient::from_validated(validated.clone(), config.clone()) {
            Ok(c) => c,
            Err(e) => {
                return Self::synthesized_validation_failure(
                    &endpoint,
                    &e,
                    "Build RpcClient for",
                    method_filter,
                    ttl,
                    retention_threshold,
                );
            }
        };

        Self::run_all_inner(
            &client,
            &validated,
            &config,
            method_filter,
            runs,
            ttl,
            retention_threshold,
        )
        .await
    }

    /// Run all checks against an already-validated endpoint: no DNS
    /// lookup is performed here, and the client dials exactly the
    /// validated addresses. The caller is responsible for validation.
    pub(crate) async fn run_all_with_validated(
        validated: &ValidatedEndpoint,
        config: RpcClientConfig,
        method_filter: Option<&str>,
        runs: usize,
        ttl: Option<TtlCheckConfig>,
        retention_threshold: Option<u64>,
    ) -> Self {
        let runs = runs.max(1);
        let endpoint = sanitize_url(&validated.original);
        let client = match RpcClient::from_validated(validated.clone(), config.clone()) {
            Ok(c) => c,
            Err(e) => {
                return Self::synthesized_validation_failure(
                    &endpoint,
                    &e,
                    "Build RpcClient for",
                    method_filter,
                    ttl,
                    retention_threshold,
                );
            }
        };
        Self::run_all_inner(
            &client,
            validated,
            &config,
            method_filter,
            runs,
            ttl,
            retention_threshold,
        )
        .await
    }

    /// A report synthesized when the endpoint fails validation or the
    /// client cannot be built: every requested check fails and the
    /// rest are skipped per the `--method` filter, exactly as in the
    /// success path — a `--method getHealth` against an invalid URL
    /// reports 12 Skip + 1 Fail, not 13 Fail. The connectivity row is
    /// synthesized from the same error: in this path no check actually
    /// ran, so NO request is made — not even the connectivity probe.
    fn synthesized_validation_failure(
        endpoint: &str,
        err: &MiyoError,
        action: &str,
        method_filter: Option<&str>,
        ttl: Option<TtlCheckConfig>,
        retention_threshold: Option<u64>,
    ) -> Self {
        let timestamp = chrono::Utc::now().to_rfc3339();
        let mut checks: Vec<CheckResult> =
            all_checks_with_options(ttl, method_filter, retention_threshold)
                .iter()
                .map(|c| {
                    if method_filter.is_some_and(|m| m != c.name()) {
                        skip_result(c.name(), endpoint, timestamp.clone())
                    } else {
                        fail_result(
                            c.name(),
                            endpoint,
                            timestamp.clone(),
                            err,
                            format!("{action} {endpoint}."),
                        )
                    }
                })
                .collect();
        checks.insert(
            0,
            if method_filter.is_some_and(|m| m != "httpConnectivity") {
                skip_result("httpConnectivity", endpoint, timestamp.clone())
            } else {
                fail_result(
                    "httpConnectivity",
                    endpoint,
                    timestamp,
                    err,
                    format!("{action} {endpoint}."),
                )
            },
        );

        // No run was executed. Report completed runs as 1, matching the
        // runs.max(1) normalization in the entry points.
        let summary = summarize(&checks, 1);
        Self {
            tool_version: crate::VERSION.to_string(),
            endpoint: endpoint.to_string(),
            runs: 1,
            checks,
            summary,
        }
    }

    /// The run loop shared by [`run_all_with_config_and_contract`] and
    /// [`run_all_with_validated`]: `runs` iterations over the
    /// connectivity probe plus the built-in checks, then aggregation.
    async fn run_all_inner(
        client: &RpcClient,
        validated: &ValidatedEndpoint,
        config: &RpcClientConfig,
        method_filter: Option<&str>,
        runs: usize,
        ttl: Option<TtlCheckConfig>,
        retention_threshold: Option<u64>,
    ) -> Self {
        let endpoint = sanitize_url(&validated.original);
        // Run diagnostics `runs` times, collecting raw results for aggregation.
        let mut per_run: Vec<Vec<CheckResult>> = Vec::with_capacity(runs);
        for _ in 0..runs {
            // Fresh shared resolutions for this run: the latest ledger,
            // the network identity, and the two shared pages resolve at
            // most once here and are never reused by the next run.
            let ctx = RunContext::new();
            let mut run_results: Vec<CheckResult> = vec![
                http_connectivity_check_with_validated(
                    validated,
                    config.timeout,
                    &config.user_agent,
                    config.follow_redirects,
                )
                .await,
            ];

            let checks = all_checks_with_options(ttl, method_filter, retention_threshold);
            for check in &checks {
                if let Some(m) = method_filter {
                    if m != check.name() {
                        run_results.push(CheckResult {
                            name: check.name().to_string(),
                            status: CheckStatus::Skip,
                            timestamp: chrono::Utc::now().to_rfc3339(),
                            duration_ms: None,
                            http_status: None,
                            endpoint: endpoint.clone(),
                            details: None,
                            error: None,
                            error_message: None,
                            evidence: Some(
                                "Skipped: --method filter does not match this check.".to_string(),
                            ),
                        });
                        continue;
                    }
                }
                run_results.push(check.run(client, &ctx).await);
            }
            per_run.push(run_results);
        }

        // Aggregate across runs (worst status wins, durations averaged).
        let mut checks = aggregate(&per_run);
        analyze_ledger_health(&per_run, &mut checks);
        let summary = summarize(&checks, runs);
        Self {
            tool_version: crate::VERSION.to_string(),
            endpoint,
            runs,
            checks,
            summary,
        }
    }

    /// Run a single arbitrary JSON-RPC method probe (plus the raw HTTP
    /// connectivity check) against the endpoint, `runs` times.
    ///
    /// Used when `--method` names a method that is not one of the built-in
    /// checks. The method is called with the caller-supplied `params`. There is
    /// no `getLatestLedger` check here, so ledger-health analysis is a no-op.
    ///
    /// A `runs` value of `0` is normalized to one real run: this API
    /// returns a report and has no error channel for a zero run, so
    /// returning an empty report that looks successful is not an option.
    /// (The CLI differs: it rejects `--runs 0` as a usage error, exit 2.)
    pub async fn run_arbitrary_probe(
        url: &str,
        timeout: Duration,
        method: &str,
        params: Option<Value>,
        runs: usize,
    ) -> Self {
        Self::run_arbitrary_probe_with_config(
            url,
            RpcClientConfig::new(timeout),
            method,
            params,
            runs,
        )
        .await
    }

    /// Run a single arbitrary-method probe with an explicit
    /// [`RpcClientConfig`].
    ///
    /// Same as [`run_arbitrary_probe`](Self::run_arbitrary_probe) but honors
    /// the config's `user_agent` and `max_response_bytes` overrides. As with
    /// [`run_arbitrary_probe`](Self::run_arbitrary_probe), a `runs` value
    /// of `0` is normalized to one real run; the CLI rejects `--runs 0`
    /// with exit 2 instead. The endpoint URL is validated before any
    /// request is sent: a target that fails validation produces a
    /// report in which both rows fail and no request is made.
    pub async fn run_arbitrary_probe_with_config(
        url: &str,
        config: RpcClientConfig,
        method: &str,
        params: Option<Value>,
        runs: usize,
    ) -> Self {
        // Guard against a false "success" on an empty report: a probe must run
        // at least once. The CLI rejects zero runs as a usage error; this keeps the
        // library API safe for any caller.
        let runs = runs.max(1);
        let endpoint = sanitize_url(url);
        let validated = match validate_url(
            url,
            &GuardOptions {
                allow_private: config.allow_private,
            },
        )
        .await
        {
            Ok(v) => v,
            Err(e) => {
                // Endpoint failed validation: synthesize both rows from
                // the error — no request is made, not even the
                // connectivity probe.
                let timestamp = chrono::Utc::now().to_rfc3339();
                let checks: Vec<CheckResult> = vec![
                    fail_result(
                        "httpConnectivity",
                        &endpoint,
                        timestamp.clone(),
                        &e,
                        format!("Validate endpoint URL {endpoint}."),
                    ),
                    fail_result(
                        method,
                        &endpoint,
                        timestamp,
                        &e,
                        format!("Validate endpoint URL {endpoint}."),
                    ),
                ];
                let summary = summarize(&checks, 1);
                return Self {
                    tool_version: crate::VERSION.to_string(),
                    endpoint,
                    runs: 1,
                    checks,
                    summary,
                };
            }
        };
        let client = match RpcClient::from_validated(validated.clone(), config.clone()) {
            Ok(c) => c,
            Err(e) => {
                let timestamp = chrono::Utc::now().to_rfc3339();
                let checks: Vec<CheckResult> = vec![
                    fail_result(
                        "httpConnectivity",
                        &endpoint,
                        timestamp.clone(),
                        &e,
                        format!("Build RpcClient for {endpoint}."),
                    ),
                    fail_result(
                        method,
                        &endpoint,
                        timestamp,
                        &e,
                        format!("Build RpcClient for {endpoint}."),
                    ),
                ];
                let summary = summarize(&checks, 1);
                return Self {
                    tool_version: crate::VERSION.to_string(),
                    endpoint,
                    runs: 1,
                    checks,
                    summary,
                };
            }
        };

        let mut per_run: Vec<Vec<CheckResult>> = Vec::with_capacity(runs);
        for _ in 0..runs {
            let mut run_results = vec![
                http_connectivity_check_with_validated(
                    &validated,
                    config.timeout,
                    &config.user_agent,
                    config.follow_redirects,
                )
                .await,
            ];
            let probe = ArbitraryMethodCheck {
                method_name: method.to_string(),
                params: params.clone(),
            };
            // The probe ignores the context by design (it is a single
            // user-specified call), but a fresh context per run keeps the
            // call shape uniform with the built-in path.
            let ctx = RunContext::new();
            run_results.push(probe.run(&client, &ctx).await);
            per_run.push(run_results);
        }

        let checks = aggregate(&per_run);
        let summary = summarize(&checks, runs);
        Self {
            tool_version: crate::VERSION.to_string(),
            endpoint,
            runs,
            checks,
            summary,
        }
    }

    /// Apply `--expected-network` validation after a report has been generated.
    ///
    /// If `expected` is a known network name, the `getNetwork` check's
    /// passphrase detail is compared against the known passphrase. A mismatch
    /// downgrades the check to `Fail` and the summary is recomputed so
    /// `passed`/`failed`/`ran` stay consistent. A passing check with no
    /// `passphrase` at all is likewise a `Fail` (the gate must not pass
    /// silently on a missing field). Checks that already failed or are
    /// skipped are left unchanged; an unknown network name is a no-op
    /// (the CLI rejects unknown names before reaching this point).
    pub fn enforce_expected_network(&mut self, expected: Option<&str>) {
        if let Some(name) = expected {
            enforce_network_identity(&mut self.checks, name);
            self.summary = summarize(&self.checks, self.runs);
        }
    }

    /// Compare this report's network identity and ledger state against a
    /// second endpoint's report.
    ///
    /// Divergences are appended to the relevant check's `evidence` field and
    /// do **not** change the check status or the exit-code contract — the
    /// comparison is informational, intended to flag misconfigured or
    /// divergent providers. Call this after `enforce_expected_network` so
    /// passport validation applies to the primary report first.
    pub fn compare_with(&mut self, other: &DiagnosticReport) {
        compare_network_identity(&mut self.checks, &other.checks, &other.endpoint);
        compare_ledger_state(&mut self.checks, &other.checks, &other.endpoint);
    }
}

pub(crate) fn summarize(checks: &[CheckResult], runs: usize) -> ReportSummary {
    let mut s = ReportSummary {
        ran: 0,
        passed: 0,
        failed: 0,
        warned: 0,
        skipped: 0,
        total_runs: runs as u32,
    };
    for c in checks {
        match c.status {
            CheckStatus::Pass => {
                s.ran += 1;
                s.passed += 1;
            }
            CheckStatus::Fail => {
                s.ran += 1;
                s.failed += 1;
            }
            CheckStatus::Warn => {
                s.ran += 1;
                s.warned += 1;
            }
            CheckStatus::Skip => s.skipped += 1,
        }
    }
    s
}

/// Aggregate results from multiple runs into a single summary per check.
///
/// The status of each check is the "worst" across all runs (Fail > Warn > Skip > Pass),
/// and `duration_ms` becomes the average. When more than one run was performed,
/// latency statistics (min/max/avg) and `run_count` are added to `details`.
pub(crate) fn aggregate(per_run: &[Vec<CheckResult>]) -> Vec<CheckResult> {
    if per_run.is_empty() || per_run[0].is_empty() {
        return Vec::new();
    }

    let check_names: Vec<&str> = per_run[0].iter().map(|c| c.name.as_str()).collect();
    let mut aggregated = Vec::with_capacity(check_names.len());

    for name in &check_names {
        let hits: Vec<&CheckResult> = per_run
            .iter()
            .filter_map(|run| run.iter().find(|c| c.name == *name))
            .collect();
        let first = *hits.first().expect("each run has the same check names");

        // Worst status wins (Fail > Warn > Skip > Pass).
        let statuses: Vec<CheckStatus> = hits.iter().map(|c| c.status).collect();
        let status = worst_status(&statuses);

        let durations: Vec<u64> = hits.iter().filter_map(|c| c.duration_ms).collect();
        let avg_ms = if durations.is_empty() {
            None
        } else {
            Some(durations.iter().sum::<u64>() / durations.len() as u64)
        };

        let mut result = CheckResult::clone(first);
        result.status = status;
        result.duration_ms = avg_ms;

        if per_run.len() > 1 && !durations.is_empty() {
            let mut details = result.details.clone().unwrap_or_default();
            details.insert("run_count".to_string(), Value::from(per_run.len()));
            details.insert(
                "latency_min_ms".to_string(),
                Value::from(durations.iter().copied().min().unwrap()),
            );
            details.insert(
                "latency_max_ms".to_string(),
                Value::from(durations.iter().copied().max().unwrap()),
            );
            details.insert(
                "latency_avg_ms".to_string(),
                // All three latency figures are integers (audit F13):
                // the average is already integer-truncated above
                // (`sum / count`), so emitting it as a float only
                // made the JSON types inconsistent with min/max.
                Value::from(avg_ms.expect("avg_ms computed when durations are non-empty")),
            );
            result.details = Some(details);
        }

        aggregated.push(result);
    }

    aggregated
}

/// Validate the `getNetwork` check's passport against an expected network.
///
/// Looks up the passphrase for `expected_name`, then compares it to the
/// `passphrase` value in the `getNetwork` check result's `details`. On
/// mismatch, the check is downgraded to `Fail` with `IssueCategory::Other` and
/// a descriptive `error_message`/`evidence`. A passing check whose result
/// has no `passphrase` at all is also a `Fail` — the identity cannot be
/// validated, so the `--expected-network` gate must not silently pass
/// (audit F4; the check itself now also requires `passphrase`, so this
/// arm is defense in depth for any result that reached `Pass` without
/// one). Already-failing and skipped checks are left untouched (a skipped
/// `getNetwork` cannot be validated).
pub(crate) fn enforce_network_identity(checks: &mut [CheckResult], expected_name: &str) {
    let passphrase = match crate::network::network_passphrase(expected_name) {
        Some(p) => p,
        None => return,
    };
    if let Some(net) = checks.iter_mut().find(|c| c.name == "getNetwork") {
        if net.status == CheckStatus::Fail || net.status == CheckStatus::Skip {
            return;
        }
        let actual = net
            .details
            .as_ref()
            .and_then(|d| d.get("passphrase"))
            .and_then(Value::as_str);
        match actual {
            None => {
                net.status = CheckStatus::Fail;
                net.error = Some(IssueCategory::Other);
                net.error_message = Some(format!(
                    "getNetwork result has no 'passphrase' field: cannot validate --expected-network {expected_name:?}"
                ));
                net.evidence = Some(format!(
                    "Validate getNetwork passphrase against --expected-network {expected_name:?}."
                ));
            }
            Some(actual) if actual != passphrase => {
                net.status = CheckStatus::Fail;
                net.error = Some(IssueCategory::Other);
                net.error_message = Some(format!(
                    "network passphrase mismatch: expected {passphrase:?}, got {actual:?}"
                ));
                net.evidence = Some(format!(
                    "Validate getNetwork passphrase against --expected-network {expected_name:?}."
                ));
            }
            Some(_) => {}
        }
    }
}

/// Append a ledger-health analysis to the `getLatestLedger` check's evidence.
///
/// Compares the ledger `sequence` and `id` (hash) across runs. Because checks
/// execute back-to-back with no delay, a repeated sequence is **not** treated
/// as proof of staleness — we surface "possibly stale" evidence rather than a
/// hard `Fail` — so a verdict is only ever attached to evidence the data can
/// substantiate. A strictly increasing sequence is healthy progress; an
/// identical sequence *and* identical hash across consecutive runs is
/// "possibly stale"; an identical sequence with a changing hash is a ledger
/// inconsistency. If there is no successful `getLatestLedger` run this is a
/// no-op (the check is already `Fail`).
///
/// When at least two runs were performed and the ledger is stagnant or
/// inconsistent, the aggregated `getLatestLedger` check is downgraded from
/// `Pass` to [`CheckStatus::Warn`] so a frozen endpoint no longer looks
/// healthy in CI. The downgrade only applies to a check that aggregated to
/// `Pass` (a `Fail` from any run stays `Fail`; a `Skip` stays `Skip`), and
/// a single run stays inconclusive (no false Warn). Warn does not change
/// the exit code — only `Fail` exits `1`.
pub(crate) fn analyze_ledger_health(per_run: &[Vec<CheckResult>], checks: &mut [CheckResult]) {
    let ledger = match checks.iter_mut().find(|c| c.name == "getLatestLedger") {
        Some(c) => c,
        None => return,
    };

    // Collect sequence + hash from every run that produced a result.
    // Stellar RPC serializes the sequence as a JSON string in some
    // responses and as a number in others — live endpoints return a
    // number — so accept both, normalizing to a string for comparison.
    // (Reading only the string form silently dropped every live run,
    // which made this analysis a no-op on real endpoints.)
    let mut seqs: Vec<String> = Vec::new();
    let mut hashes: Vec<String> = Vec::new();
    for run in per_run {
        if let Some(lr) = run.iter().find(|c| c.name == "getLatestLedger") {
            if let Some(details) = &lr.details {
                let seq = match details.get("sequence") {
                    Some(Value::String(s)) => s.parse::<u64>().ok(),
                    Some(Value::Number(n)) => n.as_u64(),
                    _ => None,
                };
                if let Some(seq) = seq {
                    seqs.push(seq.to_string());
                }
                if let Some(h) = details.get("id").and_then(|v| v.as_str()) {
                    hashes.push(h.to_string());
                }
            }
        }
    }

    // No successful getLatestLedger runs — already Failed by the aggregator.
    if seqs.is_empty() {
        return;
    }

    let existing = ledger.evidence.take().unwrap_or_default();
    // Whether the aggregated check is downgraded Pass -> Warn: only for a
    // stagnant or inconsistent ledger seen across at least two runs.
    // A single run is inconclusive; an advancing ledger is healthy.
    let (verdict, downgrade_to_warn) = if seqs.len() == 1 {
        let hash = hashes.first().and_then(|h| h.get(..8)).unwrap_or("?");
        (
            format!(
                " Ledger sequence {}, hash {}: self-run freshness inconclusive — use --runs > 1.",
                seqs[0], hash
            ),
            false,
        )
    } else {
        let unique_seqs: std::collections::HashSet<&str> =
            seqs.iter().map(String::as_str).collect();
        let unique_hashes: std::collections::HashSet<&str> =
            hashes.iter().map(String::as_str).collect();
        if unique_seqs.len() > 1 {
            (
                format!(
                    " Ledger advanced from {} to {} across {} runs — healthy.",
                    seqs.first().unwrap(),
                    seqs.last().unwrap(),
                    seqs.len()
                ),
                false,
            )
        } else if unique_hashes.len() <= 1 {
            // Same sequence across runs, and every observed hash agrees
            // (or no hash was observed at all — the hash comparison is
            // unavailable, not a contradiction): possibly stale.
            let hash = hashes.first().and_then(|h| h.get(..8)).unwrap_or("?");
            (
                format!(
                    " Ledger sequence {} (hash {}:) unchanged across {} consecutive runs — possibly stale endpoint.",
                    seqs[0], hash, seqs.len()
                ),
                true,
            )
        } else {
            (
                format!(
                    " Ledger sequence {} stable but hash changed across {} runs — possible ledger inconsistency.",
                    seqs[0], seqs.len()
                ),
                true,
            )
        }
    };
    if downgrade_to_warn && ledger.status == CheckStatus::Pass {
        ledger.status = CheckStatus::Warn;
    }
    ledger.evidence = Some(format!("{}{}", existing, verdict));
}

/// Append network-identity (passport) divergence evidence to the `getNetwork`
/// check when the two endpoints report different passphrases.
pub(crate) fn compare_network_identity(
    checks: &mut [CheckResult],
    other: &[CheckResult],
    other_endpoint: &str,
) {
    // Extract passports via immutable borrows first so we can safely take a
    // mutable borrow afterwards to write evidence (avoids E0502).
    // The field is `passphrase` (see `all_checks`).
    let primary_pp = checks
        .iter()
        .find(|c| c.name == "getNetwork" && c.status == CheckStatus::Pass)
        .and_then(|c| c.details.as_ref())
        .and_then(|d| d.get("passphrase"))
        .and_then(|v| v.as_str())
        .map(String::from);
    let other_pp = other
        .iter()
        .find(|c| c.name == "getNetwork" && c.status == CheckStatus::Pass)
        .and_then(|c| c.details.as_ref())
        .and_then(|d| d.get("passphrase"))
        .and_then(|v| v.as_str())
        .map(String::from);

    if let (Some(p), Some(o)) = (primary_pp, other_pp) {
        if p != o {
            if let Some(c) = checks.iter_mut().find(|c| c.name == "getNetwork") {
                let ev = c.evidence.take().unwrap_or_default();
                c.evidence = Some(format!(
                    "{ev} Network divergence vs {other_endpoint}: passport '{p}' != '{o}'."
                ));
            }
        }
    }
}

/// Append ledger-state divergence evidence to the `getLatestLedger` check when
/// the two endpoints report a different ledger sequence or hash.
pub(crate) fn compare_ledger_state(
    checks: &mut [CheckResult],
    other: &[CheckResult],
    other_endpoint: &str,
) {
    let primary = checks
        .iter()
        .find(|c| c.name == "getLatestLedger" && c.status == CheckStatus::Pass)
        .and_then(|c| c.details.as_ref());
    let other_ledger = other
        .iter()
        .find(|c| c.name == "getLatestLedger" && c.status == CheckStatus::Pass)
        .and_then(|c| c.details.as_ref());

    if let (Some(p), Some(o)) = (primary, other_ledger) {
        // Sequence is a JSON string in some responses and a number in
        // others (live endpoints return a number); accept both, as in
        // `analyze_ledger_health`.
        let seq_of = |d: &serde_json::Map<String, Value>| -> Option<String> {
            match d.get("sequence") {
                Some(Value::String(s)) => s.parse::<u64>().ok().map(|n| n.to_string()),
                Some(Value::Number(n)) => n.as_u64().map(|n| n.to_string()),
                _ => None,
            }
        };
        let p_seq = seq_of(p);
        let o_seq = seq_of(o);
        let p_hash = p.get("id").and_then(|v| v.as_str()).map(String::from);
        let o_hash = o.get("id").and_then(|v| v.as_str()).map(String::from);

        if let (Some(p_seq), Some(o_seq)) = (p_seq, o_seq) {
            if p_seq != o_seq || p_hash != o_hash {
                if let Some(c) = checks.iter_mut().find(|c| c.name == "getLatestLedger") {
                    let ev = c.evidence.take().unwrap_or_default();
                    c.evidence = Some(format!(
                        "{ev} Ledger divergence vs {other_endpoint}: sequence {p_seq} (hash {}) != {o_seq} (hash {}).",
                        p_hash.unwrap_or_else(|| "?".to_string()),
                        o_hash.unwrap_or_else(|| "?".to_string())
                    ));
                }
            }
        }
    }
}
