//! Integration tests for the Miyo RPC Labs CLI.
//!
//! These tests exercise the CLI through `std::process::Command`.
//! They validate help/version output and argument validation.
//! No network access is required.

use std::process::Command;

/// Build a mock response body that echoes the request's JSON-RPC `id`.
///
/// The client allocates a fresh request id per call, so a static
/// `"id": 1` body only matches the first call from a client. The template
/// keeps its fixed payload; only an existing `id` is rewritten from the
/// incoming request.
fn echo_id_body(template: serde_json::Value) -> impl Fn(&mockito::Request) -> Vec<u8> {
    move |req: &mockito::Request| {
        let mut body = template.clone();
        let req_id = req
            .body()
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok())
            .and_then(|v| v.get("id").cloned())
            .unwrap_or(serde_json::Value::from(1));
        if let serde_json::Value::Object(map) = &mut body {
            if map.contains_key("id") {
                map.insert("id".to_string(), req_id);
            }
        }
        serde_json::to_vec(&body).expect("valid JSON")
    }
}

/// Path to the compiled `miyo-rpc` binary, provided by cargo's test harness.
const BIN: &str = env!("CARGO_BIN_EXE_miyo-rpc");

#[test]
fn test_version_flag() {
    let output = Command::new(BIN)
        .arg("--version")
        .output()
        .expect("failed to run --version");
    assert!(output.status.success(), "version command should succeed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("miyo-rpc 0.7.0"),
        "version output should contain 'miyo-rpc 0.7.0', got: {stdout}"
    );
}

#[test]
fn test_help_flag() {
    let output = Command::new(BIN)
        .arg("--help")
        .output()
        .expect("failed to run --help");
    assert!(output.status.success(), "help command should succeed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Miyo RPC Labs"),
        "help output should contain tool name, got: {stdout}"
    );
}

#[test]
fn test_help_flag_lists_checks() {
    let output = Command::new(BIN)
        .arg("--help")
        .output()
        .expect("failed to run --help");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("check"),
        "help should mention 'check' subcommand"
    );
}

#[test]
fn test_check_missing_url() {
    let output = Command::new(BIN)
        .arg("check")
        .output()
        .expect("failed to execute miyo-rpc check");
    // Missing required --url should be a failure
    assert!(!output.status.success(), "check without --url should fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("required") || stderr.contains("url") || stderr.contains("USAGE"),
        "stderr should mention url requirement, got: {stderr}"
    );
}

#[test]
fn test_check_invalid_url() {
    let output = Command::new(BIN)
        .args(["check", "--url", "not-a-url"])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(
        !output.status.success(),
        "check with invalid URL should fail"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("FAIL"),
        "output should show FAIL for invalid URL"
    );
}

#[test]
fn test_check_invalid_scheme_rejected() {
    let output = Command::new(BIN)
        .args(["check", "--url", "ftp://example.com/rpc"])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(!output.status.success(), "ftp scheme should be rejected");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("FAIL"),
        "output should show FAIL for invalid scheme"
    );
}

#[test]
fn test_check_empty_method_rejected() {
    // An empty --method is a usage error (exit code 2) rejected before any
    // network request is made. The URL is unreachable on purpose: the guard
    // must fire before the client is even constructed.
    let output = Command::new(BIN)
        .args(["check", "--url", "http://127.0.0.1:1", "--method", ""])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "empty --method should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("empty"),
        "stderr should mention 'empty', got: {stderr}"
    );
}

#[test]
fn test_check_whitespace_method_rejected() {
    let output = Command::new(BIN)
        .args(["check", "--url", "http://127.0.0.1:1", "--method", "   "])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "whitespace-only --method should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("empty"),
        "stderr should mention 'empty', got: {stderr}"
    );
}

#[test]
fn test_check_valid_method_not_rejected_with_code_2() {
    // A valid built-in method must not trigger the empty-method guard.
    // The loopback URL refuses the connection immediately, so the run
    // fails with code 1 (failed checks) — never code 2 — and no live
    // endpoint is contacted.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--method",
            "getHealth",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_ne!(
        output.status.code(),
        Some(2),
        "valid --method must not exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("must not be empty"),
        "valid --method must not trigger the empty-method guard, got: {stderr}"
    );
}

