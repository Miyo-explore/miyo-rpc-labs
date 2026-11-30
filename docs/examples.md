# Examples

← [Back to README](../README.md)

## Examples

All output below is excerpted from live runs of `miyo-rpc 0.7.0` against
`https://soroban-testnet.stellar.org` on 2026-11-30. Ledger sequences,
hashes, latencies, and close times vary from run to run; the shapes,
field names, and summary lines are what to rely on.

### Human-readable output (single run)

```text
Miyo RPC Labs v0.7.0
Endpoint: https://soroban-testnet.stellar.org

  PASS httpConnectivity  (1101ms)
    endpoint_reachable: true
    http_status: 405
    evidence: Issued HTTP GET to https://soroban-testnet.stellar.org with timeout 15s and User-Agent 'miyo-rpc/0.7.0'.

  PASS getHealth  (860ms)
    description: "Node health status and ledger window bounds."
    http_status: 200
    latestLedger: 5999013
    latestLedgerCloseTime: "1796018710"
    ledgerRetentionWindow: 120960
    oldestLedger: 5878054
    oldestLedgerCloseTime: "1795413912"
    status: "healthy"
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getHealth' and no params.

  PASS getNetwork  (51ms)
    description: "Network passphrase and protocol version."
    friendbotUrl: "https://friendbot.stellar.org/"
    http_status: 200
    passphrase: "Test SDF Network ; September 2015"
    protocolVersion: 30
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getNetwork' and no params.

  PASS getLatestLedger  (58ms)
    closeTime: "1796018710"
    description: "Latest known ledger sequence, hash, and close time."
    http_status: 200
    id: "0a4920b145316d391a2d66b80c47dd60f80199696e448d4d0d3e74e704781493"
    protocolVersion: 30
    sequence: 5999013
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getLatestLedger' and no params. Ledger sequence 5999013, hash 0a4920b1: self-run freshness inconclusive — use --runs > 1.

  PASS getVersionInfo  (50ms)
    buildTimestamp: "2026-11-11T20:15:56"
    captiveCoreVersion: "stellar-core 30.0.0 (0e49751aa9ddf892302cca02cea7f3f5d97df9f1)"
    commitHash: "6b6ec60c8bde5a93984b6290065d3882d384b25d"
    description: "RPC server version and Captive Core version."
    http_status: 200
    protocolVersion: 30
    version: "30.0.1-6b6ec60c8bde5a93984b6290065d3882d384b25d"
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getVersionInfo' and no params.

  PASS getEvents  (109ms)
    description: "Contract events in the latest ledger (one page, no filters)."
    events_returned: 10
    has_cursor: true
    http_status: 200
    latest_ledger: 5999013
    oldest_ledger: 5878054
    start_ledger: 5999013
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getEvents' and params {startLedger: 5999013, pagination: {limit: 10}} (startLedger resolved from getLatestLedger; no filters).

  PASS getLedgerEntries  (54ms)
    description: "Ledger entries for a fixed probe key (read-only)."
    entries_returned: 1
    http_status: 200
    latest_ledger: 5999013
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getLedgerEntries' and params {keys: [<probe LedgerKey>]} (fixed synthetic all-zero Account key; no account is assumed to exist).

  PASS getLedgers  (111ms)
    description: "Ledger headers starting at the latest ledger (one page)."
    has_cursor: true
    http_status: 200
    latest_ledger: 5999013
    ledgers_returned: 1
    oldest_ledger: 5878054
    start_ledger: 5999013
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getLedgers' and params {startLedger: 5999013, pagination: {limit: 2}} (startLedger resolved from getLatestLedger).

  PASS retentionWindow  (106ms)
    description: "Ledger retention window (latest minus oldest retained ledger)."
    http_status: 200
    latest_ledger: 5999013
    min_retention: 17280
    oldest_ledger: 5878054
    retained_days_approx: 7.0
    retained_ledgers: 120959
    evidence: Checked retention window: getLatestLedger (latest 5999013), getLedgers starting at 5999013 (oldestLedger 5878054, latestLedger 5999013): 120959 ledgers retained (~7 days); threshold 17280 ledgers.

  PASS getTransactions  (106ms)
    description: "Transactions in the latest ledger (one page)."
    has_cursor: true
    http_status: 200
    latest_ledger: 5999013
    oldest_ledger: 5878054
    start_ledger: 5999013
    transactions_returned: 2
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getTransactions' and params {startLedger: 5999013, pagination: {limit: 2}} (startLedger resolved from getLatestLedger).

  PASS getFeeStats  (63ms)
    description: "Fee statistics for recent ledgers (inclusion fee percentiles)."
    http_status: 200
    inclusion_fee_mode: 100
    inclusion_fee_p95: 100
    latest_ledger: 5999013
    soroban_inclusion_fee_mode: 100
    soroban_inclusion_fee_p95: 200
    soroban_inclusion_fee_transaction_count: 502
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getFeeStats' and no params.

  PASS getTransaction  (163ms)
    description: "Single transaction by hash (first transaction in the latest ledger)."
    has_envelope_xdr: true
    has_result_meta_xdr: true
    has_result_xdr: true
    http_status: 200
    ledger: 5999013
    status: "SUCCESS"
    tx_hash: "9198875c7d39c1bce7f2826e7d68485f420dc00d80e7deea33b85469eaa5ea6c"
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getTransaction' and params {hash: 9198875c7d39c1bce7f2826e7d68485f420dc00d80e7deea33b85469eaa5ea6c} (hash taken from the first transaction in the latest ledger, 5999013).

  PASS simulateTransaction  (120ms)
    description: "Simulated a real InvokeHostFunction transaction (Testnet probe, replayed)."
    http_status: 200
    latest_ledger: 5999013
    min_resource_fee: 8724
    results_count: 1
    tx_hash: "305ac69b7e3dfd6cbdfc1545ae65482b2a9ea89270ca27c9bcf508a93c4ac16e"
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'simulateTransaction' and the embedded Testnet probe transaction (hash 305ac69b7e3dfd6cbdfc1545ae65482b2a9ea89270ca27c9bcf508a93c4ac16e, replayed — simulation ignores signatures and sequence numbers).

Summary: 13 passed, 0 failed, 0 warned, 0 skipped (13 ran)
```

