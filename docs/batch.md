# Batch Mode

← [Back to README](../README.md)

## Batch Mode

`miyo-rpc batch --file endpoints.txt` diagnoses many Stellar/Soroban RPC
endpoints in a single invocation and emits one aggregate report suitable for
automation.

- **File format** — one URL per line; blank lines and `#` comments are skipped;
  duplicate URLs are de-duplicated (first occurrence wins). At most 1000
  endpoints are read (constant `MAX_ENDPOINTS`). The file itself is capped
  at 1 MiB (constant `MAX_ENDPOINTS_FILE_BYTES`): a larger file is rejected
  with an error and exit code 2 before any content is read.
- **Concurrency** — up to `--concurrency` endpoints (default 8, clamped to
  `[1, 32]`) are diagnosed in parallel via a bounded `tokio::task::JoinSet`
  with a counting semaphore.
- **Method** — `--method <METHOD>` (e.g. `getHealth`) runs only that check
  per endpoint, exactly as `check --method`: the HTTP connectivity check
  always runs and every other check is skipped. See [Usage](usage.md) for
  the full `--method` semantics.
- **Runs** — `--runs <N>` (default 1) repeats all checks N times per
  endpoint and aggregates across runs, exactly as `check --runs`. Values
  above 10 are clamped to 10 with a warning on stderr.
- **Expected network** — `--expected-network <NETWORK>` (`testnet`,
  `mainnet`, or `futurenet`) validates each endpoint's `getNetwork`
  passphrase against the named network, exactly as `check
  --expected-network`: a mismatch — or a `getNetwork` answer without a
  `passphrase` field — is reported as FAIL for that endpoint.
- **Exit codes**
  | Code | Meaning |
  |------|---------|
  | 0    | all valid endpoints are healthy (every check passed). |
  | 1    | one or more valid endpoints had a failing check. |
  | 2    | no valid endpoints were diagnosed (file unreadable, empty, or all lines invalid). |
- **Reporting invalid input** — invalid lines are kept in the output with
  `valid: false` and an `error` reason; they are never silently dropped. Exit
  code 2 distinguishes input failure from diagnostic failures (exit code 1).
  An endpoint whose diagnostic task itself fails (panic, cancellation) is
  likewise never dropped: it stays in the output as a `valid` entry with no
  `report` and an `error` reason, counts as failed, and renders `[ERROR]`
  in human output — a missing report is a failure, never a pass.
- **Output formats** — `--output human` (default) prints a compact
  per-endpoint block (`<endpoint> [PASS|FAIL] <n> passed, <m> failed`,
  `[INVALID] <reason>` for bad lines, `[ERROR] <reason>` for a failed
  diagnostic task) followed by an aggregate `Summary:` line. `--output json` emits the aggregate JSON document below. Both
  formats sanitize URLs identically (credentials are `REDACTED`).
- **Timeout** — `--timeout-secs` (default 15, same as `check`) is a
  per-request timeout applied to every endpoint in the batch: each HTTP
  request (the connectivity probe and every method check) gets its own
  budget, so one slow endpoint fails its own checks with a timeout instead
  of stalling the whole batch. A value of 0 is rejected with exit code 2
  (a zero timeout would fail every check).
- **Redirects** — `--no-follow-redirects` is available on `batch` too:
  with the flag set, a 3xx response is reported as a redirect failure
  instead of being followed. Redirects otherwise follow the same
  same-host-only policy as `check` (see [Usage](usage.md)).
- **Endpoint guard** — every line is validated like a `check` endpoint
  before any request is made (see [Usage](usage.md)): the URL must be
  `http`/`https` and resolve to a global address. Loopback, private,
  link-local, and other non-global targets are invalid lines — there is
  **no private-endpoint opt-out in batch**, so a batch file can only
  diagnose publicly reachable endpoints. A line that fails validation is
  kept in the output with `valid: false` and the rejection reason.

**Human output** (`--output human`, default run — 13 checks per endpoint):

```
Miyo RPC Labs v0.7.0
Batch diagnosis: 2 endpoint(s)

  https://soroban-testnet.stellar.org [PASS] 13 passed, 0 failed
  ftp://bad [INVALID] 'ftp://bad': scheme must be http or https

Summary: 2 total, 1 valid, 1 invalid, 1 healthy, 0 failed (exit code 0)
```

(Verified live 2026-11-30. An invalid line does not change the exit code:
exit `0` here because the one valid endpoint is healthy; see the table
above.)

**JSON structure** (`--output json`, versioned with `schema_version`):

```json
{
  "schema_version": "1.0",
  "tool_version": "0.7.0",
  "runs": 1,
  "endpoints": [
    {
      "endpoint": "https://soroban-testnet.stellar.org",
      "valid": true,
      "report": { "schema_version": "1.0", "checks": [ ... ], "summary": { ... } }
    },
    {
      "endpoint": "ftp://bad",
      "valid": false,
      "error": "'ftp://bad': scheme must be http or https"
    }
  ],
  "summary": { "total": 2, "valid": 1, "invalid": 1, "healthy": 1, "failed": 0, "exit_code": 0 }
}
```

> Per-endpoint `report` mirrors the single-check `format_json` shape (it also
> carries its own `schema_version`). The top-level aggregate report is versioned
> by the same `schema_version: "1.0"` constant in `src/lib.rs`.
