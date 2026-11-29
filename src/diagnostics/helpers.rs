//! Shared helpers for the diagnostic checks: result-field parsing,
//! failure-result construction, and arbitrary-probe result shaping.

use super::types::{CheckResult, CheckStatus, IssueCategory};
use crate::error::MiyoError;
use serde_json::Value;

/// Parse a u64 out of a result field that Stellar RPC serializes as a JSON
/// string in some responses and as a number in others; accept both, and
/// reject anything else (missing field, wrong type, unparseable string).
pub(crate) fn parse_u64_field(result: &Value, field: &str) -> Option<u64> {
    match result.get(field) {
        Some(Value::String(s)) => s.parse::<u64>().ok(),
        Some(Value::Number(n)) => n.as_u64(),
        _ => None,
    }
}

/// Parse a ledger sequence out of a `getLatestLedger` result.
///
/// Stellar RPC serializes the sequence as a JSON string in some responses
/// and as a number in others; accept both, and reject anything else
/// (missing field, wrong type, unparseable string).
pub(crate) fn parse_ledger_sequence(result: &Value) -> Option<u64> {
    parse_u64_field(result, "sequence")
}

/// Build a failure result from an error.
///
/// The HTTP status is carried into the result's top-level `http_status`
/// field whenever the error knows it (`MiyoError::HttpError`): a 500
/// from the server appears in JSON with its status, not only embedded
/// in the `error_message` string (audit F8). Errors without an HTTP
/// response (transport, timeout, malformed structure, …) carry no
/// status — `http_status` stays `None`, never invented. No request
/// duration is known at this level (the client does not attach one to
/// its errors); callers that made earlier calls in the same check pass
/// the accumulated duration via [`fail_result_with_duration`].
pub(crate) fn fail_result(
    name: &str,
    endpoint: &str,
    timestamp: String,
    err: &MiyoError,
    evidence: String,
) -> CheckResult {
    fail_result_with_duration(name, endpoint, timestamp, err, evidence, None)
}

/// Build a failure result from an error, carrying a known request
/// duration (in milliseconds) into `duration_ms`.
///
/// Used by multi-call checks when a later call fails after earlier
/// calls already completed: the failure then reports the time spent
/// on the calls that did run instead of `None`. `duration_ms` is
/// `None` when no call completed before the failure.
pub(crate) fn fail_result_with_duration(
    name: &str,
    endpoint: &str,
    timestamp: String,
    err: &MiyoError,
    evidence: String,
    duration_ms: Option<u64>,
) -> CheckResult {
    let message = err.to_string();
    let category = IssueCategory::from_error(err);
    let http_status = match err {
        MiyoError::HttpError { status, .. } => Some(*status),
        _ => None,
    };

    // Every failure carries its provider error shape in `details`
    // (see `classify_error_shape`): the coarse `IssueCategory` says
    // *what kind* of failure it is, the shape says *how* the provider
    // failed. For a rate-limited response, the server-supplied
    // `Retry-After` is also surfaced verbatim plus its numeric seconds
    // form when it parses as an integer. Nothing is synthesised when
    // the header is absent or non-numeric.
    let mut details = serde_json::Map::new();
    details.insert(
        "error_shape".to_string(),
        Value::String(crate::error::classify_error_shape(err).to_string()),
    );
    if let MiyoError::HttpError {
        status: 429,
        retry_after: Some(raw),
        ..
    } = err
    {
        details.insert("retry_after".to_string(), Value::String(raw.clone()));
        if let Ok(secs) = raw.trim().parse::<u64>() {
            details.insert("retry_after_secs".to_string(), Value::from(secs));
        }
    }

    CheckResult {
        name: name.to_string(),
        status: CheckStatus::Fail,
        timestamp,
        duration_ms,
        http_status,
        endpoint: endpoint.to_string(),
        details: Some(details),
        error: Some(category),
        error_message: Some(message),
        evidence: Some(evidence),
    }
}

/// Build a skip result for a check the `--method` filter excluded.
///
/// Used in the client-build failure path (`run_all_with_config_and_contract`),
/// where no check can run: the filter applies to every row, so a
/// non-matching check is a Skip with the same evidence as the success
/// path instead of a Fail for a failure that never involved it (audit
/// F14). The HTTP connectivity probe is skipped the same way when the
/// filter names a different check.
pub(crate) fn skip_result(name: &str, endpoint: &str, timestamp: String) -> CheckResult {
    CheckResult {
        name: name.to_string(),
        status: CheckStatus::Skip,
        timestamp,
        duration_ms: None,
        http_status: None,
        endpoint: endpoint.to_string(),
        details: None,
        error: None,
        error_message: None,
        evidence: Some("Skipped: --method filter does not match this check.".to_string()),
    }
}

/// Describe params for the evidence line without ever echoing raw values.
pub(crate) fn describe_params(params: &Option<Value>) -> &'static str {
    match params {
        None | Some(Value::Null) => "no params",
        Some(_) => "params (values redacted)",
    }
}

/// Insert a JSON-RPC `result` into `details`, representing object and
/// non-object shapes consistently and flagging truncation explicitly.
pub(crate) fn insert_result(details: &mut serde_json::Map<String, Value>, result: &Value) {
    let serialized = serde_json::to_string(result).unwrap_or_default();
    if serialized.len() < 2048 {
        match result {
            Value::Object(map) => {
                for (k, v) in map {
                    details.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            other => {
                details.insert("result".to_string(), other.clone());
            }
        }
    } else {
        details.insert("result_truncated".to_string(), Value::Bool(true));
        details.insert(
            "result_size_bytes".to_string(),
            Value::Number(serde_json::Number::from(serialized.len())),
        );
    }
}
