//! Unit tests for the diagnostics modules. Test names and count are
//! unchanged from the pre-split `src/diagnostics.rs`.

use super::*;
use crate::diagnostics::helpers::{describe_params, insert_result, parse_ledger_sequence};
use crate::diagnostics::report::{aggregate, analyze_ledger_health, summarize};
use crate::diagnostics::xdr::{
    base64_decode, base64_encode, parse_instance_executable, InstanceExecutable,
};
use serde_json::Value;

fn make_result(name: &str, status: CheckStatus, duration_ms: Option<u64>) -> CheckResult {
    CheckResult {
        name: name.to_string(),
        status,
        timestamp: "2026-01-01T00:00:00Z".to_string(),
        duration_ms,
        http_status: None,
        endpoint: "https://REDACTED".to_string(),
        details: None,
        error: None,
        error_message: None,
        evidence: None,
    }
}

#[test]
fn test_worst_status_precedence() {
    // Fail beats everything
    assert_eq!(
        worst_status(&[CheckStatus::Pass, CheckStatus::Fail]),
        CheckStatus::Fail
    );
    assert_eq!(
        worst_status(&[CheckStatus::Skip, CheckStatus::Fail]),
        CheckStatus::Fail
    );
    assert_eq!(
        worst_status(&[CheckStatus::Warn, CheckStatus::Fail]),
        CheckStatus::Fail
    );
    // Warn beats Skip and Pass (but not Fail)
    assert_eq!(
        worst_status(&[CheckStatus::Pass, CheckStatus::Warn]),
        CheckStatus::Warn
    );
    assert_eq!(
        worst_status(&[CheckStatus::Skip, CheckStatus::Warn]),
        CheckStatus::Warn
    );
    // Skip beats Pass (but not Warn or Fail)
    assert_eq!(
        worst_status(&[CheckStatus::Pass, CheckStatus::Skip]),
        CheckStatus::Skip
    );
    // Same statuses
    assert_eq!(
        worst_status(&[CheckStatus::Pass, CheckStatus::Pass]),
        CheckStatus::Pass
    );
    assert_eq!(
        worst_status(&[CheckStatus::Skip, CheckStatus::Skip]),
        CheckStatus::Skip
    );
    assert_eq!(
        worst_status(&[CheckStatus::Warn, CheckStatus::Warn]),
        CheckStatus::Warn
    );
    assert_eq!(
        worst_status(&[CheckStatus::Fail, CheckStatus::Fail]),
        CheckStatus::Fail
    );
}

#[test]
fn test_aggregate_warn_beats_skip_and_pass() {
    let per_run = vec![
        vec![make_result("x", CheckStatus::Pass, Some(100))],
        vec![make_result("x", CheckStatus::Warn, Some(100))],
        vec![make_result("x", CheckStatus::Skip, None)],
    ];
    let result = aggregate(&per_run);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].status, CheckStatus::Warn);
}

#[test]
fn test_aggregate_fail_beats_pass() {
    let per_run = vec![
        vec![make_result("x", CheckStatus::Pass, Some(100))],
        vec![make_result("x", CheckStatus::Fail, None)],
    ];
    let result = aggregate(&per_run);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].status, CheckStatus::Fail);
}

#[test]
fn test_aggregate_skip_does_not_hide_fail() {
    let per_run = vec![
        vec![
            make_result("pass", CheckStatus::Pass, Some(100)),
            make_result("skip", CheckStatus::Skip, None),
        ],
        vec![
            make_result("pass", CheckStatus::Fail, None),
            make_result("skip", CheckStatus::Skip, None),
        ],
    ];
    let result = aggregate(&per_run);
    let pass = result.iter().find(|c| c.name == "pass").unwrap();
    assert_eq!(pass.status, CheckStatus::Fail);
    let skip = result.iter().find(|c| c.name == "skip").unwrap();
    assert_eq!(skip.status, CheckStatus::Skip);
}

#[test]
fn test_aggregate_pass_plus_skip_to_skip() {
    let per_run = vec![
        vec![make_result("x", CheckStatus::Pass, Some(100))],
        vec![make_result("x", CheckStatus::Skip, None)],
    ];
    let result = aggregate(&per_run);
    assert_eq!(result[0].status, CheckStatus::Skip);
    // avg of single duration = 100
    assert_eq!(result[0].duration_ms, Some(100));
    let details = result[0].details.as_ref().unwrap();
    assert_eq!(details.get("latency_min_ms"), Some(&Value::from(100u64)));
    assert_eq!(details.get("latency_max_ms"), Some(&Value::from(100u64)));
    assert_eq!(details.get("run_count"), Some(&Value::from(2u64)));
}

