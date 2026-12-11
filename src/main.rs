//! Entry point for the `miyo-rpc` binary.

use clap::Parser;
use miyo_rpc::{BatchArgs, CheckArgs, Cli, DiagnosticReport, OutputFormat, RpcClientConfig};
use std::io::Read;
use std::process::ExitCode;
use std::time::Duration;

/// Maximum accepted size for `--params-file` (1 MiB).
///
/// The size is checked via `metadata` *before* the file is opened, so an
/// oversized file is rejected without buffering it into memory. The read is
/// additionally capped (`take`) as defense in depth against a file that grows
/// between the metadata check and the read.
const MAX_PARAMS_FILE_BYTES: u64 = 1024 * 1024;

fn main() -> ExitCode {
    let cli = Cli::parse();

    match cli.command {
        miyo_rpc::Commands::Check(args) => run_check(args),
        miyo_rpc::Commands::Batch(args) => run_batch(args),
    }
}

/// Read a `--params-file` with an explicit size cap.
///
/// Rejects unreadable paths, non-regular files (directories, etc.), and files
/// larger than [`MAX_PARAMS_FILE_BYTES`] — the size is checked via `metadata`
/// before any content is read. A capped read (`take`) backs this up in case the
/// file grew after the metadata check.
fn read_params_file(path: &str) -> Result<String, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("cannot read params file '{path}': {e}"))?;
    if !meta.is_file() {
        return Err(format!("params file '{path}' is not a regular file"));
    }
    if meta.len() > MAX_PARAMS_FILE_BYTES {
        return Err(format!(
            "params file '{path}' is too large: {} bytes (max {MAX_PARAMS_FILE_BYTES} bytes)",
            meta.len()
        ));
    }
    let file =
        std::fs::File::open(path).map_err(|e| format!("cannot read params file '{path}': {e}"))?;
    let mut buf = String::new();
    let mut limited = file.take(MAX_PARAMS_FILE_BYTES + 1);
    limited
        .read_to_string(&mut buf)
        .map_err(|e| format!("cannot read params file '{path}': {e}"))?;
    if buf.len() as u64 > MAX_PARAMS_FILE_BYTES {
        return Err(format!(
            "params file '{path}' is too large (max {MAX_PARAMS_FILE_BYTES} bytes)"
        ));
    }
    Ok(buf)
}

/// Parse `--params` / `--params-file` into a JSON-RPC `params` value.
///
/// Accepts a JSON object, array, or null (null maps to `None`). Malformed JSON,
/// a scalar shape, an unreadable/oversized file, or an empty method name is a
/// usage error: prints a clear message and exits 2 **before** any network
/// request is made.
fn parse_params(args: &CheckArgs) -> Option<serde_json::Value> {
    let raw = if let Some(p) = &args.params {
        Some(p.clone())
    } else if let Some(f) = &args.params_file {
        match read_params_file(f) {
            Ok(s) => Some(s),
            Err(msg) => {
                eprintln!("error: {msg}");
                std::process::exit(2);
            }
        }
    } else {
        None
    };

    let text = raw?;

    match miyo_rpc::validate_params(&text) {
        Ok(v) => v,
        Err(msg) => {
            eprintln!("error: {msg}");
            std::process::exit(2);
        }
    }
}

