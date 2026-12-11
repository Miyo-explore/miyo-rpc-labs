//! Batch endpoint diagnosis from a file.
//!
//! Runs the standard [`DiagnosticReport`] checks against every endpoint in a
//! newline-delimited file with bounded concurrency, and produces a single
//! aggregate [`BatchReport`] that is JSON-serializable and versioned via
//! `schema_version` (first key of the output).
//!
//! # Limits
//! - `--concurrency` is clamped to `[1, 32]` (default 8) — at most this many
//!   endpoints are diagnosed in parallel.
//! - At most [`MAX_ENDPOINTS`] endpoint lines are read from the file (DoS guard).
//! - The endpoints file itself is capped at [`MAX_ENDPOINTS_FILE_BYTES`]
//!   (1 MiB), checked via metadata before any content is read (audit F5).
//! - `--runs` per endpoint is clamped to `[1, 10]`.

use crate::client::RpcClientConfig;
use crate::diagnostics::DiagnosticReport;
use crate::output::{format_json, sanitize_url};
use crate::url_guard::{blocked_reason, validate_url, GuardOptions};
use crate::SCHEMA_VERSION;
use crate::VERSION;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;
use url::Url;

/// Maximum endpoint lines read from a file (DoS guard).
pub const MAX_ENDPOINTS: usize = 1000;
/// Maximum accepted size for an endpoints file (1 MiB).
///
/// Mirrors the `--params-file` cap in `src/main.rs` (`MAX_PARAMS_FILE_BYTES`).
/// The size is checked via `metadata` *before* the file is opened, so an
/// oversized file is rejected without buffering it into memory. The read is
/// additionally capped (`take`) as defense in depth against a file that grows
/// between the metadata check and the read.
pub const MAX_ENDPOINTS_FILE_BYTES: u64 = 1024 * 1024;
/// Hard ceiling for `--concurrency`.
const MAX_CONCURRENCY: usize = 32;
/// Hard ceiling for `--runs` per endpoint.
const MAX_RUNS: u32 = 10;

/// One endpoint's result in a batch run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchEntry {
    /// Sanitized endpoint URL (credentials redacted via [`crate::output::sanitize_url`]).
    pub endpoint: String,
    /// Whether the line parsed to a usable `http`/`https` URL.
    pub valid: bool,
    /// Pre-serialized diagnostic report (present only for valid endpoints).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<serde_json::Value>,
    /// Error message for an invalid line (e.g. a malformed URL) or for a
    /// valid endpoint whose diagnostic task failed (audit F15).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Aggregate counts and exit code for a batch run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchSummary {
    /// Total lines attempted (valid + invalid).
    pub total: usize,
    /// Valid endpoints that received a diagnostic run.
    pub valid: usize,
    /// Invalid / unparseable lines.
    pub invalid: usize,
    /// Valid endpoints where every check passed.
    pub healthy: usize,
    /// Valid endpoints with at least one failed check.
    pub failed: usize,
    /// Aggregate exit code (see [`compute_summary`]).
    pub exit_code: u8,
}

/// Aggregate diagnostic report for a batch of endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchReport {
    pub schema_version: String,
    pub tool_version: String,
    pub runs: u32,
    pub endpoints: Vec<BatchEntry>,
    pub summary: BatchSummary,
}

/// Error reading or validating an endpoints file.
#[derive(Debug, Clone)]
pub struct BatchParseError(pub String);

impl std::fmt::Display for BatchParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl std::error::Error for BatchParseError {}

/// Parse endpoint lines from a string.
///
/// One URL per line. Blank lines and lines beginning with `#` are ignored.
/// Duplicates are removed (first occurrence wins). Output is capped at
/// [`MAX_ENDPOINTS`] entries.
pub fn parse_endpoints(content: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if seen.insert(line.to_string()) {
            out.push(line.to_string());
            if out.len() >= MAX_ENDPOINTS {
                break;
            }
        }
    }
    out
}