#[test]
fn test_check_max_response_bytes_zero_rejected() {
    // A zero cap is a usage error (exit code 2) rejected before any
    // network request is made. The URL is unreachable on purpose: the
    // guard must fire before the client is even constructed.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--max-response-bytes",
            "0",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "zero --max-response-bytes should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("greater than 0"),
        "stderr should mention the bound, got: {stderr}"
    );
}

#[test]
fn test_check_timeout_secs_zero_rejected() {
    // A zero timeout is a usage error (exit code 2) rejected before any
    // network request is made (audit F9) — like --max-response-bytes 0.
    // The URL is unreachable on purpose: the guard must fire before the
    // client is even constructed.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--timeout-secs",
            "0",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "zero --timeout-secs should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("greater than 0"),
        "stderr should mention the bound, got: {stderr}"
    );
}

#[test]
fn test_check_runs_above_max_warns_and_clamps_to_ten() {
    // --runs above the 10-run maximum is clamped to 10 with a warning
    // on stderr (audit F9) instead of happening silently. The loopback
    // URL refuses the connection immediately, so the run fails with
    // code 1 (failed checks) — never code 2 — and the JSON report must
    // show the effective run count actually executed.
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            "http://127.0.0.1:1",
            "--method",
            "getHealth",
            "--runs",
            "99",
            "--output",
            "json",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(1),
        "clamped --runs run should exit 1 (failed checks), got {:?}",
        output.status.code()
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("clamped to 10"),
        "stderr should warn about the clamp, got: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("\"total_runs\": 10"),
        "JSON report must show the clamped run count, got: {stdout}"
    );
}

#[test]
fn test_check_max_response_bytes_non_numeric_rejected() {
    // clap rejects a non-numeric value for the usize flag with exit code 2.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--max-response-bytes",
            "abc",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "non-numeric --max-response-bytes should exit with code 2"
    );
}

#[test]
fn test_check_user_agent_flag_accepted() {
    // The flag must parse cleanly. The loopback URL refuses the connection
    // immediately, so the run fails with code 1 (failed checks) — never
    // code 2 — and no live endpoint is contacted.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--method",
            "getHealth",
            "--user-agent",
            "custom/1.0",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_ne!(
        output.status.code(),
        Some(2),
        "--user-agent should be accepted, not rejected as a usage error"
    );
}

/// Local server that 302-redirects `/` to `/target`, which answers with a
/// healthy JSON-RPC result. Used to prove `--no-follow-redirects` end to
/// end (loopback only; no live endpoint is contacted).
fn redirect_mock_server() -> mockito::ServerGuard {
    let mut server = mockito::Server::new();
    let target = format!("{}/target", server.url());
    server
        .mock("POST", "/")
        .with_status(302)
        .with_header("location", target.as_str())
        .create();
    server
        .mock("GET", "/")
        .with_status(302)
        .with_header("location", target.as_str())
        .create();
    // reqwest converts POST to GET when following a 302, so the target
    // mock answers GET. The same 200 also satisfies the httpConnectivity
    // check (any status < 500 passes).
    server
        .mock("GET", "/target")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jsonrpc":"2.0","id":1,"result":{"status":"healthy","latestLedger":51583040,"oldestLedger":51565760,"ledgerRetentionWindow":17281}}"#)
        .create();
    server
}

#[test]
fn test_check_follows_redirects_by_default() {
    let server = redirect_mock_server();
    let url = server.url();
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getHealth",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(
        output.status.success(),
        "redirect should be followed by default, got exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn test_check_no_follow_redirects_reports_302() {
    // With the flag set, the getHealth check fails on the 302 (exit 1)
    // and the 3xx status is reported in the output. The httpConnectivity
    // probe honours the flag too: it reports the redirect as a failure
    // with the Location, instead of following it.
    let server = redirect_mock_server();
    let url = server.url();
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getHealth",
            "--no-follow-redirects",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(1),
        "unfollowed 302 should fail the check with exit 1"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("302"),
        "output should report the 302 status, got: {stdout}"
    );
    assert!(
        stdout.contains("httpConnectivity") && stdout.contains("redirect not followed"),
        "httpConnectivity should report the unfollowed redirect, got: {stdout}"
    );
    assert!(
        stdout.contains("redirect_location"),
        "httpConnectivity details should carry the redirect target, got: {stdout}"
    );
}

