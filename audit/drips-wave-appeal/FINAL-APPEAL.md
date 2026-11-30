# Final Appeal Package — Miyo RPC Labs (Drips Wave)

**Repository:** `Miyo-explore/miyo-rpc-labs`
— https://github.com/Miyo-explore/miyo-rpc-labs
**Previous rejection:** 12 November 2026
**Appeal eligibility date:** 26 November 2026 (two-week waiting period completed)
**Package verified against:** `main` @ `9ee6f1a9740415f6d1a40bea5d95b97cb7218c3b`
(Merge PR #83, 30 November 2026)
**Package prepared:** 30 November 2026
**Companion evidence:** `baseline-audit.md` (Phase 1),
`post-rejection-improvements.md` (Phase 2), `ecosystem-relevance.md`
(Phase 6) — same directory. Where a number below differs from a figure in
`baseline-audit.md`, the figure here is the newer one: the baseline was
written at `24f9f30`, before PRs #78–#81 merged and before issues #68–#77
were created (its §1 "0 open issues" was a snapshot taken before those
issues existed).

---

## 1. Repository identity and current state

| Field | Value | Verified |
|---|---|---|
| Default branch | `main` | GitHub API, 30 Nov 2026 |
| HEAD at final verification | `9ee6f1a9740415f6d1a40bea5d95b97cb7218c3b` (Merge PR #83) | `git log`, 30 Nov 2026 |
| Latest release | **v0.7.0**, published 2026-11-29T06:53:33Z, 8 assets (4 platform tarballs + 4 `.sha256` sidecars) | GitHub API, 30 Nov 2026 |
| Crate | `miyo-rpc` 0.7.0 on crates.io, 5 versions published, 18 total downloads | crates.io API, 30 Nov 2026 |
| License | Apache-2.0 | GitHub API |
| Stars / forks / watchers | 0 / 0 / 0 | GitHub API, 30 Nov 2026 |
| Open issues | 10 (#68–#77) | GitHub API, 30 Nov 2026 |
| Open pull requests | 0 | GitHub API, 30 Nov 2026 |
| Contributors | 1 (`naninu123`); 0 external contributors | GitHub API, 30 Nov 2026 |

The appeal file itself was added by PR #82 (merge commit
`d4fd0e0`, 30 November 2026) and its counts were corrected by PR #83
(merge commit `9ee6f1a`, 30 November 2026). Both merges are docs-only —
no code, test, or release change — so every technical number in this
package stays valid. The counts below are stated at the final HEAD
`9ee6f1a`. At the original packaging base `5f679f2` (Merge PR #81) they
were lower, and they moved by the appeal PRs themselves: commits since
rejection 96 at the base, 98 after PR #82 (its branch commit plus its
merge commit), 100 at the final HEAD after PR #83 (same +2); merged PRs
since rejection 44 at the base, 45 after PR #82, 46 at the final HEAD;
54 merged PRs in total repo history at the base, 55 after PR #82, 56 at
the final HEAD. Counting method (reproducible): commits =
`git rev-list --count db27c50..HEAD`, where `db27c50` is the last commit
on `main` before the rejection (3 Nov 2026; the repository was idle
4–12 Nov, so the SHA range and a date filter `git log
--since=2026-11-12` give the same result); merged PRs =
`gh search prs is:pr is:merged merged:>=2026-11-13` (46) and total
merged = `gh pr list --state merged` (56).

## 2. What changed since the rejection (12 Nov → 30 Nov 2026)

In the 18 days since rejection the repository shipped **100 commits** and
**46 merged pull requests** (56 merged PRs in total repo history) —
counts at the final HEAD `9ee6f1a`; at the original packaging base
`5f679f2` they were 96 commits, 44 merged PRs, and 54 total, and the
appeal PRs #82 and #83 themselves added the remaining 4 commits and 2
merged PRs, see §1 — against
a pre-rejection baseline of 41 commits, 10 merged PRs, and 1 release
(v0.1.0). Eight releases followed the rejection: v0.2.0 → v0.7.0.

Substantive improvements, each verified against the implementation (not
PR titles alone) in `post-rejection-improvements.md`:

- **Stellar RPC diagnostics grew from 5 to 13 built-in method checks**
  in the default run (12 method checks + HTTP connectivity probe; a 14th,
  `contractTtl`, runs on demand with `--contract`). New: `getEvents`,
  `getLedgerEntries`, `getLedgers`, `getTransactions`, `getFeeStats`,
  `getTransaction`, `simulateTransaction` (replays a real Testnet
  `InvokeHostFunction` probe), `contractTtl` (contract instance + code
  expiry, 1-day default warning), `retentionWindow` (retained-ledger
  window). Each is a self-contained module under
  `src/diagnostics/checks/`, registered in `all_checks()` /
  `BUILTIN_METHODS`.
- **Ledger-progression monitoring (Warn tier) and a provider error
  taxonomy.** A stagnant or inconsistent ledger across `--runs N` Warns
  instead of silently passing; every failed check carries an
  `error_shape` (19 shapes, e.g. `rate_limited`, `simulation_error`,
  `missing_field`) so a red CI job is diagnosable, not just red.
- **Audit-fix batch F1–F6, F8–F18 (v0.6.1 + v0.7.0).** A crash-level
  panic on non-ASCII error bodies was fixed and regression-tested; the
  simulate probe was refreshed; expired contracts now Fail instead of
  Warn; a missing network passphrase now Fails instead of passing;
  `--timeout-secs 0` is rejected; batch task errors are surfaced, never
  dropped; the 3,996-line `diagnostics.rs` was split into domain modules
  (largest file now 807 lines, `src/diagnostics/tests.rs`); dependencies were bumped (reqwest
  0.12.28 → 0.13.5, clap 4.6.10, url 2.5.9) and Dependabot added.
  One finding remains open by design — **F7, shared run context** —
  and is tracked as issue #68, the proposed next milestone. This package
  does not claim all audit findings closed.
- **Malware-detection CI (PR #67).** A grep-based scanner
  (`scripts/malware-scan.sh`, rules R1–R8) plus a GitHub Actions job
  that fails the build on the obfuscated-JS dropper patterns the Drips
  Wave bot flagged on contributor PRs in the author's other Wave repos
  (soroban-devkit #614/#615, #630/#633): known-bad blob hashes,
  `_0x…` obfuscated identifiers, >2,000-char lines, whitespace runs
  hiding code, string-array decoder idioms, lifecycle hooks /
  `build.rs` shell-outs, dropper filenames, ≥1,000-char encoded tokens.
  The allowlist is empty — the scanner passes on this tree with no
  exceptions — and its documented limits (a tripwire, not proof of
  cleanliness; full-diff review remains primary) are part of the
  evidence.
- **Multi-endpoint comparison and versioned JSON reporting.**
  `--compare <URL>` reports cross-endpoint ledger divergence in one
  invocation; `miyo-rpc batch` checks a whole endpoint list from a file
  (1 MiB cap, ≤1,000 endpoints, bounded concurrency); `--output json`
  emits a versioned report (`schema_version: "1.0"`) with stable exit
  codes (0 pass / 1 fail / 2 usage error), so the tool doubles as a CI
  health gate.
- **Two public endpoint reports** (`docs/ENDPOINT-REPORT-2026-11.md`,
  `docs/ENDPOINT-REPORT-2026-12.md`) with dated, command-reproducible
  runs against Testnet, Futurenet, and Mainnet. The November report
  caught a real bug — a stale Testnet passphrase — fixed in v0.3.1.
- **Documentation reconciled with v0.7.0 (PRs #80, #81).** README
  shortened and split into linked docs; ROADMAP, CHANGELOG,
  CONTRIBUTING, SECURITY (supported versions now `0.7.x: Yes`,
  `< 0.7.0: No`), and all `docs/` pages re-checked against the
  implementation; stale line references and method counts corrected;
  README "Used by" lists both live consumers.

## 3. Technical quality and security evidence

Executed 30 November 2026 at the final HEAD `9ee6f1a` (first executed
at `0086f7f`; PRs #81–#83 after that are docs-only: README/ROADMAP
lines, the appeal file itself, and its count correction):

| Check | Result | Evidence |
|---|---|---|
| `cargo fmt --check` | PASS | Exit 0 |
| `cargo clippy --all-targets --all-features -- -D warnings` | PASS | Exit 0, zero warnings |
| `cargo test --all-targets` | PASS | **298 passed, 0 failed** (88 lib / 33 CLI / 177 integration); offline mockito suite, no network access |
| Malware scan on the repo | PASS | `bash scripts/malware-scan.sh`: 60 files scanned, 0 hits, exit 0 |
| Malware scanner, positive fixtures | PASS | Synthetic dropper-pattern fixtures: 7 files, 14 hits, exit 1 (rules R2–R8 all fired; R1 verified separately by hash substitution — a file whose blob hash was placed in the known-bad list was flagged R1) |
| Malware scanner, negative fixtures | PASS | Benign controls (`clean.js`, `clean.rs`) in a standalone directory: 2 files, 0 hits, exit 0 |
| Live doc examples vs Testnet | PASS | Default `check`: 13/13 passed, exit 0; `--method getHealth`: 2 passed / 11 skipped, exit 0; `--output json`: valid JSON, `schema_version: "1.0"`, 13 checks all `pass` — all matching README / `docs/usage.md` |
| Clean install from crates.io | PASS | `cargo install miyo-rpc --version 0.7.0 --locked` from an empty `CARGO_HOME` (fresh `--target-dir`, both under `~/workspace/`): installed `miyo-rpc 0.7.0`; the installed binary passed a live Testnet `--method getHealth` check (2 passed / 11 skipped, exit 0). Verified 29 Nov 2026 and re-verified 30 Nov 2026 — the 30 Nov run took two stalled download attempts (crates.io egress in this VM, "transfer too slow") before a third attempt completed in 7m36s; the stalls were environmental, the published crate unchanged since 29 Nov (tag v0.7.0; PRs #80/#81 are docs-only). Temp install dirs removed afterwards. |
| CI on main | 5/5 green | Format, Clippy, Test, Release notes extraction, Malware scan — all `success` on the packaged HEAD |

Read-only by design: the tool has no `sendTransaction` call path, takes
no wallet, key, or secret — only an endpoint URL — and the simulation
probe replays an already-applied Testnet transaction (simulation ignores
signatures and sequence numbers, submits nothing).

## 4. Contributor onboarding

Ten genuine contributor-ready issues are open, each with a problem
statement, expected outcome, scope boundaries, acceptance criteria,
relevant source files, testing requirements, and a complexity label:

| Issue | Title | Complexity |
|---|---|---|
| #68 | Share one `getLatestLedger` resolution per run across derived checks (F7 — next milestone) | high |
| #69 | Use a unique JSON-RPC request id per call | trivial · good first issue |
| #70 | Add opt-in retry with backoff for transient failures | medium |
| #71 | Allow `--method` to select multiple methods | medium |
| #72 | Extend `--compare` to report per-method divergence | medium |
| #73 | Support `--min-retention` in batch mode | medium |
| #74 | Run the CI test job on macOS and Windows as well as Linux | medium |
| #75 | Add a Mainnet probe envelope for `simulateTransaction` | medium |
| #76 | Document worked arbitrary-method probe examples (`--params`) in README/docs | trivial · good first issue |
| #77 | Reject `--runs 0` as a usage error instead of silently clamping to 1 | trivial · good first issue |

Supporting structure: a contributor issue template
(`.github/ISSUE_TEMPLATE/contributor_task.md`) with acceptance criteria
including the `fmt` / `clippy` / `cargo test` gates; `CONTRIBUTING.md`
with setup, gates, and PR process; `CODE_OF_CONDUCT.md`; complexity
labels (`complexity: trivial / medium / high`) and `good first issue`
in use on GitHub. No bug-report / feature-request / PR templates and no
`CODEOWNERS` exist yet — noted as a gap, not claimed otherwise.

## 5. Stellar ecosystem relevance

`miyo-rpc` answers one question Stellar developers otherwise answer with
`curl` and manual JSON parsing: is this RPC endpoint healthy, on the
right network, serving fresh ledgers and real data, charging sane fees,
keeping enough history, and about to let my contract expire? One
read-only invocation produces a structured, reproducible, exit-coded
report across Testnet, Mainnet, and Futurenet — usable as a CI health
gate, with no funds moved and no state mutated.

What distinguishes it from adjacent tools (compared against their public
docs, 30 Nov 2026; full table in `ecosystem-relevance.md`):
stellar-event-sync diagnoses against a checkpoint for an ingestion
pipeline; soroban-diagnose diagnoses one failed transaction;
soroban-governance-parser decodes governance; evergreen scans contract
TTL deeply and can extend entries. None is a general-purpose,
whole-endpoint RPC diagnostic CLI. `miyo-rpc`'s distinct combination is
the breadth of one invocation — connectivity, health, network identity,
ledger progression, version, events/ledgers/transactions, fee stats,
retention, contract TTL, simulation replay — plus batch/compare and a
versioned JSON schema, in a single dependency-light Rust binary
(9 direct dependencies) with checksummed multi-platform releases. Its
stated limits: no per-transaction root-cause diagnosis, no governance
decoding, no durable event ingestion, no TTL cost estimation, no
multi-contract analysis, no write operation of any kind.

The next meaningful milestone is the shared run context (F7, issue #68):
resolve the latest ledger and network identity once per run and pass the
snapshot to every check, so one run cannot straddle a ledger close and
observe different latest ledgers across checks. It is a correctness gap
in the tool's core promise — a coherent, reproducible endpoint report —
and the precondition for cross-provider equivalence work.

## 6. External usage evidence — and its limits

| Signal | Value | Source |
|---|---|---|
| 4evergent integration — VERIFIED | `.github/workflows/rpc-health.yml`: daily 03:00 UTC + manual dispatch; downloads the pinned `miyo-rpc` release binary, verifies its `.sha256` sidecar, runs `miyo-rpc check --url https://soroban-testnet.stellar.org --runs 3 --expected-network testnet`. Latest run 46255989050, `success`, 29 Nov 2026 11:11 UTC; prior runs 28/27/26 Nov also success. | GitHub API, 30 Nov 2026 |
| soroban-devkit integration — VERIFIED | Same workflow (2,072 bytes), same schedule, endpoint, and pin. Latest run 46255515510, `success`, 29 Nov 2026 11:05 UTC; prior runs 28/27/26 Nov also success. | GitHub API, 30 Nov 2026 |
| crates.io downloads | 18 total (v0.7.0: 4 downloads; 5 versions published; crate created 26 Nov 2026) | crates.io API, 30 Nov 2026 |
| GitHub stars / forks / watchers | 0 / 0 / 0 | GitHub API, 30 Nov 2026 |
| External contributors | 0 | GitHub API, 30 Nov 2026 |

Stated plainly: both live integrations pin `MIYO_RPC_VERSION: "0.4.0"`,
so they exercise the v0.4.0 check set, not the v0.5.0–v0.7.0 additions;
and both live in repositories maintained by the same author, so this is
real daily CI usage — four consecutive green days each — not independent
third-party adoption. No partnership, endorsement, or production
adoption is claimed. The honest position is that the tool is early-stage
(the README status says so), has two live daily CI consumers, and zero
stars, zero external contributors, and 18 crates.io downloads. That is
the baseline this appeal asks Drips to help grow, not a success story
being oversold.

## 7. Links

- Repository: https://github.com/Miyo-explore/miyo-rpc-labs
- Latest release v0.7.0: https://github.com/Miyo-explore/miyo-rpc-labs/releases/tag/v0.7.0
- crates.io: https://crates.io/crates/miyo-rpc
- Baseline audit: `audit/drips-wave-appeal/baseline-audit.md`
- Post-rejection improvements: `audit/drips-wave-appeal/post-rejection-improvements.md`
- Ecosystem relevance: `audit/drips-wave-appeal/ecosystem-relevance.md`
- Key merged PRs since rejection: #21–#23, #24–#31, #38–#54, #55–#67
  (incl. #67 malware-detection CI), #78–#83 (appeal-readiness audit,
  docs reconciliation, appeal package + count correction). The only non-merged PR in repo history is #64
  (Dependabot reqwest bump, closed unmerged, superseded by manual PR
  #65).
- Contributor issues: #68–#77 —
  https://github.com/Miyo-explore/miyo-rpc-labs/issues/68 … /77
- Live integrations: https://github.com/naninu123/4evergent/blob/main/.github/workflows/rpc-health.yml ·
  https://github.com/SaboLabs/soroban-devkit/blob/main/.github/workflows/rpc-health.yml
- CI: 5 jobs (Format, Clippy, Test, Release notes extraction, Malware
  scan), all green on the packaged HEAD.

## 8. Appeal statement

> Miyo RPC Labs was rejected on 12 November 2026 as a thin,
> single-contributor project with no adoption signal. In the eighteen
> days since, it has shipped 100 commits and 46 merged pull requests
> across eight releases (v0.2.0–v0.7.0), growing from a 5-check
> connectivity probe into a 13-check, read-only Stellar RPC diagnostic
> with ledger-progression warnings, a 19-shape provider error taxonomy,
> contract-expiry and retention checks, simulation replay,
> multi-endpoint comparison, and versioned JSON reporting — all covered
> by 298 offline tests and a malware-detection CI job built from the
> dropper patterns this same program's bot flagged elsewhere. The
> project is documented against its actual v0.7.0 implementation, has
> ten scoped contributor issues open (three marked good first issue),
> and is already used daily by scheduled CI in two repositories, with
> four consecutive green days each. Adoption remains early — zero stars,
> zero external contributors, 18 crates.io downloads, and both
> integrations pin v0.4.0 — and one audit finding (F7, shared run
> context) is still open as issue #68. We ask Drips to reconsider the
> repository on this record: a working, tested, honestly documented
> diagnostic tool for Stellar developers, with a real contributor
> pipeline and a defined next milestone.