#[test]
fn test_aggregate_latency_stats_are_integers() {
    // Audit F13: `latency_avg_ms` was a float while min/max were
    // integers. All three are integers now — the average is already
    // integer-truncated (sum / count), so emitting it as one loses no
    // precision.
    let per_run = vec![
        vec![make_result("x", CheckStatus::Pass, Some(100))],
        vec![make_result("x", CheckStatus::Pass, Some(200))],
    ];
    let result = aggregate(&per_run);
    let details = result[0].details.as_ref().expect("latency stats");
    assert_eq!(details.get("latency_min_ms"), Some(&Value::from(100u64)));
    assert_eq!(details.get("latency_max_ms"), Some(&Value::from(200u64)));
    assert_eq!(details.get("latency_avg_ms"), Some(&Value::from(150u64)));
    assert!(
        details.get("latency_avg_ms").is_some_and(Value::is_u64),
        "latency_avg_ms must be an integer, not a float: {:?}",
        details.get("latency_avg_ms")
    );
    assert_eq!(result[0].duration_ms, Some(150));
}

#[test]
fn test_aggregate_transient_failure() {
    let per_run = vec![
        vec![make_result("getHealth", CheckStatus::Pass, Some(120))],
        vec![make_result("getHealth", CheckStatus::Pass, Some(90))],
        vec![make_result("getHealth", CheckStatus::Fail, None)],
    ];
    let result = aggregate(&per_run);
    assert_eq!(result[0].status, CheckStatus::Fail);
    // avg = (120 + 90) / 2 = 105 (only 2 runs had durations)
    assert_eq!(result[0].duration_ms, Some(105));
    let details = result[0].details.as_ref().unwrap();
    assert_eq!(details.get("latency_min_ms"), Some(&Value::from(90u64)));
    assert_eq!(details.get("latency_max_ms"), Some(&Value::from(120u64)));
    assert_eq!(details.get("run_count"), Some(&Value::from(3u64)));
}

#[test]
fn test_single_run_aggregation_unchanged() {
    let per_run = vec![vec![make_result("x", CheckStatus::Pass, Some(100))]];
    let result = aggregate(&per_run);
    assert_eq!(result[0].status, CheckStatus::Pass);
    assert_eq!(result[0].duration_ms, Some(100));
    // No latency stats for single run
    assert!(
        result[0].details.is_none()
            || !result[0]
                .details
                .as_ref()
                .unwrap()
                .contains_key("latency_min_ms")
    );
}

#[test]
fn test_summarize_total_runs_field() {
    let checks = vec![make_result("x", CheckStatus::Pass, Some(100))];
    let summary = summarize(&checks, 5);
    assert_eq!(summary.total_runs, 5);
    assert_eq!(summary.ran, 1);
    assert_eq!(summary.passed, 1);
    assert_eq!(summary.failed, 0);
    assert_eq!(summary.skipped, 0);
}

#[test]
fn test_summarize_counts_warned_in_ran_not_passed() {
    let checks = vec![
        make_result("a", CheckStatus::Pass, Some(100)),
        make_result("b", CheckStatus::Warn, Some(100)),
        make_result("c", CheckStatus::Fail, None),
        make_result("d", CheckStatus::Skip, None),
    ];
    let summary = summarize(&checks, 2);
    assert_eq!(summary.ran, 3);
    assert_eq!(summary.passed, 1);
    assert_eq!(summary.warned, 1);
    assert_eq!(summary.failed, 1);
    assert_eq!(summary.skipped, 1);
    assert_eq!(summary.total_runs, 2);
}

fn make_ledger_result(seq: &str, hash: &str) -> CheckResult {
    let mut details = serde_json::Map::new();
    details.insert(
        "sequence".to_string(),
        serde_json::Value::String(seq.to_string()),
    );
    details.insert(
        "id".to_string(),
        serde_json::Value::String(hash.to_string()),
    );
    CheckResult {
        name: "getLatestLedger".to_string(),
        status: CheckStatus::Pass,
        timestamp: "2026-01-01T00:00:00Z".to_string(),
        duration_ms: Some(100),
        http_status: Some(200),
        endpoint: "https://example.com".to_string(),
        details: Some(details),
        error: None,
        error_message: None,
        evidence: None,
    }
}