/// Local mock server answering a healthy getEvents flow (GET +
/// getLatestLedger + getEvents). The latest ledger emits no events, which
/// is still a Pass. Loopback only; no live endpoint is contacted.
fn get_events_mock_server() -> mockito::ServerGuard {
    let mut server = mockito::Server::new();
    server.mock("GET", "/").with_status(200).create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getLatestLedger""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jsonrpc":"2.0","id":1,"result":{"id":"abc","sequence":"2002985","closeTime":"1765223032"}}"#)
        .create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getEvents""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body_from_request(echo_id_body(serde_json::json!({"jsonrpc":"2.0","id":1,"result":{"events":[],"latestLedger":2002985,"oldestLedger":2002900}})))
        .create();
    server
}

#[test]
fn test_check_method_get_events() {
    let server = get_events_mock_server();
    let url = server.url();
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getEvents",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(
        output.status.success(),
        "getEvents check should pass, got exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("getEvents"),
        "output should name the getEvents check, got: {stdout}"
    );
    assert!(
        stdout.contains("PASS"),
        "output should show PASS, got: {stdout}"
    );
    assert!(
        stdout.contains("events_returned: 0"),
        "output should report the empty page, got: {stdout}"
    );
}

/// Local mock server answering a healthy getLedgerEntries flow (GET +
/// getLedgerEntries). The probe account has no entry on this mock, which
/// is still a Pass. Loopback only; no live endpoint is contacted.
fn get_ledger_entries_mock_server() -> mockito::ServerGuard {
    let mut server = mockito::Server::new();
    server.mock("GET", "/").with_status(200).create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getLedgerEntries""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jsonrpc":"2.0","id":1,"result":{"entries":[],"latestLedger":5841158}}"#)
        .create();
    server
}

#[test]
fn test_check_method_get_ledger_entries() {
    let server = get_ledger_entries_mock_server();
    let url = server.url();
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getLedgerEntries",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(
        output.status.success(),
        "getLedgerEntries check should pass, got exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("getLedgerEntries"),
        "output should name the getLedgerEntries check, got: {stdout}"
    );
    assert!(
        stdout.contains("PASS"),
        "output should show PASS, got: {stdout}"
    );
    assert!(
        stdout.contains("entries_returned: 0"),
        "output should report the empty result, got: {stdout}"
    );
}

/// Local mock server answering a healthy getLedgers flow (GET +
/// getLatestLedger + getLedgers). The latest ledger is the only page
/// entry, which is still a Pass. Loopback only; no live endpoint is
/// contacted.
fn get_ledgers_mock_server() -> mockito::ServerGuard {
    let mut server = mockito::Server::new();
    server.mock("GET", "/").with_status(200).create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getLatestLedger""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jsonrpc":"2.0","id":1,"result":{"id":"abc","sequence":"5841158","closeTime":"1763726400"}}"#)
        .create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getLedgers""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body_from_request(echo_id_body(serde_json::json!({"jsonrpc":"2.0","id":1,"result":{"ledgers":[{"hash":"abc","sequence":5841158,"ledgerCloseTime":"1763726400"}],"latestLedger":5841158,"oldestLedger":5720199,"cursor":"5841158"}})))
        .create();
    server
}

#[test]
fn test_check_method_get_ledgers() {
    let server = get_ledgers_mock_server();
    let url = server.url();
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getLedgers",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(
        output.status.success(),
        "getLedgers check should pass, got exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("getLedgers"),
        "output should name the getLedgers check, got: {stdout}"
    );
    assert!(
        stdout.contains("PASS"),
        "output should show PASS, got: {stdout}"
    );
    assert!(
        stdout.contains("ledgers_returned: 1"),
        "output should report the one ledger, got: {stdout}"
    );
}