/// Read an endpoints file and return the parsed (unvalidated) URLs.
///
/// Rejects unreadable paths, non-regular files (directories, etc.), and files
/// larger than [`MAX_ENDPOINTS_FILE_BYTES`] — the size is checked via
/// `metadata` before any content is read, so an oversized file is rejected
/// without being buffered into memory (audit F5). A capped read (`take`)
/// backs this up in case the file grew after the metadata check.
pub fn parse_endpoints_file(path: &str) -> Result<Vec<String>, BatchParseError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| BatchParseError(format!("cannot read file '{}': {e}", path)))?;
    if !meta.is_file() {
        return Err(BatchParseError(format!(
            "endpoints file '{path}' is not a regular file"
        )));
    }
    if meta.len() > MAX_ENDPOINTS_FILE_BYTES {
        return Err(BatchParseError(format!(
            "endpoints file '{path}' is too large: {} bytes (max {MAX_ENDPOINTS_FILE_BYTES} bytes)",
            meta.len()
        )));
    }
    let file = std::fs::File::open(path)
        .map_err(|e| BatchParseError(format!("cannot read file '{}': {e}", path)))?;
    let mut content = String::new();
    let mut limited = file.take(MAX_ENDPOINTS_FILE_BYTES + 1);
    limited
        .read_to_string(&mut content)
        .map_err(|e| BatchParseError(format!("cannot read file '{}': {e}", path)))?;
    if content.len() as u64 > MAX_ENDPOINTS_FILE_BYTES {
        return Err(BatchParseError(format!(
            "endpoints file '{path}' is too large (max {MAX_ENDPOINTS_FILE_BYTES} bytes)"
        )));
    }
    Ok(parse_endpoints(&content))
}

/// Validate one endpoint line to an `http`/`https` URL.
///
/// Returns the **original** URL (not sanitized) so it can be used for actual
/// network requests. Callers must sanitize the URL at every output boundary
/// via [`crate::output::sanitize_url`]. This separation prevents credential
/// loss: sanitizing before the HTTP request turns embedded credentials into
/// `REDACTED` placeholders, breaking authentication.
///
/// This is a cheap synchronous pre-check only: it verifies scheme and host
/// presence and rejects IP-literal hosts that are not public endpoints
/// (loopback, private, link-local, metadata, …). Domain hosts are NOT
/// resolved here — full validation, including DNS resolution and the
/// same public-endpoint rule, happens per endpoint inside [`run_batch`],
/// where it can run without blocking. Batch has no private-endpoint
/// opt-out: a line that fails full validation is an invalid entry.
pub fn validate_endpoint(url: &str) -> Result<String, BatchParseError> {
    let parsed = Url::parse(url)
        .map_err(|e| BatchParseError(format!("'{}': not a valid URL ({e})", sanitize_url(url))))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(BatchParseError(format!(
            "'{}': scheme must be http or https",
            sanitize_url(url)
        )));
    }
    if parsed.host_str().is_none() {
        return Err(BatchParseError(format!(
            "'{}': missing hostname",
            sanitize_url(url)
        )));
    }
    // The URL parser normalizes unusual IPv4 spellings (hex, octal,
    // integer, short forms) into the real address before we see it, so
    // classifying the parsed address closes those spellings too.
    if let Some(host) = parsed.host() {
        let ip = match host {
            url::Host::Ipv4(ip) => Some(std::net::IpAddr::V4(ip)),
            url::Host::Ipv6(ip) => Some(std::net::IpAddr::V6(ip)),
            url::Host::Domain(_) => None,
        };
        if let Some(ip) = ip {
            if let Some(reason) = blocked_reason(ip, false) {
                return Err(BatchParseError(format!(
                    "'{}': host is not a public endpoint ({reason})",
                    sanitize_url(url)
                )));
            }
        }
    }
    // Return the original URL for network requests; sanitization happens
    // at output time to preserve embedded credentials for authentication.
    Ok(url.to_string())
}

/// The client configuration for one batch endpoint: the batch timeout
/// plus the batch `--no-follow-redirects` flag. Private endpoints are
/// never allowed in batch, so `allow_private` stays at its default.
fn batch_client_config(timeout: Duration, no_follow_redirects: bool) -> RpcClientConfig {
    RpcClientConfig::new(timeout).with_follow_redirects(!no_follow_redirects)
}

/// Compute aggregate counts + exit code from batch entries (pure, testable).
///
/// Exit-code rules:
///   - `2`: no valid endpoints were diagnosed (file error / all-invalid / empty).
///   - `1`: at least one valid endpoint had a failing check.
///   - `0`: valid endpoints exist and all passed.
///
/// A valid endpoint whose serialized report is missing (task error,
/// serialization failure) counts as **failed**, never healthy (audit F15):
/// a missing report is evidence of failure, not of a pass. The same
/// fail-closed rule applies when a present report carries no usable
/// `summary.failed` count.
pub fn compute_summary(entries: &[BatchEntry]) -> BatchSummary {
    let total = entries.len();
    let valid = entries.iter().filter(|e| e.valid).count();
    let invalid = total - valid;
    let failed = entries
        .iter()
        .filter(|e| e.valid)
        .filter(|e| {
            e.report
                .as_ref()
                .and_then(|r| r.get("summary"))
                .and_then(|s| s.get("failed"))
                .and_then(|v| v.as_u64())
                .is_none_or(|failed| failed > 0)
        })
        .count();
    let healthy = valid.saturating_sub(failed);
    let exit_code = if valid == 0 {
        2
    } else if failed > 0 {
        1
    } else {
        0
    };
    BatchSummary {
        total,
        valid,
        invalid,
        healthy,
        failed,
        exit_code,
    }
}