/// Build a report from a list of per-run check vectors, running the
/// ledger-health analysis exactly like `run_all` does.
fn ledger_evidence_from(per_run: &[Vec<CheckResult>]) -> String {
    ledger_check_from(per_run)
        .and_then(|c| c.evidence.clone())
        .unwrap_or_default()
}

/// Same as [`ledger_evidence_from`] but returns the aggregated
/// `getLatestLedger` check itself, so tests can assert its status.
fn ledger_check_from(per_run: &[Vec<CheckResult>]) -> Option<CheckResult> {
    let mut checks = aggregate(per_run);
    analyze_ledger_health(per_run, &mut checks);
    checks.into_iter().find(|c| c.name == "getLatestLedger")
}

#[test]
fn test_ledger_health_single_run_inconclusive() {
    let per_run = vec![vec![make_ledger_result("100", "abc123def456")]];
    let evidence = ledger_evidence_from(&per_run);
    assert!(
        evidence.contains("100"),
        "should name the sequence: {evidence}"
    );
    assert!(
        evidence.contains("inconclusive"),
        "single run must be inconclusive: {evidence}"
    );
    assert_eq!(
        ledger_check_from(&per_run).map(|c| c.status),
        Some(CheckStatus::Pass),
        "a single run must not Warn"
    );
}

#[test]
fn test_ledger_health_advancing() {
    let per_run = vec![
        vec![make_ledger_result("100", "h0")],
        vec![make_ledger_result("101", "h0")],
        vec![make_ledger_result("102", "h0")],
    ];
    let evidence = ledger_evidence_from(&per_run);
    assert!(evidence.contains("advanced"), "evidence: {evidence}");
    assert!(evidence.contains("102"), "evidence: {evidence}");
    assert!(
        !evidence.contains("stale"),
        "advancing must not be stale: {evidence}"
    );
    assert_eq!(
        ledger_check_from(&per_run).map(|c| c.status),
        Some(CheckStatus::Pass),
        "an advancing ledger stays Pass"
    );
}

#[test]
fn test_ledger_health_stagnant() {
    let per_run = vec![
        vec![make_ledger_result("100", "deadbeef")],
        vec![make_ledger_result("100", "deadbeef")],
        vec![make_ledger_result("100", "deadbeef")],
    ];
    let evidence = ledger_evidence_from(&per_run);
    assert!(evidence.contains("possibly stale"), "evidence: {evidence}");
    assert_eq!(
        ledger_check_from(&per_run).map(|c| c.status),
        Some(CheckStatus::Warn),
        "a stagnant ledger across runs must Warn, not Pass"
    );
}

#[test]
fn test_ledger_health_inconsistent_hash() {
    let per_run = vec![
        vec![make_ledger_result("100", "aaa")],
        vec![make_ledger_result("100", "bbb")],
    ];
    let evidence = ledger_evidence_from(&per_run);
    assert!(evidence.contains("inconsistency"), "evidence: {evidence}");
    assert_eq!(
        ledger_check_from(&per_run).map(|c| c.status),
        Some(CheckStatus::Warn),
        "an inconsistent ledger across runs must Warn, not Pass"
    );
}

#[test]
fn test_ledger_health_numeric_sequence_stagnant_warns() {
    // Live endpoints return `sequence` as a JSON number, not a
    // string; the analysis must accept both forms (a string-only
    // read silently dropped every live run).
    fn numeric_result(seq: u64, hash: &str) -> CheckResult {
        let mut details = serde_json::Map::new();
        details.insert("sequence".to_string(), Value::from(seq));
        details.insert("id".to_string(), Value::String(hash.to_string()));
        CheckResult {
            name: "getLatestLedger".to_string(),
            status: CheckStatus::Pass,
            timestamp: "2026-01-01T00:00:00Z".to_string(),
            duration_ms: Some(100),
            http_status: Some(200),
            endpoint: "https://example.com".to_string(),
            details: Some(details),
            error: None,
            error_message: None,
            evidence: None,
        }
    }
    let per_run = vec![
        vec![numeric_result(100, "deadbeef")],
        vec![numeric_result(100, "deadbeef")],
    ];
    let check = ledger_check_from(&per_run).expect("getLatestLedger present");
    assert_eq!(
        check.status,
        CheckStatus::Warn,
        "a stagnant numeric-sequence ledger must Warn"
    );
    assert!(
        check
            .evidence
            .as_deref()
            .unwrap_or("")
            .contains("possibly stale"),
        "evidence: {:?}",
        check.evidence
    );
}