/// Local mock server answering a healthy getTransactions flow (GET +
/// getLatestLedger + getTransactions). The latest ledger holds one
/// transaction, which is still a Pass. Loopback only; no live endpoint is
/// contacted.
fn get_transactions_mock_server() -> mockito::ServerGuard {
    let mut server = mockito::Server::new();
    server.mock("GET", "/").with_status(200).create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getLatestLedger""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jsonrpc":"2.0","id":1,"result":{"id":"abc","sequence":"5841158","closeTime":"1763726400"}}"#)
        .create();
    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getTransactions""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body_from_request(echo_id_body(serde_json::json!({"jsonrpc":"2.0","id":1,"result":{"transactions":[{"status":"SUCCESS","hash":"abc","ledger":5841158,"createdAt":"1763726400","applicationOrder":1,"feeCharged":"100","operationCount":1,"envelopeXdr":"AAAAAQ==","resultXdr":"AAAAAAAAAAGQAAAAAAAAAA","resultMetaXdr":"AAAAAA=="}],"latestLedger":5841158,"oldestLedger":5720199,"cursor":"5841158-0000000001"}})))
        .create();
    server
}

#[test]
fn test_check_method_get_transactions() {
    let server = get_transactions_mock_server();
    let url = server.url();
    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getTransactions",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert!(
        output.status.success(),
        "getTransactions check should pass, got exit {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("getTransactions"),
        "output should name the getTransactions check, got: {stdout}"
    );
    assert!(
        stdout.contains("PASS"),
        "output should show PASS, got: {stdout}"
    );
    assert!(
        stdout.contains("transactions_returned: 1"),
        "output should report the one transaction, got: {stdout}"
    );
}

/// Local mock server answering a healthy getHealth (GET + POST).
/// Used for batch output-format tests (loopback only; no live endpoint
/// is contacted).
fn healthy_batch_mock_server() -> mockito::ServerGuard {
    let mut server = mockito::Server::new();
    server.mock("GET", "/").with_status(200).create();
    server
        .mock("POST", "/")
        .match_header("content-type", "application/json")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body(r#"{"jsonrpc":"2.0","id":1,"result":{"status":"healthy","latestLedger":51583040,"oldestLedger":51565760,"ledgerRetentionWindow":17281}}"#)
        .create();
    server
}

fn write_endpoints_file(name: &str, content: &str) -> std::path::PathBuf {
    let mut path = std::env::temp_dir();
    path.push(name);
    std::fs::write(&path, content).unwrap();
    path
}

#[test]
fn test_batch_loopback_endpoint_rejected_human() {
    // Batch has no private-endpoint opt-out: a loopback endpoint is an
    // invalid entry (exit 2) and the human output still renders the
    // aggregate summary instead of JSON.
    let server = healthy_batch_mock_server();
    let path = write_endpoints_file("miyo_batch_cli_human.txt", &format!("{}\n", server.url()));
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--output",
            "human",
            "--method",
            "getHealth",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "batch with a loopback endpoint should exit 2, got {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("[INVALID]"),
        "human output should mark the endpoint INVALID, got: {stdout}"
    );
    assert!(
        stdout.contains("loopback"),
        "human output should name the rejection reason, got: {stdout}"
    );
    assert!(
        stdout.contains("Summary:"),
        "human output should end with an aggregate summary, got: {stdout}"
    );
    assert!(
        serde_json::from_str::<serde_json::Value>(&stdout).is_err(),
        "human output must not parse as JSON: {stdout}"
    );
}

#[test]
fn test_batch_loopback_endpoint_rejected_json() {
    // Batch has no private-endpoint opt-out: a loopback endpoint is an
    // invalid entry (exit 2) and the JSON document still carries
    // schema_version 1.0 with the rejection counted.
    let server = healthy_batch_mock_server();
    let path = write_endpoints_file("miyo_batch_cli_json.txt", &format!("{}\n", server.url()));
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--output",
            "json",
            "--method",
            "getHealth",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "batch with a loopback endpoint should exit 2, got {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parsed: serde_json::Value =
        serde_json::from_str(&stdout).expect("json output must parse as JSON");
    assert_eq!(
        parsed.get("schema_version").and_then(|v| v.as_str()),
        Some("1.0"),
        "json output must carry schema_version 1.0"
    );
    assert_eq!(
        parsed
            .get("summary")
            .and_then(|s| s.get("exit_code"))
            .and_then(|v| v.as_u64()),
        Some(2),
        "rejected batch must report exit_code 2"
    );
    assert_eq!(
        parsed
            .get("summary")
            .and_then(|s| s.get("invalid"))
            .and_then(|v| v.as_u64()),
        Some(1),
        "loopback endpoint must count as invalid"
    );
}