### Human-readable output (repeated runs)

With `--runs 3`, each check carries latency statistics
(`latency_min_ms` / `latency_avg_ms` / `latency_max_ms`, all integers,
plus `run_count`), and the report ends with a `Runs: N total` line.
Excerpt from a live `--runs 3` run on 2026-11-30 (same endpoint; only
the first two checks shown, the other eleven follow the same shape):

```text
Miyo RPC Labs v0.7.0
Endpoint: https://soroban-testnet.stellar.org

  PASS httpConnectivity  (895ms)
    endpoint_reachable: true
    http_status: 405
    latency_avg_ms: 895
    latency_max_ms: 1272
    latency_min_ms: 633
    run_count: 3
    evidence: Issued HTTP GET to https://soroban-testnet.stellar.org with timeout 15s and User-Agent 'miyo-rpc/0.7.0'.

  PASS getHealth  (234ms)
    description: "Node health status and ledger window bounds."
    http_status: 200
    latency_avg_ms: 234
    latency_max_ms: 600
    latency_min_ms: 45
    latestLedger: 5999245
    latestLedgerCloseTime: "1796019870"
    ledgerRetentionWindow: 120960
    oldestLedger: 5878286
    oldestLedgerCloseTime: "1795415072"
    run_count: 3
    status: "healthy"
    evidence: Sent JSON-RPC 2.0 POST to https://soroban-testnet.stellar.org with method 'getHealth' and no params.

  ...

Runs: 3 total
Summary: 13 passed, 0 failed, 0 warned, 0 skipped (13 ran)
```

### JSON output

