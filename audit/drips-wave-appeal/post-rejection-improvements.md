# Post-Rejection Improvements — Miyo RPC Labs (Drips Wave appeal-readiness, Phase 2)

**Repo:** `Miyo-explore/miyo-rpc-labs`
**Base:** `main` @ `24f9f30e64b96c8784738ab1073208b93618b8a7` (Merge PR #67)
**Rejection date (split):** 12 Nov 2026
**Verification date:** 30 November 2026
**Companion file:** `baseline-audit.md` (Phase 1 — baseline + history + doc inconsistencies)

## Method

Each improvement below was validated against the actual implementation
(code read) and the merged-PR / GitHub API record — not against PR titles
or README claims alone. Where the code was read, the file and symbol are
named so the check can be repeated. Two mandated executions were blocked
in this session by an execution-risk check (see baseline audit, Method):
no local `cargo test --all-targets` run and no local
`scripts/malware-scan.sh` run were performed. Those two items are marked
**UNVERIFIED (execution blocked)** wherever they appear, with the static
evidence that stands in for them stated explicitly.

Headline: the post-rejection window (12–29 Nov 2026, 18 days) produced
**87 commits, 40 merged PRs, 8 releases (v0.2.0–v0.7.0)**, against a
pre-rejection baseline of 41 commits, 10 merged PRs, 1 release (v0.1.0).
The work is dominated by real capability (6 new method checks + a
retention check), a full audit-fix batch, and security CI — not by
version bumps: only 8 of the 40 post-rejection PRs are release chores.

## 1. Release cadence: v0.2.0 → v0.7.0 (8 releases in 11 days)

| Release | Date | Headline content |
|---|---|---|
| v0.2.0 | 19 Nov | `getEvents` check; `--user-agent`, `--max-response-bytes`, `--no-follow-redirects`, futurenet, `NO_COLOR`, batch human output |
| v0.3.0 | 25 Nov | `getLedgerEntries`, `getLedgers`, `getTransactions` checks; Nov endpoint report |
| v0.3.1 | 26 Nov | Correct Testnet passphrase (fix for #32, caught by the Nov endpoint report) |
| v0.4.0 | 26 Nov | `getFeeStats`, `getTransaction`, `simulateTransaction`, Warn tier, error taxonomy, Dec endpoint report |
| v0.5.0 | 26 Nov | `contractTtl` check |
| v0.6.0 | 27 Nov | `retentionWindow` check; CI health-gate README example |
| v0.6.1 | 29 Nov | Simulate-probe refresh, `simulation_error` shape, char-boundary error truncation |
| v0.7.0 | 29 Nov | Audit-fix batch F1–F6/F8–F18, diagnostics split, dependency hygiene, Dependabot |

v0.7.0 is verified as published on GitHub (2026-11-29T06:53:33Z) with 8
assets — 4 platform tarballs + 4 `.sha256` sidecars — produced by the
tag-triggered `release.yml` matrix. `Cargo.toml` version is `0.7.0`.
crates.io publication was **not** directly verified in this session
(mandate); the sibling Phase 6 file records 5 published versions and 18
total downloads from the crates.io API.

**Significance:** release-as-ready cadence with a real artifact pipeline
(checksummed multi-platform binaries on every tag) is what makes the CI
health-gate pattern usable at all — downstream workflows pin a release
and verify its checksum instead of compiling from source.

## 2. Stellar RPC diagnostics: 6 new method checks + retention

Pre-rejection the tool had 5 built-in method checks in the default run
(`getHealth`, `getNetwork`, `getLatestLedger`, `getVersionInfo`, plus
arbitrary probing). Post-rejection it has **12 in the default run + HTTP
connectivity = 13 entries**, and a 13th method (`contractTtl`) on demand.
Each addition below is a real module under `src/diagnostics/checks/`,
registered in `all_checks()` / `BUILTIN_METHODS` (`checks/mod.rs`), not a
docs-only claim:

| Check | PR | Evidence in code |
|---|---|---|
| `getEvents` | #28 | `checks/events.rs` — one page of 10, `startLedger` derived from `getLatestLedger` |
| `getLedgerEntries` | #29 | `checks/ledger_entries.rs` — fixed synthetic Account probe key (all-zero ed25519) |
| `getLedgers` | #29 | `checks/ledgers.rs` — one page of 2 headers |
| `getTransactions` | #30 | `checks/transactions.rs` — one page of 2, server-default `includeFailed` |
| `getFeeStats` | #43 | `checks/fee_stats.rs` — Soroban/classic inclusion-fee mode, p95, tx count |
| `getTransaction` | #43 | `checks/transactions.rs` (`GetTransactionCheck`) — first hash of the latest ledger; empty page Skips |
| `simulateTransaction` | #44 | `checks/simulate.rs` — replays an embedded real Testnet `InvokeHostFunction` probe; Skips off-Testnet with evidence; result-level `error` Fails (`simulation_error`, `src/error.rs:145,353`) |
| `contractTtl` | #50 | `checks/ttl.rs` — instance + code entry TTL via `getLedgerEntries`; Warn at/below `--ttl-threshold` (default 17,280), Fail at 0; SACs report `code_remaining_ledgers: null` by design |
| `retentionWindow` | #53 | `checks/retention.rs` — `latestLedger − oldestLedger`; `DEFAULT_MIN_RETENTION = LEDGERS_PER_DAY = 17_280`; Warn at/below threshold (inclusive), Fail at 0 retained, Skip when the window cannot be computed |

**Live demonstration (repo's own reports, not re-run here):**
`docs/ENDPOINT-REPORT-2026-12.md` (run 26 Nov, tool 0.3.1, 3 runs per
endpoint) — Testnet 12/12 pass (ledger 5933670 → 5933672, retention
window 120,960 ledgers, protocol 30), Futurenet 10/12 (2 Skip by design),
Mainnet 11/12 (1 Skip by design). The November report is what caught a
real bug: its Testnet `getNetwork` Fail was a stale expected passphrase,
fixed in v0.3.1 (#32, PR #39).

**Significance:** the tool went from "is the endpoint up and on the
right network" to a whole-endpoint capability profile — data freshness,
fee market, contract expiry, and history retention — which is the
difference between a ping wrapper and a diagnostic instrument. The
`contractTtl` check in particular is directly useful to Stellar
developers: it answers "how many ledgers until my contract's instance /
code entries expire" with a one-day warning default.

## 3. Ledger-progression monitoring (Warn tier) and error taxonomy

- **Warn tier (PR #45, issue #34).** `getLatestLedger` across `--runs N`
  (N ≥ 2) reports `Warn` ("possibly stale" / "inconsistent") instead of
  `Pass` when the ledger does not advance or is inconsistent
  (`analyze_ledger_health`, `src/diagnostics/report.rs`). Warn never
  changes the exit code; aggregation precedence is
  Fail > Warn > Skip > Pass. The docs are explicit that back-to-back
  runs inside one ~5 s ledger interval can Warn on a healthy endpoint —
  an honest limitation, stated in `docs/checks.md`.
- **Provider error taxonomy (PR #46, issue #35).** Every failed check
  carries an `error_shape` in `details`, table-driven on the error code
  (`classify_error_shape`, `src/error.rs`). HTTP 429 is `rate_limited`
  with the server's `Retry-After` surfaced; HTML error pages, `-32601` /
  `-32602` / `-32603`, oversized and non-JSON responses are all
  distinguished. The CLI does not retry — also stated, not silently
  implied.

**Significance (reliability / DX):** a health gate that only says
"fail" cannot be triaged; the Warn tier plus `error_shape` turns a red
CI job into a diagnosable provider failure with a quoted failure mode.

## 4. Audit-fix batch F1–F6, F8–F18 (v0.6.1 + v0.7.0)

An external-style audit produced findings F1–F18; v0.7.0 closes all but
F7 (see §8). Verification grades: **read** = the fixing code was read in
this audit; **CI-green** = the merged PR's CI passed on HEAD but the
fixing lines were not individually re-read here.

| Finding | Fix (PR) | Grade |
|---|---|---|
| F1/F2 panic + simulate probe | Error bodies truncated on char boundaries; simulate probe refreshed; `simulation_error` shape added (#55, v0.6.1) | CI-green (`simulation_error` read in `src/error.rs`) |
| F3 expired contracts fail | `contractTtl` / `retentionWindow` Fail at 0 remaining/retained, with `error_message` (#58) | CI-green (behavior described in `checks/ttl.rs`, `checks/retention.rs` docs + `docs/checks.md`) |
| F4 missing passphrase fails | `passphrase` required in `getNetwork` (`required_field: Some("passphrase")`, `checks/mod.rs`); defense-in-depth Fail in `enforce_network_identity` (#58) | **Read** |
| F5 batch file size cap | Batch input cap in `batch.rs` (#59) | CI-green (`MAX_ENDPOINTS = 1000` read; byte cap per CHANGELOG, not re-read line-by-line) |
| F6 diagnostics split | `diagnostics.rs` split into domain modules `checks/`, `report.rs`, `types.rs`, `xdr.rs`, `helpers.rs` (#57) | **Read** (`src/diagnostics.rs` is now a 47-line re-export shim; `checks/mod.rs` read in full) |
| F8/F10–F14 report quality | Failures carry `http_status` + accumulated duration (`fail_result_with_duration`, `helpers.rs:56`); missing `latestLedger` Skips instead of silent fallback; `--method` filter applied in the client-build error path (12 Skip + 1 Fail) (#60) | **Read** (helpers + error-shape plumbing) |
| F9 timeout 0 rejected | `--timeout-secs 0` exits 2; `--runs` > 10 warns when clamped (#58) | **Read** (`src/cli.rs`: "Must be greater than 0") |
| F15/F16 batch task errors | `JoinError` becomes a valid entry, never silently dropped; `compute_summary` counts a missing report as failed; human output renders `[ERROR]` (#59) | **Read** (`JoinError` path in `src/batch.rs:277`) |
| F17 changelog correction | Mainnet was not… (v0.6.1 CHANGELOG correction) (#56) | CI-green |
| F18 dependency hygiene | reqwest 0.12.28 → **0.13.5** (#65, verified in `Cargo.lock`), clap 4.6.7 → **4.6.10**, url 2.5.8 → 2.5.9 (#61, verified in `Cargo.lock`), unused `once_cell` direct dependency dropped (#62 — `Cargo.toml` has no `once_cell`; it remains only as a transitive dep in `Cargo.lock`), Dependabot monthly Cargo updates (#63, `.github/dependabot.yml`) | **Read** |

**Significance (reliability / maintainability):** the batch converts
silent wrong answers into loud ones — a missing passphrase no longer
passes, an expired contract no longer warns, a dropped batch task no
longer vanishes, a malformed retention response no longer falls back to
a guessed ledger. The F6 split is what makes the next check a
small self-contained file instead of another hunk in a monolith.

## 5. Multi-endpoint comparison (`--compare`) and JSON reporting

- `--compare <URL>` (`src/cli.rs:90`; `compare_with` /
  `compare_network_identity` / `compare_ledger_state`,
  `src/diagnostics/report.rs:283,547,584`): compares the primary
  endpoint's `getNetwork` passport and `getLatestLedger` sequence/hash
  against a second endpoint; divergences are appended as `evidence`
  (informational; exit code unchanged). The compare endpoint reuses the
  same client settings. **Read-verified present.**
- JSON reporting: `--output json` emits a versioned report
  (`schema_version: "1.0"`, `src/lib.rs:44`, first key of every JSON
  report; additive fields do not bump it per the CHANGELOG versioning
  policy). Batch JSON aggregates per-endpoint reports with the same
  schema version. Exit codes 0/1/2 are stable and documented.
- Human output: `NO_COLOR` + non-TTY color gating (PR #26), batch
  `--output human` (PR #25), per-endpoint timeouts in batch (PR #25).

**Significance (DX / ecosystem):** `--compare` is the cross-provider
equivalence primitive — two providers' ledgers side by side in one
invocation — and the versioned JSON schema is what lets CI gate on the
output without brittle parsing.

## 6. The 4evergent integration (live, verified)

`.github/workflows/rpc-health.yml` in `naninu123/4evergent` (2,052 bytes,
via GitHub API): daily 03:00 UTC + manual dispatch, downloads the pinned
`miyo-rpc` release binary, verifies its `.sha256` sidecar, runs
`miyo-rpc check --url https://soroban-testnet.stellar.org --runs 3
--expected-network testnet`. Latest run **46255989050, success,
2026-11-29T11:11:18Z**; three prior daily runs also success (28/27/26
Nov). The identical workflow exists in `SaboLabs/soroban-devkit` (latest
run 46255515510, success, 29 Nov 11:05 UTC). **VERIFIED via GitHub API
(file contents + run history).**

Honest caveat, stated in both audit files: both workflows pin
`MIYO_RPC_VERSION: "0.4.0"`, so they exercise the v0.4.0 check set, not
the v0.5.0–v0.7.0 additions — and both repos are same-author, so this is
real daily CI usage, not independent third-party adoption. The
integration's value as evidence is that the tool's own release +
checksum + health-gate pattern survives daily unattended use, not that
strangers have adopted it.

## 7. Malware-detection CI (PR #67) — read in full, run blocked

### What was added

- `.github/workflows/malware-scan.yml` (26 lines): one job, every push
  and PR, `bash scripts/malware-scan.sh`, `contents: read`.
- `scripts/malware-scan.sh` (240 lines, **read in full**): rules R1–R8
  against the two obfuscated-JS dropper families flagged by the Drips
  Wave bot on `soroban-devkit` PRs #614/#615 (Seeyerh) and the 24 Nov
  wave (#620/#630, #631/#633, #634–#638, #581):
  - R1 file hash matches one of 4 verified dropper blobs (git blob SHA-1)
  - R2 ≥ 5 distinct `_0x<hex>` identifiers in one file
  - R3 a line longer than 2,000 chars
  - R4 ≥ 80 spaces or ≥ 8 tabs mid-line followed by code
  - R5 JS string-array decoder idiom (`decodeURIComponent` + `fromCharCode`)
  - R6 `package.json` lifecycle hook or `build.rs` shelling out / downloading
  - R7 filename exactly `init` or `postcss.configs.mjs`
  - R8 encoded token ≥ 1,000 chars in a script-like file (Rust excluded;
    the simulate probe envelope is a legitimate ~700-char base64 XDR blob)
- `scripts/malware-scan-allowlist.txt`: **empty** — "the scanner passes
  on this tree with no exceptions". Stale entries warn but do not fail.
- `docs/malware-scan.md` (61 lines): rule table, known-bad blob hashes,
  how to read a failure ("do not check the branch out locally"), and
  explicit limits ("a tripwire, not a proof of cleanliness"; full-diff
  review remains primary; `.gitignore` tampering deliberately not
  implemented).
- The scanner skips itself and the allowlist (both contain literal
  pattern strings) and scans the whole tree, not just the diff.

### Fixture analysis — static derivation, run UNVERIFIED

`~/workspace/malware-fixtures/` (7 files) was read file by file. The
actual scanner run against the fixtures **was not executed** in this
session (execution-risk block) and is marked **UNVERIFIED**; the table
below is the expected outcome derived from the scanner's rules plus
measured file properties (sha1, longest line, `_0x` counts — all
read-only measurements, not executions):

| Fixture | Size | Measured properties | Expected scanner result |
|---|---|---|---|
| `init` | 3,310 B, 16 lines | sha1 `d1f66c3b…` (matches none of the 4 known-bad blobs); longest line 2,516 chars; 7 distinct `_0x` ids; 80+-space run + `decodeURIComponent`/`fromCharCode` present | **FAIL — hits R2, R3, R4, R5, R7, R8** (6 hits; R1 negative, as designed — it is synthetic, not a verified blob) |
| `postcss.configs.mjs` | 3,345 B, 9 lines | sha1 `38e931cd…` (no R1 match); longest line 3,016 chars; 6 distinct `_0x` ids; 8+-tab run + decoder idiom present | **FAIL — hits R2, R3, R4, R5, R7, R8** (6 hits) |
| `build.rs` | 144 B | `Command::new("curl")` | **FAIL — R6** (1 hit) |
| `package.json` | 124 B | `"postinstall": "node setup.js"` | **FAIL — R6** (1 hit) |
| `clean.js` | 195 B | 0 `_0x` ids; no decoder idiom; 8-char base64 token | **CLEAN** (negative control) |
| `clean.rs` | 747 B | 0 `_0x` ids; longest line 626 chars; `.rs` excluded from R8 | **CLEAN** (negative control; probe-envelope-like blob) |
| `knownbad.txt` | 61 B | sha1 `6d55bd40…` (no R1 match) | **CLEAN** — placeholder text only; it does not contain a verified dropper blob, so R1 must *not* fire |

Positive hits expected: 4 of 7 files (14 rule hits total). Negative
controls expected clean: 3 of 7. What remains to be done by someone with
go-ahead to execute: run `bash scripts/malware-scan.sh` on the repo tree
(expect exit 0, CLEAN) and `bash scripts/malware-scan.sh
~/workspace/malware-fixtures` (expect exit 1 with the hits above), and
record the verbatim output.

Independent corroboration that the job passes on this tree: GitHub API
check-runs on HEAD `24f9f30` show **`Malware scan: completed / success`**,
as do the other four CI jobs (Format, Clippy, Test, Release notes
extraction).

### Why this matters beyond this repo

The scanner is a direct response to a real incident class in the same
program: verified obfuscated JS payloads with build-script triggers
arrived as contributor PRs in the author's other Drips Wave repos. A
Rust CLI repo has no `package.json` and no `build.rs` today, so the
tripwire's value is as a standing control — any future JS file, lifecycle
hook, or build script that matches the known dropper shape fails CI
before human review. Its documented limits are part of the evidence, not
a footnote: it cannot catch a differently-obfuscated payload.

**Significance (security):** the highest-leverage post-rejection change
for a Drips appeal. It converts "we review diffs" (which demonstrably
missed a payload once, per the program's own history) into "CI fails the
build on the known shape, and the rule set is public and testable".

## 8. What is NOT done — the honest remainder

- **F7 — shared run context — is open.** No `F7` string exists in the
  repo outside the sibling Phase 6 file; `CHANGELOG.md` §0.7.0 addresses
  F1–F6 and F8–F18. The code confirms it: `RpcCheck::run` takes only
  `&RpcClient` (`src/diagnostics/types.rs`); `getEvents`, `getLedgers`,
  `getTransactions`/`getTransaction`, `retentionWindow`, and
  `contractTtl` each re-resolve `getLatestLedger` independently, so one
  run can straddle a ledger close and observe different latest ledgers
  across checks. The sibling file proposes it as the next milestone with
  a definition of done. The appeal must not claim all audit findings
  closed.
- **Test execution in this session: UNVERIFIED.** Static annotation
  count is exactly 298 (88 unit + 33 CLI + 177 integration), matching
  the sibling file's recorded `cargo test --all-targets` run on this
  base commit (298 passed, 0 failed). The count is verified; the run
  itself was not re-executed here.
- **Scanner execution: UNVERIFIED.** See §7. The CI job is green on
  HEAD, which is independent evidence the job passes on this tree, but
  the fixture positive/negative expectations above are static
  derivations, not observed runs.
- **crates.io: not directly verified here.** See baseline audit §2.
- **Integrations pin v0.4.0** (§6) and are same-author (§6, baseline
  audit §9). No external contributors (0, verified — baseline audit §10).

## 9. Significance summary

| Dimension | Post-rejection evidence |
|---|---|
| Security | Malware-scan CI (R1–R8, whole-tree, empty allowlist, green on HEAD); `simulation_error` shape; URL sanitization kept through the F-batch; no secrets/keys in the tool's surface; release artifacts checksummed |
| Reliability | 0-retained / 0-remaining now Fail instead of Warn/pass; missing passphrase Fails; timeout 0 rejected; batch task errors surfaced, never dropped; missing `latestLedger` Skips instead of silent fallback; Warn tier for stale ledgers; `error_shape` taxonomy |
| Developer experience | 13 checks in one invocation; `--compare`; versioned JSON schema + stable exit codes; CI health-gate example in README; `NO_COLOR`, human batch output, per-endpoint timeouts; two public endpoint reports with reproducible commands |
| Maintainability | F6 diagnostics split (one module per check family); table-driven error classification; Dependabot monthly updates; deps bumped (reqwest 0.13.5, clap 4.6.10); release-notes extraction tested in CI |
| Stellar ecosystem usefulness | Whole-endpoint capability profile across testnet/mainnet/futurenet; `contractTtl` (instance + code expiry, 1-day default warn); `retentionWindow`; `simulateTransaction` replay; fee stats; live daily CI consumers in two repos (4evergent, soroban-devkit) with 4 consecutive green days each; 18 crates.io downloads (sibling record) |

## Sources

- Repo files read: `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `README.md`,
  `ROADMAP.md`, `docs/checks.md`, `docs/malware-scan.md`,
  `docs/ENDPOINT-REPORT-2026-12.md`, `src/cli.rs`, `src/lib.rs`,
  `src/error.rs`, `src/batch.rs`, `src/diagnostics.rs`,
  `src/diagnostics/types.rs`, `src/diagnostics/report.rs`,
  `src/diagnostics/checks/mod.rs`, `src/diagnostics/checks/retention.rs`,
  `src/diagnostics/checks/ttl.rs`, `src/diagnostics/checks/simulate.rs`,
  `src/diagnostics/helpers.rs`, `scripts/malware-scan.sh`,
  `scripts/malware-scan-allowlist.txt`,
  `.github/workflows/ci.yml`, `.github/workflows/malware-scan.yml`,
  `.github/workflows/release.yml`, `.github/dependabot.yml`,
  `audit/drips-wave-appeal/ecosystem-relevance.md` (sibling Phase 6 file,
  cited only for its recorded test run and crates.io API read).
- GitHub API reads, 30 Nov 2026: repo, releases + v0.7.0 assets,
  check-runs on `24f9f30`, PRs (state=all), issues (state=all),
  contributors, `naninu123/4evergent` + `SaboLabs/soroban-devkit`
  workflow files and workflow runs.
- Read-only measurements: test-annotation counts, fixture sha1 / line
  lengths / `_0x` counts, `simulate.rs` max line (761 chars).