#[test]
fn test_batch_timeout_secs_flag_accepted() {
    // #15: `--timeout-secs` must parse on `batch` — the batch runs and
    // reports its summary instead of failing with a clap usage error.
    // The loopback line is invalid (no private-endpoint opt-out in
    // batch), so the run exits 2 for the invalid endpoint, not for
    // the flag.
    let path = write_endpoints_file("miyo_batch_cli_timeout.txt", "http://127.0.0.1:1\n");
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--timeout-secs",
            "30",
            "--method",
            "getHealth",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "--timeout-secs should be accepted (exit 2 from the invalid endpoint, not a usage error)"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stderr.contains("unexpected argument"),
        "stderr must not report a clap error, got: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Summary:"),
        "batch should still report its summary, got: {stdout}"
    );
}

#[test]
fn test_batch_timeout_secs_zero_rejected() {
    // Audit F9, batch half: a zero timeout is a usage error (exit code 2)
    // rejected before any network request is made — same guard as `check`.
    // The loopback URL refuses the connection, so a missing guard would
    // run the batch and exit 1 instead.
    let path = write_endpoints_file("miyo_batch_cli_timeout0.txt", "http://127.0.0.1:1\n");
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--timeout-secs",
            "0",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "zero --timeout-secs should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("greater than 0"),
        "stderr should mention the bound, got: {stderr}"
    );
}

#[test]
fn test_batch_runs_above_max_warns_and_clamps_to_ten() {
    // --runs above the 10-run maximum is clamped to 10 with a warning
    // on stderr instead of happening silently.
    // The loopback line is invalid (no private-endpoint opt-out in
    // batch), so the run exits 2 — never 1 — and no run is executed.
    // The JSON `"runs": 10` below only shows that the summary echoes
    // the clamped requested value; it does not prove ten runs ran.
    let path = write_endpoints_file("miyo_batch_cli_runs99.txt", "http://127.0.0.1:1\n");
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--method",
            "getHealth",
            "--runs",
            "99",
            "--output",
            "json",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "clamped --runs run should exit 2 (invalid endpoint), got {:?}",
        output.status.code()
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("clamped to 10"),
        "stderr should warn about the clamp, got: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("\"runs\": 10"),
        "JSON report must echo the clamped requested run count, got: {stdout}"
    );
}

#[test]
fn test_batch_endpoints_file_too_large_rejected() {
    // Audit F5: an endpoints file over the 1 MiB cap is rejected with a
    // clear error and exit code 2, before any endpoint is diagnosed.
    let mut content = vec![b'#'; 1024 * 1024 + 1];
    content.extend_from_slice(b"\nhttps://a.com\n");
    let path = write_endpoints_file(
        "miyo_batch_cli_toolarge.txt",
        &String::from_utf8_lossy(&content),
    );
    let output = Command::new(BIN)
        .args(["batch", "--file", path.to_str().unwrap()])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "oversized endpoints file should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("too large"),
        "stderr should report the file as too large, got: {stderr}"
    );
}