All ten `CheckResult` fields are always present in JSON output. Optional
fields that are not applicable are serialized as `null` (the JSON formatter
does **not** use `skip_serializing_if`), so a `Pass` check still carries an
`evidence` string and `null` `error` / `error_message`. The `error` field
holds the JSON encoding of the `IssueCategory` enum — a snake_case string
that itself contains double quotes, so in raw JSON it appears as e.g.
`"error": "\"other\""`. The possible values are `transport`,
`http_error`, `rate_limited`, `malformed_response`, `json_rpc_error`,
`unsupported_method`, `simulation_error`, `missing_field`, and `other`.

The first key of every JSON report is `schema_version` (currently `"1.0"`). It is
bumped (major) only when the JSON shape changes non-backwards-compatibly (a
field removed, renamed, or its type changed). **Additive** additions — new
fields or new keys within `details` / `checks` — never bump it. Consumers MUST
read `schema_version` and MUST ignore fields they do not recognize.

```json
{
  "schema_version": "1.0",
  "tool_version": "0.7.0",
  "endpoint": "https://soroban-testnet.stellar.org",
  "runs": 1,
  "checks": [
    {
      "name": "httpConnectivity",
      "status": "pass",
      "timestamp": "2026-11-30T06:04:55.925894798+00:00",
      "duration_ms": 1005,
      "http_status": 405,
      "endpoint": "https://soroban-testnet.stellar.org",
      "details": {
        "endpoint_reachable": true,
        "http_status": 405
      },
      "error": null,
      "error_message": null,
      "evidence": "Issued HTTP GET to https://soroban-testnet.stellar.org with timeout 15s and User-Agent 'miyo-rpc/0.7.0'."
    },
    {
      "name": "getHealth",
      "status": "fail",
      "timestamp": "2026-11-30T06:05:14.077972085+00:00",
      "duration_ms": null,
      "http_status": null,
      "endpoint": "ftp://bad",
      "details": {
        "error_shape": "configuration_error"
      },
      "error": "\"other\"",
      "error_message": "invalid endpoint URL: unsupported URL scheme 'ftp'; only http and https are supported",
      "evidence": "Build RpcClient for ftp://bad."
    }
  ],
  "summary": {
    "ran": 13,
    "passed": 13,
    "failed": 0,
    "warned": 0,
    "skipped": 0,
    "total_runs": 1
  }
}
```

> **Note:** This example is abbreviated. The first check is from the live
> Testnet run above; the second is from a run against an invalid URL
> (`ftp://bad`), which fails every check at client-build time. The real
> report contains thirteen `checks` entries (`httpConnectivity` plus the
> twelve built-in method checks). `summary` reflects all thirteen: `ran`
> counts checks that executed (`passed` + `failed` + `warned`), `skipped`
> counts checks not performed, `warned` counts `Warn` results, and
> `total_runs` equals the top-level `runs` value. A check that fails
> without an HTTP response (like the one above) carries `duration_ms`
> and `http_status` as `null` and `error_shape` in `details`.

### URL sanitization

Every URL that appears in output is sanitized before printing. The following
are redacted with the literal `REDACTED`:

- Any **userinfo** component (e.g. `https://user:password@host/...` becomes
  `https://REDACTED:REDACTED@host/...`).
- Any **query parameter** whose key (case-insensitive, or any `_`/`-`/`.`
  -separated part of the key) matches a sensitive
  pattern, including `key`, `token`, `secret`, `password`, `pass`, `auth`,
  `authorization`, `apikey`, `api_key`, `secret_key`, `access_token`, `refresh_token`,
  `private_key`, and `bearer`.

Example:

```text
Input:  https://user:s3cret@rpc.example.com/rpc?api_key=abc123&chain=testnet
Output: https://REDACTED:REDACTED@rpc.example.com/rpc?api_key=REDACTED&chain=testnet
```

**Never** publish credentials, API keys, or secret-bearing URLs. The
sanitization is a safety net, not a security control — treat any endpoint URL
as sensitive.