#[test]
fn test_ledger_health_failed_check_stays_failed() {
    // A getLatestLedger that Failed in one run must stay Fail after
    // the health analysis — Warn never overwrites a failure.
    let mut failed = make_ledger_result("100", "deadbeef");
    failed.status = CheckStatus::Fail;
    let per_run = vec![vec![make_ledger_result("100", "deadbeef")], vec![failed]];
    assert_eq!(
        ledger_check_from(&per_run).map(|c| c.status),
        Some(CheckStatus::Fail),
        "a failed ledger check must stay Fail"
    );
}

#[test]
fn test_ledger_health_no_get_latest_ledger() {
    let per_run = vec![vec![make_result("getHealth", CheckStatus::Pass, Some(100))]];
    let evidence = ledger_evidence_from(&per_run);
    assert!(
        evidence.is_empty(),
        "no getLatestLedger check → no ledger evidence: {evidence}"
    );
}

fn make_compare_report(passport: &str, seq: &str, hash: &str) -> DiagnosticReport {
    let mut net_details = serde_json::Map::new();
    net_details.insert(
        "passphrase".to_string(),
        serde_json::Value::String(passport.to_string()),
    );
    let mut ledger_details = serde_json::Map::new();
    ledger_details.insert(
        "sequence".to_string(),
        serde_json::Value::String(seq.to_string()),
    );
    ledger_details.insert(
        "id".to_string(),
        serde_json::Value::String(hash.to_string()),
    );
    DiagnosticReport {
        tool_version: "0.1.0".to_string(),
        endpoint: format!("https://peer-{seq}.example.com"),
        runs: 1,
        summary: ReportSummary {
            ran: 2,
            passed: 2,
            failed: 0,
            warned: 0,
            skipped: 0,
            total_runs: 1,
        },
        checks: vec![
            CheckResult {
                name: "getNetwork".to_string(),
                status: CheckStatus::Pass,
                timestamp: "2026-01-01T00:00:00Z".to_string(),
                duration_ms: Some(100),
                http_status: Some(200),
                endpoint: "https://primary.example.com".to_string(),
                details: Some(net_details),
                error: None,
                error_message: None,
                evidence: Some("Sent JSON-RPC 2.0 POST".to_string()),
            },
            CheckResult {
                name: "getLatestLedger".to_string(),
                status: CheckStatus::Pass,
                timestamp: "2026-01-01T00:00:00Z".to_string(),
                duration_ms: Some(100),
                http_status: Some(200),
                endpoint: "https://primary.example.com".to_string(),
                details: Some(ledger_details),
                error: None,
                error_message: None,
                evidence: Some("Sent JSON-RPC 2.0 POST".to_string()),
            },
        ],
    }
}

#[test]
fn test_compare_network_divergence() {
    let mut primary = make_compare_report("Test SDF Network ; February 2023", "100", "abc");
    let other = make_compare_report(
        "Public Global Stellar Network ; September 2015",
        "100",
        "abc",
    );
    primary.compare_with(&other);
    let evidence = primary
        .checks
        .iter()
        .find(|c| c.name == "getNetwork")
        .and_then(|c| c.evidence.as_deref())
        .unwrap_or("");
    assert!(
        evidence.contains("Network divergence"),
        "expected network divergence: {evidence}"
    );
}

#[test]
fn test_compare_ledger_divergence() {
    let mut primary = make_compare_report("Test SDF Network ; February 2023", "100", "abc");
    let other = make_compare_report("Test SDF Network ; February 2023", "101", "def");
    primary.compare_with(&other);
    let evidence = primary
        .checks
        .iter()
        .find(|c| c.name == "getLatestLedger")
        .and_then(|c| c.evidence.as_deref())
        .unwrap_or("");
    assert!(
        evidence.contains("Ledger divergence"),
        "expected ledger divergence: {evidence}"
    );
}

#[test]
fn test_compare_consistent() {
    let mut primary = make_compare_report("Test SDF Network ; February 2023", "100", "abc");
    let other = make_compare_report("Test SDF Network ; February 2023", "100", "abc");
    primary.compare_with(&other);
    for c in &primary.checks {
        let ev = c.evidence.as_deref().unwrap_or("");
        assert!(!ev.contains("divergence"), "no divergence expected: {ev}");
    }
}