#[test]
fn test_warn_only_run_exits_zero() {
    // #34: a Warn-only run must exit 0 — only Fail exits 1. The mock
    // endpoint returns the same ledger sequence + hash on every call,
    // so `getLatestLedger` Warns (stagnant) instead of Passing.
    let mut server = mockito::Server::new();
    let url = server.url();

    server
        .mock("GET", "/")
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body("{}")
        .create();

    server
        .mock("POST", "/")
        .match_body(mockito::Matcher::Regex(
            r#""method":"getLatestLedger""#.to_string(),
        ))
        .with_status(200)
        .with_header("content-type", "application/json")
        .with_body_from_request(echo_id_body(serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": {
                "id": "9f3308826b666c11df41693b17eddbb68aea9758be0f67fd5df81f6cf5c48984",
                "sequence": 5841158,
                "closeTime": "1765223032"
            }
        })))
        .create();

    let output = Command::new(BIN)
        .args([
            "check",
            "--allow-private-endpoints",
            "--url",
            &url,
            "--method",
            "getLatestLedger",
            "--runs",
            "2",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "Warn-only run must exit 0, got {:?}: {stdout}",
        output.status.code()
    );
    assert!(
        stdout.contains("WARN"),
        "human output must show the WARN status: {stdout}"
    );
    assert!(
        stdout.contains("1 warned"),
        "summary line must count the warning: {stdout}"
    );
}

#[test]
fn test_check_invalid_contract_rejected() {
    // A malformed --contract is a usage error (exit code 2) rejected
    // before any network request is made. The URL is unreachable on
    // purpose: the guard must fire before the client is even constructed.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--contract",
            "NOTACONTRACT",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "invalid --contract should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("contract"),
        "stderr should mention 'contract', got: {stderr}"
    );
}

#[test]
fn test_check_contract_bad_checksum_rejected() {
    // A 56-character C... value with a bad checksum is still invalid.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--contract",
            "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSD",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "bad-checksum --contract should exit with code 2"
    );
}

#[test]
fn test_check_contract_ttl_method_requires_contract() {
    // --method contractTtl without --contract is a usage error: the check
    // has nothing to check.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--method",
            "contractTtl",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "--method contractTtl without --contract should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--contract"),
        "stderr should mention '--contract', got: {stderr}"
    );
}

#[test]
fn test_check_valid_contract_not_rejected_with_code_2() {
    // A valid contract strkey (the native XLM Stellar Asset Contract)
    // must pass validation. The loopback URL refuses the connection
    // immediately, so the run fails with code 1 (failed checks) — never
    // code 2 — and no live endpoint is contacted.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--contract",
            "CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_ne!(
        output.status.code(),
        Some(2),
        "valid --contract must not exit with code 2"
    );
}

#[test]
fn test_check_min_retention_accepted() {
    // --min-retention is a plain u64 flag: a valid value must be
    // accepted (the loopback URL fails the run with code 1, never 2),
    // while a non-numeric value is a clap usage error (exit code 2).
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--min-retention",
            "100",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_ne!(
        output.status.code(),
        Some(2),
        "valid --min-retention must not exit with code 2"
    );

    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--min-retention",
            "not-a-number",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "non-numeric --min-retention should exit with code 2"
    );
}

#[test]
fn test_check_help_lists_min_retention() {
    let output = Command::new(BIN)
        .args(["check", "--help"])
        .output()
        .expect("failed to run check --help");
    assert!(output.status.success(), "check --help should succeed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--min-retention"),
        "check --help should list --min-retention, got: {stdout}"
    );
}

// ────────────────────────────
// Zero runs are a usage error
// ────────────────────────────

#[test]
fn test_check_runs_zero_rejected() {
    // Zero runs execute nothing and must be a usage error (exit 2),
    // rejected before any network request is made. The mock server
    // expects zero requests of either kind to prove that.
    let mut server = mockito::Server::new();
    let url = server.url();
    let post = server.mock("POST", "/").expect(0).create();
    let get = server.mock("GET", "/").expect(0).create();
    let output = Command::new(BIN)
        .args(["check", "--url", &url, "--runs", "0"])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(2),
        "--runs 0 should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("greater than 0"),
        "stderr should mention the bound, got: {stderr}"
    );
    post.assert();
    get.assert();
}

#[test]
fn test_batch_runs_zero_rejected() {
    // Same guard on the batch path: zero runs is a usage error (exit 2)
    // before any endpoint is contacted.
    let mut server = mockito::Server::new();
    let url = server.url();
    let post = server.mock("POST", "/").expect(0).create();
    let get = server.mock("GET", "/").expect(0).create();
    let path = write_endpoints_file("miyo_batch_cli_runs0.txt", &format!("{url}\n"));
    let output = Command::new(BIN)
        .args(["batch", "--file", path.to_str().unwrap(), "--runs", "0"])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "batch --runs 0 should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("greater than 0"),
        "stderr should mention the bound, got: {stderr}"
    );
    post.assert();
    get.assert();
}