fn clamp_runs(runs: u32) -> usize {
    std::cmp::min(runs.max(1), MAX_RUNS)
        .try_into()
        .unwrap_or(10)
}

fn empty_report(runs: usize, exit_code: u8) -> BatchReport {
    BatchReport {
        schema_version: SCHEMA_VERSION.to_string(),
        tool_version: VERSION.to_string(),
        runs: runs as u32,
        endpoints: Vec::new(),
        summary: BatchSummary {
            total: 0,
            valid: 0,
            invalid: 0,
            healthy: 0,
            failed: 0,
            exit_code,
        },
    }
}

/// Diagnose every endpoint in `args.file` with bounded concurrency.
///
/// The checks run through `DiagnosticReport::run_all_with_validated` and
/// `format_json` — no check logic is duplicated here. Each endpoint is
/// fully validated (DNS included) inside its task before any request is
/// made; a line that fails validation is recorded as an invalid entry,
/// never probed.
pub async fn run_batch(args: &crate::BatchArgs) -> BatchReport {
    // A non-built-in --method names an arbitrary probe, which only the
    // single-endpoint path supports: as a filter it would silently skip
    // every check and report the endpoint healthy without probing
    // anything. Reject it with the no-valid-endpoints exit code before
    // any network request is made (the CLI rejects it earlier with a
    // usage error; this keeps library callers safe too).
    // `httpConnectivity` is accepted: it is a built-in diagnostic
    // check, not a JSON-RPC method, and filtering to it runs the
    // connectivity probe for every endpoint.
    if let Some(method) = &args.method {
        if method != "httpConnectivity" && !crate::is_builtin_method(method) {
            return empty_report(clamp_runs(args.runs), 2);
        }
    }
    let runs = clamp_runs(args.runs);
    let concurrency = args.concurrency.clamp(1, MAX_CONCURRENCY);
    let timeout = Duration::from_secs(args.timeout_secs);

    let lines = match parse_endpoints_file(&args.file) {
        Ok(l) => l,
        Err(_) => return empty_report(runs, 2),
    };

    let validated: Vec<(String, Result<String, BatchParseError>)> = lines
        .into_iter()
        .map(|line| {
            let res = validate_endpoint(&line);
            (line, res)
        })
        .collect();

    let sem = Arc::new(Semaphore::new(concurrency));
    let mut set = tokio::task::JoinSet::new();
    let mut slots: Vec<Option<BatchEntry>> = vec![None; validated.len()];
    // Sanitized raw lines, kept for the task-error path: a `JoinError`
    // carries no endpoint, so the slot is recovered via the task id
    // (audit F15) and the endpoint from this parallel vec.
    let raw_lines: Vec<String> = validated.iter().map(|(raw, _)| sanitize_url(raw)).collect();
    let mut id_to_slot: HashMap<tokio::task::Id, usize> = HashMap::new();

    for (i, (raw, res)) in validated.into_iter().enumerate() {
        let sem = Arc::clone(&sem);
        let method = args.method.clone();
        let net = args.expected_network.clone();
        let no_follow_redirects = args.no_follow_redirects;
        let handle = set.spawn(async move {
            let _permit = sem.acquire().await.expect("semaphore closed");
            let entry = match res {
                Ok(url) => {
                    // Full validation (DNS included) before any request:
                    // batch never allows private endpoints, and a line
                    // that fails here is invalid, not diagnosed.
                    match validate_url(
                        &url,
                        &GuardOptions {
                            allow_private: false,
                        },
                    )
                    .await
                    {
                        Ok(validated) => {
                            let config = batch_client_config(timeout, no_follow_redirects);
                            let mut report = DiagnosticReport::run_all_with_validated(
                                &validated,
                                config,
                                method.as_deref(),
                                runs,
                                None,
                                None,
                            )
                            .await;
                            if let Some(expected) = net.as_deref() {
                                report.enforce_expected_network(Some(expected));
                            }
                            // Reuse the single-endpoint serializer so the per-endpoint
                            // JSON shape is identical to `check --output json`.
                            let value = format_json(&report)
                                .ok()
                                .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
                            BatchEntry {
                                endpoint: sanitize_url(&url),
                                valid: true,
                                report: value,
                                error: None,
                            }
                        }
                        Err(e) => BatchEntry {
                            endpoint: sanitize_url(&raw),
                            valid: false,
                            report: None,
                            error: Some(e.to_string()),
                        },
                    }
                }
                Err(e) => BatchEntry {
                    endpoint: sanitize_url(&raw),
                    valid: false,
                    report: None,
                    error: Some(e.0),
                },
            };
            (i, entry)
        });
        id_to_slot.insert(handle.id(), i);
    }

    // A panicking/cancelled task used to leave its slot `None` and the
    // endpoint vanished from the report with no error (audit F15). Record
    // task errors as entries instead: the endpoint stays `valid` (it
    // parsed fine) with no report, which `compute_summary` counts as
    // failed — never healthy, never dropped.
    while let Some(res) = set.join_next_with_id().await {
        match res {
            Ok((_id, (i, entry))) => {
                slots[i] = Some(entry);
            }
            Err(e) => {
                if let Some(&i) = id_to_slot.get(&e.id()) {
                    slots[i] = Some(BatchEntry {
                        endpoint: raw_lines.get(i).cloned().unwrap_or_default(),
                        valid: true,
                        report: None,
                        error: Some(format!("diagnostic task failed: {e}")),
                    });
                }
            }
        }
    }

    let endpoints: Vec<BatchEntry> = slots.into_iter().flatten().collect();
    let summary = compute_summary(&endpoints);
    BatchReport {
        schema_version: SCHEMA_VERSION.to_string(),
        tool_version: VERSION.to_string(),
        runs: runs as u32,
        endpoints,
        summary,
    }
}