// ────────────────────────
// Arbitrary-method probe helpers
// ────────────────────────

#[test]
fn test_is_builtin_method() {
    for m in [
        "getHealth",
        "getNetwork",
        "getLatestLedger",
        "getVersionInfo",
        "getEvents",
        "getLedgerEntries",
        "getLedgers",
        "getTransactions",
        "getFeeStats",
        "getTransaction",
        "simulateTransaction",
    ] {
        assert!(is_builtin_method(m), "{m} should be built-in");
    }
    for m in ["sendTransaction", ""] {
        assert!(!is_builtin_method(m), "{m} should not be built-in");
    }
}

#[test]
fn test_validate_params_accepts_object_array_null() {
    assert!(validate_params(r#"{"keys":["abc"]}"#).unwrap().is_some());
    assert!(validate_params(r#"["a","b"]"#).unwrap().is_some());
    assert!(validate_params("null").unwrap().is_none());
}

#[test]
fn test_validate_params_rejects_scalar_and_malformed() {
    assert!(validate_params("42").is_err());
    assert!(validate_params("\"str\"").is_err());
    assert!(validate_params("true").is_err());
    assert!(validate_params("not json").is_err());
    assert!(validate_params("{bad}").is_err());
}

#[test]
fn test_insert_result_object_keys_merged() {
    let mut details = serde_json::Map::new();
    insert_result(&mut details, &serde_json::json!({"a": 1, "b": "x"}));
    assert_eq!(details.get("a"), Some(&Value::from(1)));
    assert_eq!(details.get("b"), Some(&Value::from("x")));
    assert!(
        details.get("result").is_none(),
        "object keys are merged; no synthetic 'result' key"
    );
}

#[test]
fn test_insert_result_non_object_under_result_key() {
    let mut details = serde_json::Map::new();
    insert_result(&mut details, &serde_json::json!([1, 2, 3]));
    assert_eq!(details.get("result"), Some(&serde_json::json!([1, 2, 3])));
}

#[test]
fn test_insert_result_truncation_flagged() {
    let mut details = serde_json::Map::new();
    let big = "x".repeat(5000);
    insert_result(&mut details, &Value::String(big));
    assert_eq!(details.get("result_truncated"), Some(&Value::Bool(true)));
    assert!(details.get("result_size_bytes").is_some());
    assert!(
        details.get("result").is_none(),
        "oversized result must not be stored in full"
    );
}

#[test]
fn test_insert_result_boundary_2047_stored() {
    let mut details = serde_json::Map::new();
    // serialized length = 2045 chars + 2 quotes = 2047 (< 2048) -> stored.
    insert_result(&mut details, &Value::String("x".repeat(2045)));
    assert!(details.get("result_truncated").is_none());
    assert!(details.get("result").is_some(), "2047 bytes must be stored");
}

#[test]
fn test_insert_result_boundary_2048_truncated() {
    let mut details = serde_json::Map::new();
    // serialized length = 2046 chars + 2 quotes = 2048 (not < 2048) -> truncated.
    insert_result(&mut details, &Value::String("x".repeat(2046)));
    assert_eq!(details.get("result_truncated"), Some(&Value::Bool(true)));
    assert!(
        details.get("result").is_none(),
        "2048 bytes must be truncated"
    );
}

#[test]
fn test_describe_params_never_echoes_values() {
    assert_eq!(describe_params(&None), "no params");
    assert_eq!(describe_params(&Some(Value::Null)), "no params");
    let secret = Some(serde_json::json!({"api_key": "SUPERSECRET"}));
    let desc = describe_params(&secret);
    assert!(!desc.contains("SUPERSECRET"), "leaked: {desc}");
    assert!(desc.contains("redacted"));
}

#[test]
fn test_arbitrary_method_check_debug_redacts_params() {
    let check = ArbitraryMethodCheck {
        method_name: "getSecret".to_string(),
        params: Some(serde_json::json!({"api_key": "SUPERSECRET123"})),
    };
    let dbg = format!("{check:?}");
    assert!(
        !dbg.contains("SUPERSECRET123"),
        "Debug output leaked params: {dbg}"
    );
    assert!(dbg.contains("getSecret"), "Debug output: {dbg}");
    assert!(dbg.contains("<redacted>"), "Debug output: {dbg}");
}

#[test]
fn test_parse_ledger_sequence_string_and_number() {
    // Stellar RPC serializes the sequence as a string in some responses
    // and as a number in others — both must resolve.
    assert_eq!(
        parse_ledger_sequence(&serde_json::json!({"sequence": "2002985"})),
        Some(2002985)
    );
    assert_eq!(
        parse_ledger_sequence(&serde_json::json!({"sequence": 2002985})),
        Some(2002985)
    );
    // Missing, wrong-typed, or unparseable sequences are rejected.
    assert_eq!(parse_ledger_sequence(&serde_json::json!({})), None);
    assert_eq!(
        parse_ledger_sequence(&serde_json::json!({"sequence": true})),
        None
    );
    assert_eq!(
        parse_ledger_sequence(&serde_json::json!({"sequence": "not-a-number"})),
        None
    );
    assert_eq!(
        parse_ledger_sequence(&serde_json::json!({"sequence": -1})),
        None
    );
}

#[test]
fn test_base64_round_trip() {
    for bytes in [
        vec![],
        vec![0u8],
        vec![0xff; 32],
        (0u8..=255).collect::<Vec<u8>>(),
    ] {
        assert_eq!(base64_decode(&base64_encode(&bytes)).unwrap(), bytes);
    }
    assert_eq!(base64_encode(&[0xfb, 0xff, 0xfe]), "+//+");
    assert_eq!(base64_encode(&[0xfb, 0xff]), "+/8=");
    assert_eq!(base64_encode(&[0xfb]), "+w==");
    assert!(base64_decode("not!base64").is_none());
    assert!(base64_decode("AB=C").is_none());
}

/// The native XLM Stellar Asset Contract on Testnet, verified live
/// 2026-11-27. Its instance key is the exact value the RPC echoed
/// back for this contract's instance entry — an independent check of
/// the key construction, not a self-comparison.
const SAC_CONTRACT_ID: [u8; 32] = [
    0xd7, 0x92, 0x8b, 0x72, 0xc2, 0x70, 0x3c, 0xcf, 0xea, 0xf7, 0xeb, 0x9f, 0xf4, 0xef, 0x4d, 0x50,
    0x4a, 0x55, 0xa8, 0xb9, 0x79, 0xfc, 0x9b, 0x45, 0x0e, 0xa2, 0xc8, 0x42, 0xb4, 0xd1, 0xce, 0x61,
];

/// A real Wasm contract on Testnet, verified live 2026-11-27, with its
/// Wasm hash from the instance entry's executable.
const WASM_CONTRACT_ID: [u8; 32] = [
    0x64, 0xeb, 0x5e, 0x23, 0x0d, 0xb8, 0x1c, 0xea, 0xd8, 0x34, 0x2c, 0x96, 0xeb, 0xb4, 0xd7, 0x02,
    0x3b, 0xba, 0x6b, 0x04, 0xb9, 0x4f, 0xb6, 0x91, 0x03, 0x07, 0x39, 0x84, 0xc1, 0xfe, 0x84, 0xd9,
];
const WASM_HASH: [u8; 32] = [
    0xe3, 0x2b, 0xa3, 0xf3, 0xfd, 0x4a, 0x97, 0x32, 0x3a, 0x1a, 0xe5, 0x1b, 0x10, 0xc6, 0xc0, 0x32,
    0x6a, 0xfe, 0xd8, 0x50, 0xa9, 0x7d, 0x6b, 0x81, 0x1a, 0x50, 0xe8, 0xd2, 0x0e, 0x67, 0x9c, 0xa9,
];

#[test]
fn test_contract_instance_ledger_key_matches_live_echo() {
    // The RPC echoed this exact key for the SAC's instance entry.
    assert_eq!(
        contract_instance_ledger_key(&SAC_CONTRACT_ID),
        "AAAABgAAAAHXkotywnA8z+r365/0701QSlWouXn8m0UOoshCtNHOYQAAABQAAAAB"
    );
    assert_eq!(
        contract_instance_ledger_key(&WASM_CONTRACT_ID),
        "AAAABgAAAAFk614jDbgc6tg0LJbrtNcCO7prBLlPtpEDBzmEwf6E2QAAABQAAAAB"
    );
}

#[test]
fn test_contract_code_ledger_key() {
    assert_eq!(
        contract_code_ledger_key(&WASM_HASH),
        "AAAAB+Mro/P9SpcyOhrlGxDGwDJq/thQqX1rgRpQ6NIOZ5yp"
    );
}

/// Build an instance entry's `xdr` value from the documented layout
/// (used as a fixture for the parser tests, not by the check itself).
fn instance_entry_xdr(contract_id: &[u8; 32], executable: InstanceExecutable) -> String {
    let mut xdr = Vec::new();
    xdr.extend_from_slice(&6i32.to_be_bytes());
    xdr.extend_from_slice(&0i32.to_be_bytes());
    xdr.extend_from_slice(&1i32.to_be_bytes());
    xdr.extend_from_slice(contract_id);
    xdr.extend_from_slice(&20i32.to_be_bytes());
    xdr.extend_from_slice(&1i32.to_be_bytes());
    xdr.extend_from_slice(&19i32.to_be_bytes());
    match executable {
        InstanceExecutable::Wasm(hash) => {
            xdr.extend_from_slice(&0i32.to_be_bytes());
            xdr.extend_from_slice(&hash);
        }
        InstanceExecutable::StellarAsset => xdr.extend_from_slice(&1i32.to_be_bytes()),
        InstanceExecutable::ExternalRef => xdr.extend_from_slice(&2i32.to_be_bytes()),
    }
    base64_encode(&xdr)
}

#[test]
fn test_parse_instance_executable() {
    assert_eq!(
        parse_instance_executable(&instance_entry_xdr(
            &WASM_CONTRACT_ID,
            InstanceExecutable::Wasm(WASM_HASH)
        )),
        Some(InstanceExecutable::Wasm(WASM_HASH))
    );
    assert_eq!(
        parse_instance_executable(&instance_entry_xdr(
            &SAC_CONTRACT_ID,
            InstanceExecutable::StellarAsset
        )),
        Some(InstanceExecutable::StellarAsset)
    );
    assert_eq!(
        parse_instance_executable(&instance_entry_xdr(
            &SAC_CONTRACT_ID,
            InstanceExecutable::ExternalRef
        )),
        Some(InstanceExecutable::ExternalRef)
    );
    // Wrong discriminant, truncated bytes, and non-base64 are rejected.
    assert_eq!(parse_instance_executable("AAAABw=="), None);
    assert_eq!(parse_instance_executable("AAAAAA=="), None);
    assert_eq!(parse_instance_executable("not-base64!"), None);
    assert_eq!(parse_instance_executable(""), None);
}

#[test]
fn test_get_events_check_name_and_page_limit() {
    assert_eq!(GetEventsCheck.name(), "getEvents");
    assert_eq!(GET_EVENTS_PAGE_LIMIT, 10);
    assert!(is_builtin_method("getEvents"));
    assert_eq!(BUILTIN_METHODS.len(), 13);
    let checks = all_checks();
    let names: Vec<&str> = checks.iter().map(|c| c.name()).collect();
    assert_eq!(
        names,
        [
            "getHealth",
            "getNetwork",
            "getLatestLedger",
            "getVersionInfo",
            "getEvents",
            "getLedgerEntries",
            "getLedgers",
            "retentionWindow",
            "getTransactions",
            "getFeeStats",
            "getTransaction",
            "simulateTransaction"
        ]
    );
}

#[test]
fn test_get_transactions_check_name_and_page_limit() {
    assert_eq!(GetTransactionsCheck.name(), "getTransactions");
    assert_eq!(GET_TRANSACTIONS_PAGE_LIMIT, 2);
    assert!(is_builtin_method("getTransactions"));
}

#[test]
fn test_get_ledger_entries_and_get_ledgers_check_names_and_limits() {
    assert_eq!(GetLedgerEntriesCheck.name(), "getLedgerEntries");
    assert_eq!(GetLedgersCheck.name(), "getLedgers");
    assert_eq!(GET_LEDGERS_PAGE_LIMIT, 2);
    assert!(is_builtin_method("getLedgerEntries"));
    assert!(is_builtin_method("getLedgers"));
    // The probe key is the base64 XDR of an Account LedgerKey for the
    // all-zero ed25519 key: discriminant 0 (ACCOUNT), key type 0
    // (ED25519), 32 zero bytes — 40 bytes total.
    assert_eq!(
        GET_LEDGER_ENTRIES_PROBE_KEY,
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=="
    );
}
