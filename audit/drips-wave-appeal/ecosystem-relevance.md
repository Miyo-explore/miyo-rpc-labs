# Stellar Ecosystem Relevance — Miyo RPC Labs

**Scope:** Drips Wave appeal-readiness, Phase 6 (ecosystem relevance).
**Repo:** `Miyo-explore/miyo-rpc-labs`, base `main` @ `24f9f30`
(Merge PR #67, malware-scan CI).
**Tool version assessed:** `miyo-rpc` **0.7.0** (`Cargo.toml`, `CHANGELOG.md`).
**Verification date:** 30 November 2026 (all live numbers below were read
that day from the GitHub API, the crates.io API, and the competitors' public
docs sites; nothing in this file is a partnership, endorsement, or claim of
production adoption beyond what the cited evidence shows).
**Local verification:** `cargo test --all-targets` on the base commit —
**298 tests passed, 0 failed** (88 unit + 33 CLI + 177 integration).

Every capability claim below is grounded in a named file in this repo.
Competitor claims are grounded only in those projects' public documentation
as retrieved on 30 November 2026; where a comparison could not be checked,
this file says so instead of guessing. No competitor was installed or run.

---

## 1. What problem does the project solve?

When a Stellar/Soroban application breaks against a specific RPC provider,
the root cause is ambiguous and hard to reproduce: is the endpoint down,
rate-limiting, on the wrong network, missing a method, serving a stale
ledger, keeping too little history, or about to let a contract expire?
Developers otherwise resort to `curl` plus manual JSON parsing, which is
error-prone, non-deterministic, and does not sanitize credentials embedded
in URLs (`ROADMAP.md` §2).

`miyo-rpc` answers that question with one read-only invocation that
produces a structured, reproducible report and a non-zero exit code for
every category of failure, so the same command doubles as a CI health gate
(`ROADMAP.md` §1, §3; `README.md`). The default `check` run exercises
**13 checks** (12 method checks plus the HTTP connectivity probe; a 14th,
`contractTtl`, runs only when `--contract` is given) — `src/diagnostics/checks/mod.rs`
(`all_checks`, `all_checks_with_options`, `BUILTIN_METHODS`).

| Capability | What it proves | Evidence in repo |
|---|---|---|
| HTTP connectivity | The endpoint is reachable; plain-`GET` 405 still counts as reachable | `src/diagnostics/checks/connectivity.rs`; `docs/checks.md` |
| Health (`getHealth`) | Node health status and ledger window bounds | `src/diagnostics/checks/simple.rs`; `docs/checks.md` |
| Network identity (`getNetwork`) | Passphrase + protocol version; `--expected-network` downgrades a mismatch to Fail | `src/network.rs` (known passphrases for testnet / mainnet / futurenet); `src/diagnostics/report.rs` (`enforce_network_identity`) |
| Ledger progression (`getLatestLedger`, `--runs N`) | Latest sequence/hash/close time; across ≥ 2 runs a stagnant ledger Warns "possibly stale", an inconsistent one Warns "inconsistent" | `src/diagnostics/report.rs` (`analyze_ledger_health`); `docs/checks.md` |
| Version (`getVersionInfo`) | RPC server + Captive Core versions | `src/diagnostics/checks/simple.rs` |
| Events / ledgers / transactions (`getEvents`, `getLedgers`, `getTransactions`, `getTransaction`) | The endpoint serves real recent data, one page each, anchored at the latest ledger | `src/diagnostics/checks/events.rs`, `ledgers.rs`, `transactions.rs` |
| Fee stats (`getFeeStats`) | Soroban/classic inclusion-fee mode, p95, transaction count | `src/diagnostics/checks/fee_stats.rs` |
| Contract TTL (`contractTtl`, `--contract <C...>`) | Remaining ledgers until a contract's instance and code entries expire; Warn at/below `--ttl-threshold` (default 17280 ≈ 1 day), Fail at 0 | `src/diagnostics/checks/ttl.rs`; `src/diagnostics/xdr.rs` (ledger-key builders) |
| Retention (`retentionWindow`) | Retained-ledger window (latest − oldest); Warn at/below `--min-retention` (default 17280), Fail at 0 retained | `src/diagnostics/checks/retention.rs` |
| Simulation replay (`simulateTransaction`) | Replays an embedded real Testnet `InvokeHostFunction` probe; Skips on non-Testnet networks with evidence | `src/diagnostics/checks/simulate.rs` |
| Arbitrary probing (`--method` + `--params` / `--params-file`) | Any non-built-in JSON-RPC method can be probed, including methods the tool has no dedicated check for | `src/diagnostics/checks/arbitrary.rs`; `docs/methods.md` |
| Batch + compare | Many endpoints from a file (`miyo-rpc batch`); `--compare <URL>` appends cross-endpoint divergence evidence | `src/batch.rs`; `docs/batch.md`; `src/diagnostics/report.rs` |

### Demonstrated on live public endpoints

`docs/ENDPOINT-REPORT-2026-12.md` (run 26 Nov 2026, `miyo-rpc 0.3.1`,
3 runs per endpoint, 15 s timeout) exercised the same checks against the
public endpoints verified from the official Stellar docs that day:

- **Testnet** (`https://soroban-testnet.stellar.org`) — **12/12 pass**,
  latest ledger 5933670 → 5933672 across runs (healthy), retention window
  120960 ledgers, protocol 30.
- **Futurenet** (`https://rpc-futurenet.stellar.org`) — **10/12 pass,
  2 Skip** (empty latest ledger, so `getTransaction` had no hash to fetch;
  `simulateTransaction` Skips by design off Testnet), protocol 30.
- **Mainnet** (`https://mainnet.sorobanrpc.com`) — **11/12 pass, 1 Skip**
  (`simulateTransaction`, by design), latest ledger 65681194 → 65681198,
  retention ~120959 ledgers, protocol 30 (up from 29 in the November
  report). The report also records the fee-stat values observed
  (e.g. Testnet Soroban inclusion-fee mode 100, p95 200, 523 transactions).

The November report (`docs/ENDPOINT-REPORT-2026-11.md`) is what caught a
real bug in this tool: its Testnet `getNetwork` Fail was a stale expected
passphrase in `src/network.rs`, fixed in v0.3.1 (#32). The reports are
reproducible — each lists the exact commands — and their scope note is
explicit: no transaction was submitted and no account data was written.

---

## 2. Who benefits from it?

Concrete users, concrete uses — not vague praise:

- **Soroban dApp developers** — before deploying or debugging a contract,
  run `miyo-rpc check --url <RPC> --expected-network testnet` and learn in
  seconds whether the endpoint is down, on the wrong network, missing a
  method (`-32601`), or serving a stale ledger, instead of debugging
  application code against a broken provider. The `--contract` TTL check
  tells a contract owner how many ledgers remain before the instance/code
  entries expire, with a one-day default warning threshold.
- **RPC operators / DevOps / SRE** — the JSON report (`--output json`,
  `schema_version: "1.0"`, `src/output.rs`, `src/lib.rs`) plus exit codes
  (`0` = all pass, `1` = any Fail, `2` = usage/output error,
  `src/main.rs`) make the tool a scriptable health gate. `miyo-rpc batch`
  checks a whole provider list from one file with bounded concurrency
  (default 8, clamped to [1, 32], `src/batch.rs`).
- **CI pipelines** — the two live integrations in §7 are exactly this
  pattern: a scheduled workflow downloads a pinned release binary, verifies
  its sha256 sidecar, and fails the run (without blocking PRs) when the
  public Testnet endpoint the repo depends on goes unhealthy.
- **Protocol integrators / compatibility reporters** — `--compare` shows
  ledger divergence between two endpoints in one invocation, and every
  failed check carries an `error_shape` plus `evidence` text
  (`docs/checks.md`), so a bug filed against a provider can quote the exact
  failure mode instead of "it doesn't work".

---

## 3. Why is it useful to Stellar developers?

- **Read-only by design.** There is no `sendTransaction` call path in the
  tool: `src/` contains no transaction-submission code (the string appears
  only in a comment in `src/diagnostics/checks/simulate.rs` stating that
  simulation never submits, and in a test in `src/diagnostics/tests.rs`
  that rejects it as an arbitrary-method name). The CLI takes no wallet,
  key, or secret — only an endpoint URL — and `ROADMAP.md` §3 lists "not a
  transaction sender, wallet, or account inspector" as an explicit
  non-goal. The simulation probe replays an already-applied Testnet
  transaction; simulation ignores signatures and sequence numbers, so
  replay is valid and submits nothing (`docs/checks.md`, `docs/ENDPOINT-REPORT-2026-12.md`
  note 6). A developer can point it at a production Mainnet endpoint
  without any risk of moving funds or mutating state.
- **Multi-network.** `--expected-network` validates against the known
  passphrases for `testnet`, `mainnet`, and `futurenet` (`src/network.rs`),
  so a misconfigured endpoint fails immediately instead of silently
  diagnosing the wrong network. The December endpoint report covers all
  three networks in one run.
- **Machine-readable for CI.** JSON output with a versioned schema
  (`schema_version: "1.0"`, additive changes do not bump it;
  `CHANGELOG.md` versioning policy), deterministic exit codes, and
  `--runs` latency statistics (min/avg/max per check) that describe the
  observed distribution — explicitly not a sustained benchmark
  (`docs/checks.md`).
- **A real error taxonomy, not a boolean.** Failures are classified twice:
  a coarse `IssueCategory` (`Transport`, `HttpError`, `RateLimited`,
  `MalformedResponse`, `JsonRpcError`, `UnsupportedMethod`,
  `SimulationError`, `MissingField`, `Other` — `src/diagnostics/types.rs`)
  and a finer `error_shape` in each failed check's `details`
  (`rate_limited`, `html_error_page`, `method_not_found`,
  `invalid_params`, `non_json_response`, `oversized_response`,
  `simulation_error`, `timeout`, … — `src/error.rs`,
  `classify_error_shape`, table in `docs/checks.md`). HTTP 429 is
  distinguished from other 4xx errors and the server's `Retry-After` is
  surfaced; the CLI does not retry on its own.
- **Safe defaults with escape hatches.** 15 s timeout, 1 run, `--runs`
  clamped to [1, 10], `--max-response-bytes` cap (default 10 MiB),
  `--no-follow-redirects`, `--user-agent` override, URL sanitization that
  redacts userinfo and secret-looking query parameters from all output
  (`src/output.rs`, `src/cli.rs`). `NO_COLOR` and non-TTY color gating keep
  piped/CI output clean.
- **Deterministic, offline test suite.** All 298 tests run with zero
  network access (mockito mocks; `CONTRIBUTING.md` forbids live-endpoint
  tests in the default suite), so a contributor can verify a change
  without a Stellar account or endpoint access.

---

## 4. What makes it different from existing RPC diagnostic tools?

Method: each tool below was compared only against what its own public
documentation states, as retrieved on 30 November 2026. No competitor was
installed, run, or benchmarked, and no feature is claimed for a competitor
beyond what its docs say. The baseline alternative — `curl` + manual JSON
parsing — is what `ROADMAP.md` §2 names as the status quo this project
replaces.

| Tool (public docs, 30 Nov 2026) | What it actually is | Overlap with miyo-rpc | What miyo-rpc does that it does not (per its docs) |
|---|---|---|---|
| **stellar-event-sync** — TypeScript library + docs site (stellar-event-sync.vercel.app) | Crash-consistent `getEvents` ingestion: typed RPC ingestion, event-ID dedup, atomic SQLite checkpoints, restart recovery, retention-gap detection | A read-only diagnostics CLI that checks RPC health against an existing local checkpoint (`/docs/diagnostics`); JSON output; exit codes | miyo-rpc diagnoses the *endpoint itself* across 13 checks (health, network identity, ledger progression, fee stats, TTL, retention, simulation) with no local state, no SQLite store, and no checkpoint to exist first. stellar-event-sync's diagnostics presuppose a checkpoint file; its job is durable ingestion, not endpoint capability profiling. |
| **soroban-diagnose** — TypeScript CLI / MCP / library by kaankacar (github.com/kaankacar/soroban-diagnose, via glama.ai mirror of its README) | Deterministic failure diagnosis for *one failed transaction*: tx hash, `simulateTransaction` response, or raw XDR → ranked causes with on-chain evidence and a fix; resolves `Error(Contract, #N)` via the deployed wasm's `contractspecv0` | Reads public chain state over RPC; `simulateTransaction` involvement; TTL/trustline/balance state lookups as part of diagnosis | miyo-rpc answers the prior question — "is this endpoint healthy at all?" — as a whole-endpoint, 13-check capability profile with network-identity validation, ledger-progression Warns, retention window, batch mode, and `--compare`. It does not diagnose a single failed transaction and does not resolve contract error codes from wasm specs; that depth is soroban-diagnose's, not this project's. |
| **sgp (soroban-governance-parser)** — Rust CLI in the Stellar Governance Guardians suite (stellar-governance-guardians.github.io) | Governance decoding: `ScVal` → JSON, `contractspecv0` extraction, published risk-rule classification, `sgp simulate` for validated envelopes; its CLI touches RPC via `getHealth`, `getEvents`, `simulateTransaction` | RPC reads (`getHealth`, `getEvents`, `simulateTransaction`); a `ttl` command exists in its CLI reference | sgp's purpose is reading *governance* (proposals, votes, tallies, risk rules) — endpoint health is incidental to that job. miyo-rpc's purpose is endpoint health itself: 13 checks, multi-network identity validation, retention, fee stats, batch/compare, and a CI-oriented JSON schema. |
| **evergreen** — contract TTL scanner (evergreen-stellar.pages.dev/docs/cli/scan/, help text generated from its own CLI source) | `evergreen scan <contract-id>…` reads instance/Wasm (+ supplied data keys) and reports remaining TTL, cost estimates (`--cost`), and storage advice (`--optimize`); `evergreen extend` is a write path (testnet-only writes) | Contract TTL is the direct overlap: same 17280-ledger (~1 day) default threshold, inclusive boundary, JSON output, CI-oriented exit codes, passphrase check against the chosen network | miyo-rpc's `contractTtl` is one check inside a whole-endpoint diagnostic (13 checks + batch + compare + error taxonomy). Evergreen goes deeper on TTL alone — multi-contract scans that reveal shared-code blast radius, per-data-key scope, rent-cost estimates — and it *can* extend entries (a write). miyo-rpc is read-only, single-contract, and has no cost estimation or extension. |
| **Manual `curl` / Stellar CLI** | Ad-hoc probing | None claimed — no dedicated endpoint-health command was verified in the sources consulted for this file | miyo-rpc replaces one-off probing with a repeatable, versioned, exit-coded report. This file does **not** claim the Stellar/Soroban CLIs lack any health feature; that was not verified and is not asserted. |

**Honest summary of the differentiation.** No competitor above is a
general-purpose, whole-endpoint RPC diagnostic CLI: stellar-event-sync
diagnoses against a checkpoint for an ingestion pipeline; soroban-diagnose
diagnoses one failed transaction; sgp decodes governance; evergreen scans
contract TTL (deeply) and can extend it. miyo-rpc's distinct combination is
the breadth of one invocation — connectivity, health, network identity,
ledger progression, version, events/ledgers/transactions, fee stats,
retention, contract TTL, and simulation replay — plus batch/compare and a
versioned JSON schema with exit codes, in a single dependency-light Rust
binary (9 direct dependencies, `Cargo.toml`) with checksummed multi-platform
release artifacts. Its limits are stated in the same breath: it does not do
per-transaction root-cause diagnosis, governance decoding, durable event
ingestion, TTL cost estimation, multi-contract shared-code analysis, or any
write operation.

---

## 5. What can external contributors build?

The codebase is deliberately structured for extension; the extension points
are real modules, not aspirations. (`CONTRIBUTING.md` sets the gates:
`cargo fmt --check`, `cargo clippy --all-targets --all-features -- -D warnings`,
`cargo test --all-targets`; `good first issue` + `complexity:*` labels exist
for scoping. The test suite is mockito-based and offline, so new checks can
be tested without a live endpoint.)

| Extension point | Where | How a contributor uses it |
|---|---|---|
| **A new check** | `src/diagnostics/types.rs` (`RpcCheck` trait: `name()` + async `run(&RpcClient) -> CheckResult`); one module per check family in `src/diagnostics/checks/` (e.g. `fee_stats.rs`, `retention.rs`, `ttl.rs`); register in `all_checks_with_options` / `BUILTIN_METHODS` in `src/diagnostics/checks/mod.rs` | Implement the trait, add the module, add one line to the registry. The F6 split (`CHANGELOG.md` 0.7.0) exists precisely so a new check is a small, self-contained file. |
| **A new output format** | `src/output.rs` (`format_human` / `format_json`, `JsonReport` with `schema_version`); `src/cli.rs` (`OutputFormat` enum: `human` / `json`) | Add a variant and a formatter; the schema-version policy (`CHANGELOG.md`) says additive fields do not bump `schema_version`, so a new format can ship without breaking existing consumers. |
| **New networks / endpoints** | `src/network.rs` (`KNOWN_NETWORKS` passphrase table, `network_passphrase`); `src/batch.rs` (endpoint file parsing, concurrency) | Add a `(name, passphrase)` pair; batch mode already handles arbitrary endpoint lists from a file (1 MiB cap, duplicates removed, capped at 1000). |
| **New error classification** | `src/error.rs` (`classify_error_shape`, table-driven on error code) and `src/diagnostics/types.rs` (`IssueCategory`) | Add a shape/category and its tests; the `error_shape` table in `docs/checks.md` is the user-facing contract to update alongside. |
| **New integrations** | The two live `rpc-health.yml` workflows (§7) are the template: pinned binary + sha256 sidecar + scheduled run | Copy the pattern into any repo that depends on a Stellar RPC endpoint; no code change in this repo is needed. |
| **Docs / endpoint reports** | `docs/ENDPOINT-REPORT-2026-11.md`, `docs/ENDPOINT-REPORT-2026-12.md` | Re-run the documented commands against current endpoints and add a dated report; the December report is the precedent. |

What contributors cannot (and should not) build here is also explicit:
`ROADMAP.md` §3 rules out a transaction sender, wallet, load tester, proxy,
or cache — a PR adding `sendTransaction` support would be out of scope by
design, not a missing feature.

---

## 6. What is the next meaningful development milestone?

### Shared run context (audit F7) — one coherent snapshot per run

**Answer in one sentence:** the next milestone should be a shared run
context so that every check in a single run observes the same latest ledger
and network identity, instead of each check re-resolving them independently.

**Why this one, and why now.** It is the strongest ecosystem case among
the repo's real gaps because it is a *correctness* gap in the tool's core
promise — a coherent, reproducible endpoint report — and it compounds with
every feature already shipped:

- **Verified absent in v0.7.0.** The string `F7` appears nowhere in the
  repo, and `CHANGELOG.md` §0.7.0 addresses audit findings F1–F6 and
  F8–F18 with no F7 entry — F7 is the one finding the release did not
  close. The code confirms it: `RpcCheck::run` takes only `&RpcClient`
  (`src/diagnostics/types.rs`) — there is no context parameter — and the
  dependent checks each call `getLatestLedger` themselves:
  `getEvents` (`src/diagnostics/checks/events.rs`), `getLedgers`
  (`ledgers.rs`), `getTransactions`/`getTransaction`
  (`transactions.rs`), `retentionWindow` (`retention.rs`),
  `contractTtl` (`ttl.rs`). That is at least five independent
  `getLatestLedger` round-trips per run, plus the standalone
  `getLatestLedger` check itself.
- **The consequence is observable.** Stellar ledgers close roughly every
  5 seconds and the tool's runs execute back-to-back (`docs/checks.md`),
  so checks inside one run can straddle a ledger close and observe
  different latest ledgers. `getEvents` could then be anchored at ledger
  N while `retentionWindow` is judged against ledger N+1, and the
  `--compare` divergence evidence in `src/diagnostics/report.rs` inherits
  the same incoherence. The December endpoint report's own note 4 already
  concedes the adjacent sampling artifact (back-to-back runs inside one
  ledger interval read as "possibly stale"). A shared context — resolve
  `getLatestLedger` (and `getNetwork`) once per run, pass the snapshot to
  every check — removes a real source of non-reproducibility from the
  reports CI gates on, and reduces per-run RPC calls as a side effect.
- **It is the precondition for the other candidates, not a competitor to
  them.** Cross-provider equivalence, multi-contract TTL scanning, and any
  future "compare N endpoints" work all need a coherent per-run snapshot
  first; building them on per-check re-resolution would bake the same
  incoherence in deeper. It is also small and testable: change the
  `RpcCheck` signature (or thread a context struct through
  `run_all_with_config`), keep the mockito suite offline, and add
  regression tests asserting one `getLatestLedger` call per run.
- **Why not the alternatives.** `ROADMAP.md` §8 lists M1–M6 complete and
  its only "next" item is gathering user feedback — there is no competing
  milestone with a stronger ecosystem case in the repo's own planning.
  Performance benchmarking and sustained load testing are explicit
  non-goals (`ROADMAP.md` §3; `docs/checks.md`), so they are not
  candidates. A multi-contract TTL scan would be valuable but is a
  depth improvement to one check; shared context fixes the coherence of
  all thirteen.

**Definition of done (proposed):** a `RunContext` (latest ledger sequence +
hash, network passphrase, resolved once per run) passed to every check;
dependent checks no longer call `getLatestLedger`/`getNetwork` themselves;
a test asserting exactly one such resolution per run; the December endpoint
report re-run to confirm identical verdicts with fewer RPC calls.

---

## 7. Adoption — verified live, stated honestly

No partnership, endorsement, or production adoption is claimed. The
adoption reality, verified live on 30 November 2026:

| Signal | Value (verified 30 Nov 2026) | Source |
|---|---|---|
| GitHub stars / forks / watchers | **0 / 0 / 0** | GitHub API, `repos/Miyo-explore/miyo-rpc-labs` |
| External contributors | **0** — sole contributor is `naninu123` | GitHub API, `repos/Miyo-explore/miyo-rpc-labs/contributors` |
| crates.io downloads | **18 total, 18 recent** (crate created 26 Nov 2026; v0.7.0: 4 downloads; 5 versions published) | crates.io API (`/api/v1/crates/miyo-rpc`) |
| Releases | v0.1.0–v0.7.0 shipped via tag-triggered `release.yml` with `.tar.gz` + `.sha256` per platform (Linux, macOS Intel/ARM, Windows) | `ROADMAP.md` Milestones 5–6; `CHANGELOG.md` |
| **4evergent integration — VERIFIED** | `.github/workflows/rpc-health.yml` exists; pinned `MIYO_RPC_VERSION: "0.4.0"`, sha256 sidecar verified in-workflow, daily 03:00 UTC + manual dispatch, Testnet `https://soroban-testnet.stellar.org`, `--runs 3 --expected-network testnet` | File contents via GitHub API; workflow listed `active` |
| 4evergent successful runs | **Latest run 46255989050, `success`, 29 Nov 2026 11:11 UTC**; prior successes 46137931111 (28 Nov), 45991400408 (27 Nov), 45813625602 (26 Nov) | GitHub API, `repos/naninu123/4evergent/actions/workflows/rpc-health.yml/runs` |
| **soroban-devkit integration — VERIFIED** | `.github/workflows/rpc-health.yml` exists; same pin (`0.4.0`), same sha256 verification, same schedule and endpoint | File contents via GitHub API |
| soroban-devkit successful runs | **Latest run 46255515510, `success`, 29 Nov 2026 11:05 UTC**; prior successes 46137600599 (28 Nov), 45990839426 (27 Nov), 45890590814 (26 Nov) | GitHub API, `repos/SaboLabs/soroban-devkit/actions/workflows/rpc-health.yml/runs` |
| README "Used by" | Lists 4evergent only, with a link to its workflow | `README.md` §"Used by" |

Two caveats, stated plainly: both integrations pin **v0.4.0**, not the
current v0.7.0 — the workflows verify their pinned binary's checksum, so
they are safe, but they do not exercise the newer checks (`getFeeStats`,
`getTransaction`, `simulateTransaction`, `contractTtl`,
`retentionWindow`); and both integrations live in repos maintained by the
same author (`naninu123` / SaboLabs), so they are real daily CI usage, not
independent third-party adoption. The honest position is: the tool is
early-stage (README "Status" says so), has two live daily CI consumers
with four consecutive days of green runs each, and zero stars, zero
external contributors, and 18 crates.io downloads. That is the baseline
this appeal is asking Drips to help grow — not a success story being
oversold.

---

## Sources

- Repo files cited inline: `Cargo.toml`, `CHANGELOG.md`, `README.md`,
  `ROADMAP.md`, `CONTRIBUTING.md`, `docs/checks.md`, `docs/batch.md`,
  `docs/methods.md`, `docs/ENDPOINT-REPORT-2026-11.md`,
  `docs/ENDPOINT-REPORT-2026-12.md`, `src/cli.rs`, `src/main.rs`,
  `src/network.rs`, `src/error.rs`, `src/output.rs`, `src/lib.rs`,
  `src/batch.rs`, `src/diagnostics.rs`, `src/diagnostics/types.rs`,
  `src/diagnostics/report.rs`, `src/diagnostics/checks/*.rs`,
  `src/diagnostics/xdr.rs`, `.github/workflows/ci.yml`.
- Live API reads, 30 Nov 2026: GitHub API (repo, contributors, workflow
  files, workflow runs for `naninu123/4evergent` and
  `SaboLabs/soroban-devkit`); crates.io API (`/api/v1/crates/miyo-rpc`).
- Competitor public docs, retrieved 30 Nov 2026:
  stellar-event-sync docs (`stellar-event-sync.vercel.app/docs/diagnostics`,
  `/docs/introduction`); soroban-diagnose README via glama.ai
  (`glama.ai/mcp/servers/kaankacar/soroban-diagnose`); Stellar Governance
  Guardians docs (`stellar-governance-guardians.github.io/soroban-governance-parser/print.html`);
  evergreen scan docs (`evergreen-stellar.pages.dev/docs/cli/scan/`,
  generated from its CLI `--help` output).