fn run_check(args: CheckArgs) -> ExitCode {
    // Reject an empty/whitespace --method before doing any network work.
    if let Some(m) = &args.method {
        if m.trim().is_empty() {
            eprintln!("error: --method must not be empty");
            return ExitCode::from(2);
        }
    }

    // Reject --runs 0 before doing any network work: zero runs would
    // execute nothing and report success, so it is a usage error like
    // the other bounds (--timeout-secs 0 is rejected the same way).
    if args.runs == 0 {
        eprintln!("error: --runs must be greater than 0");
        return ExitCode::from(2);
    }

    // Validate --max-response-bytes before doing any network work.
    if let Some(max) = args.max_response_bytes {
        if max == 0 {
            eprintln!("error: --max-response-bytes must be greater than 0");
            return ExitCode::from(2);
        }
    }

    // Validate --timeout-secs before doing any network work: a zero
    // timeout fails every check with "request timed out after 0ns",
    // so it is a usage error like the other bounds (audit F9).
    if args.timeout_secs == 0 {
        eprintln!("error: --timeout-secs must be greater than 0");
        return ExitCode::from(2);
    }

    // Validate --expected-network before doing any network work.
    if let Some(net) = &args.expected_network {
        if miyo_rpc::network_passphrase(net).is_none() {
            eprintln!(
                "error: unknown network '{net}'. Valid values: {}.",
                miyo_rpc::known_networks().join(", ")
            );
            return ExitCode::from(2);
        }
    }

    // Validate --contract before doing any network work: it must be a
    // well-formed contract strkey (C..., 56 chars, valid checksum).
    let contract_id = match &args.contract {
        Some(c) => match miyo_rpc::decode_contract_id(c) {
            Ok(id) => Some(id),
            Err(msg) => {
                eprintln!("error: --contract is not a valid contract ID: {msg}");
                return ExitCode::from(2);
            }
        },
        None => None,
    };
    if args.method.as_deref() == Some("contractTtl") && contract_id.is_none() {
        eprintln!("error: --contract is required when --method is contractTtl");
        return ExitCode::from(2);
    }

    // Validate params up-front (exit 2 on bad input) before any request.
    let params = parse_params(&args);
    let params_given = args.params.is_some() || args.params_file.is_some();

    // A single arbitrary-method probe does not run the built-in checks, so
    // network-identity / cross-endpoint options have nothing to act on.
    let arbitrary = args
        .method
        .as_deref()
        .map(|m| !miyo_rpc::is_builtin_method(m))
        .unwrap_or(false);
    if arbitrary {
        if args.expected_network.is_some() {
            eprintln!(
                "warning: --expected-network has no effect on a single arbitrary-method probe; not applied."
            );
        }
        if args.compare.is_some() {
            eprintln!(
                "warning: --compare has no effect on a single arbitrary-method probe; not applied."
            );
        }
        if args.contract.is_some() || args.ttl_threshold.is_some() || args.min_retention.is_some() {
            eprintln!(
                "warning: --contract/--ttl-threshold/--min-retention have no effect on a single arbitrary-method probe; not applied."
            );
        }
    } else if params_given {
        eprintln!(
            "warning: --params/--params-file is ignored: --method does not name an arbitrary method (built-in checks take no params)."
        );
    }

    // We need a tokio runtime for async HTTP calls.
    let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
    let timeout = Duration::from_secs(args.timeout_secs);
    // Runs above 10 are clamped with a warning on stderr instead of
    // happening silently; zero was already rejected above.
    if args.runs > 10 {
        eprintln!(
            "warning: --runs {} exceeds the maximum of 10; clamped to 10.",
            args.runs
        );
    }
    let runs = std::cmp::min(args.runs, 10) as usize;

    // Build the client config from the CLI flags. Defaults are preserved
    // exactly when --user-agent / --max-response-bytes / --no-follow-redirects
    // / --allow-private-endpoints are absent.
    let mut client_config = RpcClientConfig::new(timeout);
    if let Some(ua) = &args.user_agent {
        client_config = client_config.with_user_agent(ua.clone());
    }
    if let Some(max) = args.max_response_bytes {
        client_config = client_config.with_max_response_bytes(max);
    }
    if args.no_follow_redirects {
        client_config = client_config.with_follow_redirects(false);
    }
    if args.allow_private_endpoints {
        client_config = client_config.with_allow_private(true);
    }

    let ttl = contract_id.map(|id| miyo_rpc::TtlCheckConfig {
        contract_id: id,
        threshold: args
            .ttl_threshold
            .unwrap_or(miyo_rpc::DEFAULT_TTL_THRESHOLD),
    });
    if ttl.is_none() && args.ttl_threshold.is_some() {
        eprintln!("warning: --ttl-threshold has no effect without --contract; not applied.");
    }

    let report = if arbitrary {
        let method = args.method.as_deref().expect("arbitrary implies --method");
        rt.block_on(async {
            DiagnosticReport::run_arbitrary_probe_with_config(
                &args.url,
                client_config,
                method,
                params,
                runs,
            )
            .await
        })
    } else {
        let mut report = rt.block_on(async {
            DiagnosticReport::run_all_with_config_and_contract(
                &args.url,
                client_config.clone(),
                args.method.as_deref(),
                runs,
                ttl,
                args.min_retention,
            )
            .await
        });
        report.enforce_expected_network(args.expected_network.as_deref());

        if let Some(compare_url) = &args.compare {
            let compare_report = rt.block_on(async {
                DiagnosticReport::run_all_with_config_and_contract(
                    compare_url,
                    client_config.clone(),
                    None,
                    runs,
                    ttl,
                    args.min_retention,
                )
                .await
            });
            report.compare_with(&compare_report);
        }
        report
    };

    match args.output {
        OutputFormat::Human => {
            print!("{}", miyo_rpc::output::format_human(&report));
        }
        OutputFormat::Json => match miyo_rpc::output::format_json(&report) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("Failed to serialize report to JSON: {}", e);
                return ExitCode::from(2);
            }
        },
    }

    if report.summary.failed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn run_batch(args: BatchArgs) -> ExitCode {
    // Reject --runs 0 before doing any network work: zero runs would
    // execute nothing and report success, so it is a usage error like
    // the other bounds.
    if args.runs == 0 {
        eprintln!("error: --runs must be greater than 0");
        return ExitCode::from(2);
    }

    // A non-built-in --method names an arbitrary probe, which only
    // `check` supports: in batch it would only filter the checks,
    // silently skipping the requested probe and reporting the endpoint
    // healthy. Reject it as a usage error before any network request
    // is made. `httpConnectivity` is accepted: it is a built-in
    // diagnostic check, not a JSON-RPC method, and filtering to it
    // runs the connectivity probe for every endpoint.
    if let Some(method) = &args.method {
        if method != "httpConnectivity" && !miyo_rpc::is_builtin_method(method) {
            eprintln!(
                "error: --method '{method}' is not a built-in method. Arbitrary-method probing is supported only by 'check', not by 'batch'."
            );
            return ExitCode::from(2);
        }
    }

    // Validate --timeout-secs before doing any network work: a zero
    // timeout fails every check, so it is a usage error like the other
    // bounds (same guard as `run_check`).
    if args.timeout_secs == 0 {
        eprintln!("error: --timeout-secs must be greater than 0");
        return ExitCode::from(2);
    }

    // Runs above 10 are clamped with a warning on stderr instead of
    // happening silently (same warning as `run_check`); zero was
    // already rejected above.
    if args.runs > 10 {
        eprintln!(
            "warning: --runs {} exceeds the maximum of 10; clamped to 10.",
            args.runs
        );
    }

    // Read the endpoints file up front so a file error (missing,
    // oversized) is reported as a clear error with exit 2
    // instead of silently producing an empty report.
    if let Err(e) = miyo_rpc::parse_endpoints_file(&args.file) {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }

    let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
    let report = rt.block_on(async { miyo_rpc::run_batch(&args).await });
    match args.output {
        OutputFormat::Human => print!("{}", miyo_rpc::format_batch_human(&report)),
        OutputFormat::Json => match miyo_rpc::format_batch_json(&report) {
            Ok(s) => println!("{}", s),
            Err(e) => {
                eprintln!("Failed to serialize batch report to JSON: {}", e);
                return ExitCode::from(2);
            }
        },
    }
    ExitCode::from(report.summary.exit_code)
}