// ────────────────────────────
// Batch rejects non-built-in methods
// ────────────────────────────

#[test]
fn test_batch_unknown_method_rejected() {
    // A non-built-in --method in batch must be a usage error (exit 2):
    // batch cannot probe arbitrary methods, so accepting one would
    // silently skip the probe and report the endpoint healthy. The
    // mock server expects zero requests to prove the rejection happens
    // before any network work.
    let mut server = mockito::Server::new();
    let url = server.url();
    let post = server.mock("POST", "/").expect(0).create();
    let get = server.mock("GET", "/").expect(0).create();
    let path = write_endpoints_file("miyo_batch_cli_badmethod.txt", &format!("{url}\n"));
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--method",
            "getNope",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "batch --method getNope should exit with code 2"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not a built-in method"),
        "stderr should name the problem, got: {stderr}"
    );
    assert!(
        stderr.contains("only by 'check'"),
        "stderr should point at the supported path, got: {stderr}"
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("healthy"),
        "no healthy verdict may be printed, got: {stdout}"
    );
    post.assert();
    get.assert();
}

// ────────────────────────────
// Batch accepts the httpConnectivity filter
// ────────────────────────────

#[test]
fn test_batch_method_http_connectivity_loopback_rejected() {
    // `httpConnectivity` is a built-in diagnostic check, so batch
    // accepts it as a filter — but the filter does not exempt the
    // endpoint from the guard: a loopback line is invalid (exit 2)
    // and neither the GET probe nor any POST runs.
    let mut server = mockito::Server::new();
    let url = server.url();
    let get = server.mock("GET", "/").with_status(200).expect(0).create();
    let post = server.mock("POST", "/").expect(0).create();
    let path = write_endpoints_file("miyo_batch_cli_httpconn.txt", &format!("{url}\n"));
    let output = Command::new(BIN)
        .args([
            "batch",
            "--file",
            path.to_str().unwrap(),
            "--method",
            "httpConnectivity",
        ])
        .output()
        .expect("failed to execute miyo-rpc batch");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        output.status.code(),
        Some(2),
        "batch --method httpConnectivity should exit 2 on a loopback endpoint, got {:?}: {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stdout)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("[INVALID]"),
        "endpoint should be marked INVALID, got: {stdout}"
    );
    assert!(
        stdout.contains("0 valid, 1 invalid"),
        "summary should count the rejection, got: {stdout}"
    );
    get.assert();
    post.assert();
}

// ────────────────────────────
// URL guard: opt-in and batch flags
// ────────────────────────────

#[test]
fn test_check_loopback_rejected_without_opt_in() {
    // Without --allow-private-endpoints a loopback URL fails validation
    // before any request: every check fails (exit 1, never 2) and the
    // report names the loopback rejection.
    let output = Command::new(BIN)
        .args([
            "check",
            "--url",
            "http://127.0.0.1:1",
            "--method",
            "getHealth",
        ])
        .output()
        .expect("failed to execute miyo-rpc check");
    assert_eq!(
        output.status.code(),
        Some(1),
        "rejected loopback should fail the checks with exit 1, got {:?}",
        output.status.code()
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("loopback"),
        "output should name the loopback rejection, got: {stdout}"
    );
}

#[test]
fn test_check_help_lists_allow_private_endpoints() {
    let output = Command::new(BIN)
        .args(["check", "--help"])
        .output()
        .expect("failed to run check --help");
    assert!(output.status.success(), "check --help should succeed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--allow-private-endpoints"),
        "check --help should list --allow-private-endpoints, got: {stdout}"
    );
}

#[test]
fn test_batch_help_lists_no_follow_redirects() {
    let output = Command::new(BIN)
        .args(["batch", "--help"])
        .output()
        .expect("failed to run batch --help");
    assert!(output.status.success(), "batch --help should succeed");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("--no-follow-redirects"),
        "batch --help should list --no-follow-redirects, got: {stdout}"
    );
}