/// Machine-readable JSON for a batch report (`schema_version` is the first key).
pub fn format_batch_json(report: &BatchReport) -> Result<String, serde_json::Error> {
    serde_json::to_string_pretty(report)
}

/// Human-readable summary of a batch report.
pub fn format_batch_human(report: &BatchReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("Miyo RPC Labs v{}\n", report.tool_version));
    out.push_str(&format!(
        "Batch diagnosis: {} endpoint(s)\n\n",
        report.endpoints.len()
    ));
    for entry in &report.endpoints {
        if entry.valid {
            // A valid endpoint with no serialized report is a task or
            // serialization failure (audit F15) — show it as ERROR, never
            // as a PASS with zero counts.
            let Some(r) = entry.report.as_ref() else {
                out.push_str(&format!(
                    "  {} [ERROR] {}\n",
                    entry.endpoint,
                    entry.error.as_deref().unwrap_or("diagnostic task failed")
                ));
                continue;
            };
            let (passed, failed) = (
                r.get("summary")
                    .and_then(|s| s.get("passed"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
                r.get("summary")
                    .and_then(|s| s.get("failed"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0),
            );
            let status = if failed > 0 { "FAIL" } else { "PASS" };
            out.push_str(&format!(
                "  {} [{}] {} passed, {} failed\n",
                entry.endpoint, status, passed, failed
            ));
        } else {
            out.push_str(&format!(
                "  {} [INVALID] {}\n",
                entry.endpoint,
                entry.error.as_deref().unwrap_or("parse error")
            ));
        }
    }
    out.push_str(&format!(
        "\nSummary: {} total, {} valid, {} invalid, {} healthy, {} failed (exit code {})\n",
        report.summary.total,
        report.summary.valid,
        report.summary.invalid,
        report.summary.healthy,
        report.summary.failed,
        report.summary.exit_code
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn test_parse_strips_blanks_and_comments() {
        let out = parse_endpoints("# comment\n\n  https://a.com  \n# another\nhttps://b.com\n");
        assert_eq!(out, vec!["https://a.com", "https://b.com"]);
    }

    #[test]
    fn test_parse_dedupes() {
        let out = parse_endpoints("https://a.com\nhttps://a.com\nhttps://b.com");
        assert_eq!(out, vec!["https://a.com", "https://b.com"]);
    }

    #[test]
    fn test_parse_empty() {
        assert!(parse_endpoints("").is_empty());
        assert!(parse_endpoints("# only comments\n\n").is_empty());
    }

    #[test]
    fn test_validate_endpoint_ok() {
        assert!(validate_endpoint("https://soroban-testnet.stellar.org").is_ok());
        assert!(validate_endpoint("http://localhost:8900/rpc").is_ok());
    }

    #[test]
    fn test_validate_endpoint_rejects() {
        assert!(validate_endpoint("ftp://nope.com").is_err());
        assert!(validate_endpoint("not a url").is_err());
        assert!(validate_endpoint("https://").is_err()); // no host
    }

    #[test]
    fn test_batch_client_config_redirect_flag() {
        // Configuration-level coverage only: a behavioral integration
        // test is not possible with loopback mocks, because batch
        // rejects loopback origins before any request is made.
        let timeout = Duration::from_secs(15);
        let no_follow = batch_client_config(timeout, true);
        assert!(!no_follow.follow_redirects);
        assert!(!no_follow.allow_private);
        let follow = batch_client_config(timeout, false);
        assert!(follow.follow_redirects);
        assert!(!follow.allow_private);
    }

    #[test]
    fn test_compute_summary_exit_codes() {
        let s = compute_summary(&[healthy_entry()]);
        assert_eq!(s.exit_code, 0);
        assert_eq!(s.valid, 1);
        assert_eq!(s.healthy, 1);
        assert_eq!(s.failed, 0);

        let entries = vec![healthy_entry(), failed_entry()];
        let s = compute_summary(&entries);
        assert_eq!(s.exit_code, 1);
        assert_eq!(s.valid, 2);
        assert_eq!(s.healthy, 1);
        assert_eq!(s.failed, 1);

        let s = compute_summary(&[invalid_entry()]);
        assert_eq!(s.exit_code, 2);
        assert_eq!(s.valid, 0);
        assert_eq!(s.invalid, 1);
    }

    #[test]
    fn test_batch_json_schema_version_and_structure() {
        let report = BatchReport {
            schema_version: SCHEMA_VERSION.to_string(),
            tool_version: "0.1.0".to_string(),
            runs: 1,
            endpoints: vec![healthy_entry()],
            summary: compute_summary(&[healthy_entry()]),
        };
        let json = format_batch_json(&report).expect("serialize");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(
            parsed.get("schema_version").and_then(|v| v.as_str()),
            Some(SCHEMA_VERSION)
        );
        let endpoints = parsed.get("endpoints").and_then(|v| v.as_array()).unwrap();
        assert_eq!(endpoints.len(), 1);
        let summary = parsed.get("summary").and_then(|v| v.as_object()).unwrap();
        assert_eq!(summary.get("exit_code").and_then(|v| v.as_u64()), Some(0));
    }

    fn healthy_entry() -> BatchEntry {
        BatchEntry {
            endpoint: "https://a.com".into(),
            valid: true,
            report: Some(serde_json::json!({ "summary": { "passed": 1, "failed": 0 } })),
            error: None,
        }
    }
    fn failed_entry() -> BatchEntry {
        BatchEntry {
            endpoint: "https://b.com".into(),
            valid: true,
            report: Some(serde_json::json!({ "summary": { "passed": 0, "failed": 1 } })),
            error: None,
        }
    }
    fn invalid_entry() -> BatchEntry {
        BatchEntry {
            endpoint: "garbage".into(),
            valid: false,
            report: None,
            error: Some("bad".into()),
        }
    }

    #[test]
    fn test_batch_report_json_schema() {
        let report = BatchReport {
            schema_version: SCHEMA_VERSION.to_string(),
            tool_version: "0.1.0".to_string(),
            runs: 1,
            endpoints: vec![],
            summary: BatchSummary {
                total: 0,
                valid: 0,
                invalid: 0,
                healthy: 0,
                failed: 0,
                exit_code: 2,
            },
        };
        let json = format_batch_json(&report).expect("should serialize");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
        assert_eq!(
            parsed.get("schema_version").and_then(|v| v.as_str()),
            Some("1.0")
        );
        assert_eq!(
            parsed.get("tool_version").and_then(|v| v.as_str()),
            Some("0.1.0")
        );
        assert_eq!(parsed.get("runs").and_then(|v| v.as_u64()), Some(1));
        assert!(parsed.get("endpoints").and_then(|v| v.as_array()).is_some());
        assert_eq!(
            parsed
                .get("summary")
                .and_then(|s| s.get("exit_code"))
                .and_then(|v| v.as_u64()),
            Some(2)
        );
    }

    // ────────────────────────
    // Credential-handling tests
    // ────────────────────────

    /// `validate_endpoint` must return the ORIGINAL url (with credentials
    /// intact) so the HTTP request can authenticate. Sanitization is an
    /// output-only concern handled in `run_batch`.
    #[test]
    fn test_validate_endpoint_preserves_query_credentials() {
        let url = "https://host.example/rpc?api_key=secret123";
        let result = validate_endpoint(url).expect("should validate");
        assert_eq!(
            result, url,
            "validate_endpoint must return the original URL, not a sanitized copy"
        );
    }

    #[test]
    fn test_validate_endpoint_preserves_userinfo() {
        let url = "https://user:secret123@host.example/rpc";
        let result = validate_endpoint(url).expect("should validate");
        assert_eq!(
            result, url,
            "validate_endpoint must return the original URL with userinfo intact"
        );
        assert!(
            !result.contains("REDACTED"),
            "original URL must not be pre-sanitized"
        );
    }

    /// Error messages for invalid URLs must not leak credentials.
    #[test]
    fn test_validate_endpoint_error_sanitizes_query_credentials() {
        // Wrong scheme — URL parses, but scheme is rejected.
        let url = "ftp://user:secret@host.example/rpc?api_key=leaked";
        let err = validate_endpoint(url).unwrap_err();
        assert!(!err.0.contains("leaked"), "error leaks api_key: {}", err.0);
        assert!(
            !err.0.contains("secret"),
            "error leaks userinfo password: {}",
            err.0
        );
        assert!(
            err.0.contains("REDACTED"),
            "error should contain REDACTED: {}",
            err.0
        );
    }

    #[test]
    fn test_validate_endpoint_error_sanitizes_malformed_with_credentials() {
        // Unparseable URL with apparent userinfo.
        let url = "https://user:secret@bad host.example/rpc";
        let err = validate_endpoint(url).unwrap_err();
        assert!(!err.0.contains("secret"), "error leaks password: {}", err.0);
        assert!(
            err.0.contains("REDACTED"),
            "error should contain REDACTED: {}",
            err.0
        );
    }

    /// Existing sanitization behavior must remain correct after the fallback
    /// enhancement for unparseable URLs.
    #[test]
    fn test_sanitize_url_malformed_no_credentials_unchanged() {
        let url = "not a url at all";
        assert_eq!(crate::output::sanitize_url(url), url);
    }

    /// Raw key=value strings without a URL scheme must also be redacted
    /// when the key is sensitive.
    #[test]
    fn test_sanitize_url_raw_key_value_redacted() {
        let input = "secret_key=sk-abc123";
        let sanitized = crate::output::sanitize_url(input);
        assert!(
            !sanitized.contains("sk-abc123"),
            "raw secret leaked: {sanitized}"
        );
        assert!(
            sanitized.contains("REDACTED"),
            "should contain REDACTED: {sanitized}"
        );
    }

    /// Non-sensitive keys in raw key=value strings are preserved.
    #[test]
    fn test_sanitize_url_raw_key_value_non_sensitive_preserved() {
        let input = "monkey=value123";
        let sanitized = crate::output::sanitize_url(input);
        assert_eq!(
            sanitized, input,
            "non-sensitive key=value should be unchanged"
        );
    }

    /// Mixed raw key=value pairs: sensitive keys redacted, others preserved.
    #[test]
    fn test_sanitize_url_mixed_raw_key_value_pairs() {
        let input = "foo=bar&secret_key=leaked&token=abc123";
        let sanitized = crate::output::sanitize_url(input);
        assert!(
            !sanitized.contains("leaked"),
            "secret_key value leaked: {sanitized}"
        );
        assert!(
            !sanitized.contains("abc123"),
            "token value leaked: {sanitized}"
        );
        assert!(
            sanitized.contains("foo=bar"),
            "non-sensitive pair should be preserved: {sanitized}"
        );
        assert!(sanitized.contains("secret_key=REDACTED"));
        assert!(sanitized.contains("token=REDACTED"));
    }

    /// Bare secret-like tokens without URL structure must be redacted.
    #[test]
    fn test_sanitize_url_bare_secret_prefix_redacted() {
        let input = "sk-abc123token";
        let sanitized = crate::output::sanitize_url(input);
        assert!(
            !sanitized.contains("sk-abc123token"),
            "bare secret leaked: {sanitized}"
        );
        assert!(sanitized.contains("REDACTED"));
    }

    /// Composite sensitive keys (e.g. "my_secret") must be redacted.
    #[test]
    fn test_sanitize_url_composite_sensitive_key_redacted() {
        let input = "my_secret=s3cr3tvalue&foo=bar";
        let sanitized = crate::output::sanitize_url(input);
        assert!(
            !sanitized.contains("s3cr3tvalue"),
            "composite key value leaked: {sanitized}"
        );
        assert!(sanitized.contains("my_secret=REDACTED"));
        assert!(sanitized.contains("foo=bar"));
    }

    /// URL-encoded sensitive parameter names in unparseable URLs.
    #[test]
    fn test_sanitize_url_decoded_sensitive_param_name() {
        // Unparseable URL (space in host) with URL-encoded api_key
        let input = "https://user:pass@bad host?api%5fkey=leaked";
        let sanitized = crate::output::sanitize_url(input);
        assert!(
            !sanitized.contains("leaked"),
            "encoded param value leaked: {sanitized}"
        );
        assert!(sanitized.contains("REDACTED"));
    }

    /// Non-sensitive values must remain completely unchanged.
    #[test]
    fn test_sanitize_url_non_sensitive_preserved() {
        let input = "my-fancy-node";
        let sanitized = crate::output::sanitize_url(input);
        assert_eq!(sanitized, input, "non-sensitive string should be unchanged");

        // Non-sensitive query param in unparseable URL
        let input2 = "https://bad host?foo=bar&sort=asc";
        let sanitized2 = crate::output::sanitize_url(input2);
        assert!(
            sanitized2.contains("foo=bar"),
            "non-sensitive param should be preserved: {sanitized2}"
        );
        assert!(
            sanitized2.contains("sort=asc"),
            "non-sensitive param should be preserved: {sanitized2}"
        );
        assert!(
            !sanitized2.contains("REDACTED"),
            "non-sensitive params should not be redacted: {sanitized2}"
        );
    }

    // ────────────────────────
    // #14: human output format
    // ────────────────────────

    /// `format_batch_human` renders a compact per-endpoint block (endpoint,
    /// status, pass/fail counts) followed by an aggregate summary — and must
    /// contain no JSON syntax.
    #[test]
    fn test_format_batch_human_content() {
        let entries = vec![healthy_entry(), failed_entry(), invalid_entry()];
        let report = BatchReport {
            schema_version: SCHEMA_VERSION.to_string(),
            tool_version: "0.1.0".to_string(),
            runs: 1,
            endpoints: entries.clone(),
            summary: compute_summary(&entries),
        };
        let human = format_batch_human(&report);
        assert!(
            human.contains("https://a.com [PASS] 1 passed, 0 failed"),
            "missing healthy line: {human}"
        );
        assert!(
            human.contains("https://b.com [FAIL] 0 passed, 1 failed"),
            "missing failed line: {human}"
        );
        assert!(
            human.contains("garbage [INVALID] bad"),
            "missing invalid line: {human}"
        );
        assert!(
            human.contains(
                "Summary: 3 total, 2 valid, 1 invalid, 1 healthy, 1 failed (exit code 1)"
            ),
            "missing aggregate summary: {human}"
        );
        assert!(
            serde_json::from_str::<serde_json::Value>(&human).is_err(),
            "human output must not parse as JSON: {human}"
        );
        assert!(
            !human.contains('{') && !human.contains('}'),
            "human output must not contain JSON braces: {human}"
        );
    }

    // ────────────────────────
    // #15: batch timeout flag
    // ────────────────────────

    /// `batch` defaults to a 15-second timeout (same as `check`) and human
    /// output; `--timeout-secs` overrides the timeout.
    #[test]
    fn test_batch_args_timeout_defaults() {
        let cli = crate::Cli::try_parse_from(["miyo-rpc", "batch", "--file", "endpoints.txt"])
            .expect("parse batch with defaults");
        let args = match cli.command {
            crate::Commands::Batch(args) => args,
            _ => panic!("expected batch subcommand"),
        };
        assert_eq!(args.timeout_secs, 15);
        assert_eq!(args.output, crate::OutputFormat::Human);

        let cli = crate::Cli::try_parse_from([
            "miyo-rpc",
            "batch",
            "--file",
            "endpoints.txt",
            "--timeout-secs",
            "30",
        ])
        .expect("parse batch with --timeout-secs 30");
        let args = match cli.command {
            crate::Commands::Batch(args) => args,
            _ => panic!("expected batch subcommand"),
        };
        assert_eq!(args.timeout_secs, 30);
    }

    // ────────────────────────
    // F5: endpoints file size cap
    // ────────────────────────

    fn write_temp_file(name: &str, content: &[u8]) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("miyo_batch_{}_{}", std::process::id(), name));
        std::fs::write(&path, content).unwrap();
        path
    }

    /// An oversized file is rejected via the metadata check, without being
    /// read into memory (audit F5). The sparse 1 GiB file makes a full read
    /// observable: `read_to_string` would try to buffer a gigabyte, while
    /// the metadata check rejects it immediately.
    #[test]
    fn test_parse_endpoints_file_rejects_oversized_without_reading() {
        let mut path = std::env::temp_dir();
        path.push(format!("miyo_batch_f5_sparse_{}.txt", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(1 << 30).unwrap();
        drop(file);
        let err = parse_endpoints_file(path.to_str().unwrap()).unwrap_err();
        assert!(
            err.0.contains("too large"),
            "oversized file should be rejected as too large, got: {err}"
        );
        assert!(
            err.0.contains("1073741824"),
            "error should report the file size, got: {err}"
        );
        let _ = std::fs::remove_file(&path);

        // A real file just over the cap is rejected the same way.
        let big = vec![b'#'; (MAX_ENDPOINTS_FILE_BYTES + 1) as usize];
        let path2 = write_temp_file("f5_over.txt", &big);
        let err = parse_endpoints_file(path2.to_str().unwrap()).unwrap_err();
        assert!(err.0.contains("too large"), "got: {err}");
        let _ = std::fs::remove_file(&path2);
    }

    #[test]
    fn test_parse_endpoints_file_accepts_exactly_at_cap() {
        let mut content = b"https://a.com\n".to_vec();
        // Pad with a comment line to exactly MAX_ENDPOINTS_FILE_BYTES.
        content.push(b'#');
        while content.len() < (MAX_ENDPOINTS_FILE_BYTES as usize) - 1 {
            content.push(b'x');
        }
        content.push(b'\n');
        assert_eq!(content.len(), MAX_ENDPOINTS_FILE_BYTES as usize);
        let path = write_temp_file("f5_exact.txt", &content);
        let out = parse_endpoints_file(path.to_str().unwrap()).expect("exactly 1 MiB must parse");
        assert_eq!(out, vec!["https://a.com"]);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_parse_endpoints_file_rejects_directory() {
        let dir = std::env::temp_dir();
        let err = parse_endpoints_file(dir.to_str().unwrap()).unwrap_err();
        assert!(err.0.contains("not a regular file"), "got: {err}");
    }

    // ────────────────────────
    // F15: task errors / missing reports are failures, not healthy
    // ────────────────────────

    fn task_error_entry() -> BatchEntry {
        BatchEntry {
            endpoint: "https://c.com".into(),
            valid: true,
            report: None,
            error: Some("diagnostic task failed: task panicked".into()),
        }
    }

    #[test]
    fn test_compute_summary_missing_report_counts_as_failed() {
        // A valid endpoint with no serialized report (panicking task,
        // serialization failure) is failed — never healthy (audit F15).
        let s = compute_summary(&[task_error_entry()]);
        assert_eq!(s.valid, 1);
        assert_eq!(s.failed, 1);
        assert_eq!(s.healthy, 0);
        assert_eq!(s.exit_code, 1);

        // Mixed with a healthy endpoint: still exit 1.
        let s = compute_summary(&[healthy_entry(), task_error_entry()]);
        assert_eq!(s.failed, 1);
        assert_eq!(s.healthy, 1);
        assert_eq!(s.exit_code, 1);

        // A present report without a usable summary.failed count is
        // likewise fail-closed.
        let no_summary = BatchEntry {
            endpoint: "https://d.com".into(),
            valid: true,
            report: Some(serde_json::json!({ "checks": [] })),
            error: None,
        };
        let s = compute_summary(&[no_summary]);
        assert_eq!(s.failed, 1);
        assert_eq!(s.exit_code, 1);
    }

    #[test]
    fn test_format_batch_human_missing_report_is_error_not_pass() {
        let entries = vec![task_error_entry()];
        let report = BatchReport {
            schema_version: SCHEMA_VERSION.to_string(),
            tool_version: "0.1.0".to_string(),
            runs: 1,
            endpoints: entries.clone(),
            summary: compute_summary(&entries),
        };
        let human = format_batch_human(&report);
        assert!(
            human.contains("https://c.com [ERROR] diagnostic task failed: task panicked"),
            "missing report must render as ERROR, got: {human}"
        );
        assert!(
            !human.contains("[PASS]"),
            "must not render PASS, got: {human}"
        );
    }
}
