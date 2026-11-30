# Baseline Audit — Miyo RPC Labs (Drips Wave appeal-readiness, Phase 1)

**Repo:** `Miyo-explore/miyo-rpc-labs`
**Base:** `main` @ `24f9f30e64b96c8784738ab1073208b93618b8a7` (Merge PR #67, malware-scan CI)
**Verification date:** 30 November 2026
**Auditor:** Worker A (Phases 1 + 2)
**Companion file:** `post-rejection-improvements.md` (Phase 2 — what changed after rejection)

## Method and limits of this audit

Every number below was read on 30 Nov 2026 from the GitHub API (`gh api`),
the local checkout at the base commit, or plain file reads. Nothing is
invented; where a number comes from a second-hand record inside the repo it
is labelled as such.

Two verifications the mandate asked for could **not** be executed in this
session: a local `cargo test --all-targets` run and a local run of
`scripts/malware-scan.sh` (including against `~/workspace/malware-fixtures/`).
Both were blocked by an execution-risk check on the tool results for this
repo, which forbids building, testing, or running repo content without the
user's explicit go-ahead. What this audit does instead, and labels honestly:

- **Test count:** counted statically — every `#[test]` / `#[tokio::test]`
  annotation in `src/` and `tests/` — which gives exactly **298** (88 unit +
  33 CLI + 177 integration). The sibling Phase 6 file in this same
  directory (`ecosystem-relevance.md`) records an actual
  `cargo test --all-targets` run on this base commit as **298 passed,
  0 failed**; the static count independently reproduces its breakdown.
  The run itself is therefore reported as *corroborated by an in-repo
  record*, not as re-executed here.
- **Malware scanner:** the script (240 lines) and its workflow were read in
  full, and the expected hit / no-hit outcome for each synthetic fixture
  was derived statically from the scanner's own rules (see Phase 2 §7).
  An actual scanner run — on the tree and on the fixtures — is
  **UNVERIFIED** in this session and needs a user go-ahead to execute.

No live Stellar endpoint was probed from this audit (no binary was built or
run). Live-endpoint claims in the repo's own reports are reported as
*claimed in the repo's dated reports*, not re-verified here.

## 1. Repository identity

| Field | Value | Source |
|---|---|---|
| Default branch | `main` | GitHub API |
| HEAD SHA (local = `origin/main`) | `24f9f30e64b96c8784738ab1073208b93618b8a7` | `git log`, `git rev-parse`, `git fetch` |
| HEAD subject | Merge pull request #67 from `Miyo-explore/ci/malware-scan` | `git log --oneline -1` |
| Created | 2026-10-23T03:15:05Z | GitHub API |
| Last push | 2026-11-29T10:12:58Z | GitHub API |
| License | Apache-2.0 | GitHub API, `LICENSE` (202 lines) |
| Stars / forks | 0 / 0 | GitHub API |
| Open issues + PRs (GitHub count) | 0 | GitHub API (`open_issues_count`) |
| Repo size | 441 KB | GitHub API |

Note: `git pull` on `main` failed with `fatal: Cannot fast-forward to
multiple branches` (local pull configuration); `git fetch origin main`
confirmed local `main` is already at `origin/main` (`24f9f30`), so the
base is exact and no merge was needed.

## 2. Releases

Latest release: **v0.7.0**, published **2026-11-29T06:53:33Z**, not a draft,
not a prerelease. Tag `v0.7.0`, crate version `0.7.0` (`Cargo.toml`).

| Tag | Published (UTC) |
|---|---|
| v0.1.0 | 2026-10-23T18:13:38Z |
| v0.2.0 | 2026-11-19T02:59:44Z |
| v0.3.0 | 2026-11-25T02:59:03Z |
| v0.3.1 | 2026-11-26T10:24:16Z |
| v0.4.0 | 2026-11-26T11:29:58Z |
| v0.5.0 | 2026-11-26T21:09:12Z |
| v0.6.0 | 2026-11-27T13:07:40Z |
| v0.6.1 | 2026-11-29T05:03:54Z |
| v0.7.0 | 2026-11-29T06:53:33Z |

v0.7.0 ships **8 release assets** (4 platform tarballs + 4 `.sha256`
sidecars): `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`,
`x86_64-apple-darwin`, `x86_64-pc-windows-msvc`. Download counts at audit
time: 1–2 per asset (total 10). The tag-triggered `release.yml` pipeline
produced them; the release exists on GitHub with all assets attached.

crates.io: **not directly verified in this session** (mandate: do not touch
crates.io). The sibling Phase 6 file records, from the crates.io API on
30 Nov 2026, 18 total downloads, v0.7.0 with 4 downloads, 5 versions
published, crate created 26 Nov 2026. Treat as second-hand until the
coordinator confirms it.

## 3. Commit and merged-PR history since 12 Nov 2026

The Drips rejection date used as the split is **12 Nov 2026**.

| Window | Commits | Merged PRs | Releases |
|---|---|---|---|
| Before rejection (23 Oct – 11 Nov) | 41 | 10 (#1–#9, #20) | 1 (v0.1.0) |
| Since rejection (12 Nov – 29 Nov) | 87 | 40 (#21–#67 except #64) | 8 (v0.2.0 – v0.7.0) |
| **Total** | **128** | **50 merged / 51 PRs** | **9** |

The only non-merged PR in repo history is **#64** (Dependabot
`reqwest 0.12.28 → 0.13.5`, closed unmerged, superseded by manual PR #65
which did the same bump). No PR is open. No issue is open (see §8).

### Merged PRs since rejection (40)

| PR | Merged (UTC) | Title |
|---|---|---|
| #21 | 2026-11-13 | chore: Drips Wave readiness (issue template, complexity labels, CONTRIBUTING guide) |
| #22 | 2026-11-14 | test: regression tests for empty `--method` and `sanitize_url` IPv6/IDN |
| #23 | 2026-11-15 | feat: add `--user-agent` and `--max-response-bytes` flags to check |
| #24 | 2026-11-16 | feat: add `--no-follow-redirects` flag and futurenet network passphrase |
| #25 | 2026-11-17 | feat: batch `--output human` docs/tests and per-endpoint timeout docs/tests |
| #26 | 2026-11-18 | feat: NO_COLOR support in human output and `--params` docs (#16, #18) |
| #27 | 2026-11-19 | chore: release v0.2.0 |
| #28 | 2026-11-20 | feat: add built-in getEvents check |
| #29 | 2026-11-21 | feat: add built-in getLedgerEntries and getLedgers checks |
| #30 | 2026-11-22 | feat: add built-in getTransactions check |
| #31 | 2026-11-23 | docs: publish public endpoint report 2026-11 |
| #38 | 2026-11-25 | chore: release v0.3.0 |
| #39 | 2026-11-26 | fix: correct Testnet passphrase and make httpConnectivity honour --no-follow-redirects |
| #40 | 2026-11-26 | chore: canonical LICENSE, finish wave cleanup, repo hygiene |
| #41 | 2026-11-26 | chore: release v0.3.1 |
| #42 | 2026-11-26 | docs: split README into linked docs |
| #43 | 2026-11-26 | feat: built-in getFeeStats check (#33) and getTransaction singular probe |
| #44 | 2026-11-26 | feat: built-in simulateTransaction check (Testnet probe, replayed) |
| #45 | 2026-11-26 | feat: Warn tier for ledger progression (#34) |
| #46 | 2026-11-26 | feat: provider error taxonomy (#35) |
| #47 | 2026-11-26 | docs: public endpoint report, December 2026 |
| #48 | 2026-11-26 | chore: release v0.4.0 |
| #49 | 2026-11-26 | docs: add Used by section (4evergent RPC health check) |
| #50 | 2026-11-26 | feat: add contractTtl check for contract instance + code TTL |
| #51 | 2026-11-26 | chore: release v0.5.0 |
| #52 | 2026-11-27 | docs: add CI health-gate example to README |
| #53 | 2026-11-27 | feat: add retentionWindow check for ledger retention window |
| #54 | 2026-11-27 | chore: release v0.6.0 |
| #55 | 2026-11-29 | fix: truncate error bodies on char boundaries; refresh simulate probe and add simulation_error shape |
| #56 | 2026-11-29 | chore: release v0.6.1 |
| #57 | 2026-11-29 | refactor: split diagnostics.rs into domain modules (F6) |
| #58 | 2026-11-29 | fix: expired contracts fail, missing passphrase fails, timeout 0 rejected (F3/F4/F9) |
| #59 | 2026-11-29 | fix: batch file size cap, task-error reporting, batch docs (F5/F15/F16) |
| #60 | 2026-11-29 | fix: carry http status/duration into failures, normalize report fields (F8/F10-F14) |
| #61 | 2026-11-29 | chore(deps): bump clap 4.6.7 → 4.6.10, url 2.5.8 → 2.5.9 (F18) |
| #62 | 2026-11-29 | chore(deps): drop unused once_cell direct dependency (F18) |
| #63 | 2026-11-29 | chore(deps): add Dependabot for monthly Cargo updates (F18) |
| #65 | 2026-11-29 | chore(deps): bump reqwest 0.12.28 → 0.13.5 (F18) |
| #66 | 2026-11-29 | chore: release v0.7.0 |
| #67 | 2026-11-29 | ci: add malware-detection scan (red on dropper patterns, green when clean) |

### Pre-rejection merged PRs (10, for the split)

#1 (bounded response reader + URL redaction + README consistency),
#2 (`--runs` latency statistics), #3 (README/impl correctness), #4 (M1–M6:
network identity, batch, release workflow, docs), #5–#8 (release workflow
fixes/docs), #9 (arbitrary JSON-RPC method probing), #20 (HTTP 429 →
`rate_limited` + `Retry-After`). All merged 23 Oct – 3 Nov 2026.

## 4. Implementation (what exists in the tree)

- **Language / layout:** Rust, `edition = "2021"`, single binary
  (`miyo-rpc`) + library (`miyo_rpc`). `src/` totals **7,581 lines**
  across 26 `.rs` files. 9 direct dependencies (`Cargo.toml`): clap 4.5,
  reqwest 0.13, serde, serde_json, thiserror 2.0, tokio 1, url 2.5,
  urlencoding, chrono. Dev-dependencies: mockito 1.7, tempfile 3.
- **Check registry** (`src/diagnostics/checks/mod.rs`): `all_checks()`
  returns **12 method checks** — `getHealth`, `getNetwork`,
  `getLatestLedger`, `getVersionInfo`, `getEvents`, `getLedgerEntries`,
  `getLedgers`, `retentionWindow`, `getTransactions`, `getFeeStats`,
  `getTransaction`, `simulateTransaction` — plus the HTTP connectivity
  probe, so a default run produces **13 check entries**. `contractTtl`
  is a 13th built-in method (`BUILTIN_METHODS` has 13 entries) that only
  runs with `--contract <C...>` or `--method contractTtl` (14 entries
  then). `retentionWindow` default threshold 17,280 ledgers
  (`LEDGERS_PER_DAY`, ≈ 1 day); `contractTtl` default threshold 17,280.
- **CLI** (`src/cli.rs`, `src/main.rs`): `check` and `batch`
  subcommands; `--expected-network` (testnet/mainnet/futurenet),
  `--compare <URL>`, `--runs` (clamped [1, 10]), `--timeout-secs`
  (must be > 0), `--method` / `--params` / `--params-file`,
  `--contract` / `--ttl-threshold` / `--min-retention`,
  `--user-agent`, `--max-response-bytes` (default 10 MiB),
  `--no-follow-redirects`, `--output human|json`, `NO_COLOR` support.
  Exit codes 0 / 1 / 2.
- **Batch** (`src/batch.rs`): endpoint file parsing (blanks/`#`
  skipped, duplicates removed, `MAX_ENDPOINTS = 1000`), bounded
  concurrency (default 8, clamped [1, 32]), `JoinError` task-error
  entries, human + JSON aggregate output (`schema_version "1.0"`,
  `src/lib.rs:44`).
- **Error taxonomy** (`src/error.rs`): `IssueCategory` (coarse) +
  `classify_error_shape` (fine-grained `error_shape` per failed check:
  `rate_limited`, `html_error_page`, `method_not_found`,
  `simulation_error`, `timeout`, `missing_field`, … — full table in
  `docs/checks.md`).
- **Read-only by design:** no `sendTransaction` call path; the string
  appears only in a comment in `simulate.rs` (simulation never submits)
  and in a test rejecting it as an arbitrary-method name. The CLI takes
  no wallet, key, or secret — only an endpoint URL.

## 5. Test suites

Static annotation count (read-only `grep` over `src/` + `tests/`):

| Suite | Test functions | File |
|---|---|---|
| Unit | **88** | `src/output.rs` 5, `src/network.rs` 7, `src/error.rs` 11, `src/diagnostics/tests.rs` 38, `src/batch.rs` 27 |
| CLI integration | **33** | `tests/cli.rs` (1,043 lines) |
| Diagnostics integration | **177** | `tests/diagnostics.rs` (7,416 lines) |
| **Total** | **298** | |

The suite is mockito-based and offline by design (`CONTRIBUTING.md`
forbids live-endpoint tests in the default suite). A `cargo test
--all-targets` execution was **not** performed in this session (see
Method); the 298 figure is the static annotation count, and it exactly
matches the breakdown recorded in the sibling Phase 6 file
(88 + 33 + 177, "298 passed, 0 failed" on this base commit).

## 6. CI workflows and security checks

Three workflow files, all under `.github/workflows/`:

| Workflow | Lines | What it does |
|---|---|---|
| `ci.yml` | 63 | 4 jobs on every push to `main` + PR: `fmt` (`cargo fmt --check`), `clippy` (`cargo clippy --all-targets --all-features -- -D warnings`), `test` (`cargo test --all-targets`), `release_notes` (`bash scripts/test-release-notes.sh`). Least-privilege `contents: read`. |
| `malware-scan.yml` | 26 | 1 job on every push + PR: runs `bash scripts/malware-scan.sh`. Red on a known dropper pattern, green when clean. `contents: read`. |
| `release.yml` | 141 | Tag-triggered (`v*.*.*`) + manual dispatch. Builds 4 targets (Linux x86_64, macOS ARM64, macOS Intel, Windows x86_64) with `cargo build --release --locked`, packages `.tar.gz` + `.sha256`, publishes the GitHub Release. Cannot fire from a PR. Global `contents: read`; only the publish job escalates to `contents: write`. |

**CI status at HEAD (`24f9f30`), via GitHub API check-runs — all 5 green:**
`Format` success, `Clippy` success, `Test` success,
`Release notes extraction` success, `Malware scan` success.

**Security checks in the repo (not CI):** `scripts/malware-scan.sh`
(240 lines, rules R1–R8 — see Phase 2 §7), an empty allowlist
(`scripts/malware-scan-allowlist.txt` — "the scanner passes on this tree
with no exceptions"), `scripts/test-release-notes.sh` (91 lines),
`scripts/extract-changelog-section.sh` (23 lines). Dependabot:
monthly Cargo updates, max 5 open PRs (`.github/dependabot.yml`).

## 7. Docs, contributor docs, templates

### Top-level docs (all present)

| File | Lines | Notes |
|---|---|---|
| `README.md` | 199 | Checks table, install, usage, CI health-gate example (pins v0.7.0), "Used by" (4evergent only) |
| `ROADMAP.md` | 273 | M1–M6 marked implemented; see §12 for stale parts |
| `CHANGELOG.md` | 461 | Keep-a-Changelog; v0.1.0–v0.7.0; §0.7.0 is 70 lines |
| `CONTRIBUTING.md` | 70 | Setup, gates (`fmt`, `clippy -D warnings`, `cargo test`), PR process |
| `SECURITY.md` | 32 | Supported-versions table + email reporting; see §12 |
| `CODE_OF_CONDUCT.md` | 132 | Contributor Covenant-style |
| `LICENSE` | 202 | Apache-2.0 |

### `docs/` (10 files)

| File | Lines |
|---|---|
| `checks.md` | 186 |
| `methods.md` | 49 |
| `network.md` | 53 |
| `usage.md` | 80 |
| `batch.md` | 93 |
| `examples.md` | 199 |
| `installation.md` | 70 |
| `development.md` | 42 |
| `malware-scan.md` | 61 |
| `ENDPOINT-REPORT-2026-11.md` | 139 |
| `ENDPOINT-REPORT-2026-12.md` | 177 |

### Issue / PR templates

- One issue template exists: `.github/ISSUE_TEMPLATE/contributor_task.md`
  (35 lines) — description, acceptance criteria (incl. `fmt` / `clippy` /
  `cargo test` checkboxes), `complexity:*` labels, how-to-claim.
- **Absent:** no bug-report template, no feature-request template, no
  pull-request template, no `CODEOWNERS`, no `FUNDING.yml`.
- Complexity labels and `good first issue` are referenced by
  `CONTRIBUTING.md` / `README.md` (label existence on GitHub was not
  enumerated in this audit).

## 8. Open / closed issue and PR inventory

| Kind | Open | Closed | Total |
|---|---|---|---|
| Pull requests | 0 | 51 (50 merged, 1 unmerged #64) | 51 |
| Issues (non-PR) | 0 | 16 | 16 |
| **All numbered items #1–#67** | **0** | **67** | **67** |

Closed issues (16, all by `naninu123`): #10–#19 pre-rejection
(`--user-agent`, `--max-response-bytes`, `--no-follow-redirects`,
futurenet passphrase, batch `--output human`, per-endpoint timeout,
`NO_COLOR`, `--params` docs, `sanitize_url` IPv6/IDN tests, empty
`--method` regression test) and #32–#37 post-rejection (stale Testnet
passphrase, `getFeeStats`, ledger-progression Warn tier, provider error
taxonomy, `--no-follow-redirects` for httpConnectivity, CI health-gate
README example). Every issue that was opened was closed by the fix or
docs PR that implemented it; none is open.

## 9. Integrations and verifiable external usage

| Signal | Value | How verified |
|---|---|---|
| 4evergent `rpc-health.yml` | **Exists** (2,052 bytes), daily 03:00 UTC + manual dispatch, pins `MIYO_RPC_VERSION: "0.4.0"`, sha256 sidecar verified in-workflow, Testnet `https://soroban-testnet.stellar.org`, `--runs 3 --expected-network testnet` | File contents via GitHub API |
| 4evergent successful runs | Latest **46255989050, success, 2026-11-29T11:11:18Z**; prior successes 28 Nov, 27 Nov, 26 Nov | GitHub API workflow runs |
| soroban-devkit `rpc-health.yml` | **Exists** (2,072 bytes), same pin (0.4.0), same schedule/endpoint | GitHub API (file + runs) |
| soroban-devkit successful runs | Latest **46255515510, success, 2026-11-29T11:05:38Z**; prior successes 28 Nov, 27 Nov | GitHub API workflow runs |
| crates.io downloads | 18 total (sibling-file record, see §2) | **Not directly verified here** |
| GitHub stars / forks | 0 / 0 | GitHub API |
| README "Used by" | Lists 4evergent only (soroban-devkit is linked only in the CI section) | File read |

Caveats: both live integrations pin **v0.4.0**, not v0.7.0, so they do
not exercise the newer checks (`getFeeStats`, `getTransaction`,
`simulateTransaction`, `contractTtl`, `retentionWindow`); and both live
in repos maintained by the same author (`naninu123` / SaboLabs), so they
are real daily CI usage, not independent third-party adoption.

## 10. Activity and contributions from external developers

**Verified: 0 external contributors.**

- GitHub API `contributors` endpoint returns a single contributor:
  `naninu123: 128` contributions.
- All 51 PRs and all 16 issues were opened by `naninu123`. The only
  other actor in repo history is `dependabot[bot]` (PR #64, closed
  unmerged — a bot, not a human contributor, and its bump was redone
  manually as PR #65).
- No fork has ever been created (forks: 0). No external PR, issue,
  comment, or review exists in the repo's GitHub record.

## 11. Before vs after rejection — and verifiable vs claimed

### Before rejection (23 Oct – 11 Nov 2026) — independently verifiable

- MVP CLI with network-identity validation, batch mode, `--compare`,
  `--runs` latency stats, JSON `schema_version "1.0"`, URL sanitization,
  arbitrary method probing, HTTP 429 classification, CI + 4-target
  release workflow, 10 merged PRs, v0.1.0, 41 commits.
- This is the state the Drips rejection (12 Nov) judged.

### After rejection (12 Nov – 29 Nov 2026) — independently verifiable

- 87 commits, 40 merged PRs, 8 releases (v0.2.0–v0.7.0), 6 new
  built-in method checks + `retentionWindow` (see Phase 2), Warn tier,
  provider error taxonomy, audit-fix batch F1–F6/F8–F18, F6 diagnostics
  split, dependency hygiene + Dependabot, malware-detection CI,
  two public endpoint reports, two live CI integrations with green
  daily runs. All of it is in the merged-PR record and the tree at HEAD.

### Claimed but NOT re-verified in this session

| Claim (as written in the repo) | Why not re-verified |
|---|---|
| "298 tests passed, 0 failed" | No `cargo test` execution in this session (execution-risk block). Static annotation count is exactly 298 and matches the sibling file's recorded run on this base commit. |
| Malware scan "green when clean / red on dropper" | Script read in full; no execution in this session. CI's `Malware scan` job is green on HEAD (GitHub API), which is independent evidence the job passes on this tree. |
| Endpoint reports' live values (ledger sequences, retention windows, fee stats) | Live runs were 23/26 Nov with tools 0.2.0/0.3.1; no binary was built or run here to repeat them. The reports themselves are dated, command-reproducible, and internally consistent. |
| "Testnet passphrase corrected (September 2015, verified live)" | Passphrase constants are in `src/network.rs`; the live verification is the repo's claim, not repeated here. |
| crates.io publication / downloads | Per mandate, crates.io was not touched; figures come from the sibling Phase 6 file's crates.io API read. |
| "Repo max [line length] today: 761, in the simulate probe envelope" (`docs/malware-scan.md`) | **Re-verified true by static read:** longest line in `src/diagnostics/checks/simulate.rs` is line 40 at 761 chars. |

## 12. Doc inconsistencies / outdated claims found (NOT fixed here — Worker B owns fixes)

1. **ROADMAP §4 evidence column cites dead `src/diagnostics.rs` line
   numbers.** `src/diagnostics.rs:227`, `:524`, `:34`, `:414`,
   `:516-532`, `:420` (and `src/diagnostics.rs` generally for
   contractTtl/retention) — the file is now a **47-line re-export shim**
   after the F6 split (PR #57); the implementation lives in
   `src/diagnostics/report.rs` (627 lines), `checks/*.rs`, `types.rs`.
   Every one of those line references is stale.
2. **`SECURITY.md` "Supported Versions" lists only `0.1.x` as supported.**
   Current release is 0.7.0; versions 0.2.0–0.7.0 are unaccounted for.
3. **`docs/checks.md` miscounts the method checks.** "The HTTP
   connectivity probe runs in addition to the twelve method checks
   (eleven unconditional, plus `contractTtl`)" — the code has **12
   unconditional** method checks in `all_checks()` plus `contractTtl` =
   **13 built-in methods** (`BUILTIN_METHODS`). Should read "thirteen
   method checks (twelve unconditional, plus `contractTtl`)".
4. **ROADMAP §2 "Today's limitations" says "only eleven built-in
   JSON-RPC methods".** Stale: 13 built-in methods exist in v0.7.0
   (the same section's framing paragraph still talks about v0.1.0
   resolving "the original roadmap gaps").
5. **ROADMAP §4 header is pinned to a stale base:** "verified in `main`
   @ `906df1e` — PR #65 merged; latest release `v0.7.0`" — HEAD is now
   `24f9f30` (PR #67). Its M5/M6 validation lists release-workflow runs
   only through v0.3.1 (plus v0.4.0 run 45810641361 in §8), omitting
   v0.5.0–v0.7.0. §8's only "Next" item — "gather user feedback after
   the first tagged release" — is stale with 9 releases shipped.
6. **`docs/ENDPOINT-REPORT-2026-12.md` is titled "December 2026" but the
   run was 26 Nov 2026 with tool 0.3.1.** The report itself discloses
   the run date and tool version in its header, so this is confusing
   rather than false — but the month label does not match the run date.
7. **README "Used by" lists 4evergent only, while soroban-devkit runs
   the identical live `rpc-health.yml`** (verified green, §9). The
   soroban-devkit workflow is linked only in the CI section, not in
   "Used by".
8. **Both live integrations pin `MIYO_RPC_VERSION: "0.4.0"`** (4evergent
   and soroban-devkit `rpc-health.yml`), three releases behind v0.7.0.
   Not a bug in this repo's docs, but the "Used by" claim's substance is
   weaker than it looks: the integrations do not exercise any check added
   after v0.4.0.
9. **`CHANGELOG.md` §0.7.0 says an invalid URL with `--method getHealth`
   "now reports 12 Skip + 1 Fail, not 13 Fail".** This is consistent with
   the code (12 default method checks + httpConnectivity = 13 entries),
   but it is the kind of count that §12 item 3 shows is easy to get
   wrong elsewhere in the docs — worth a re-check by Worker B against
   the actual report shape rather than taking the number on trust.
10. **No `F7` anywhere.** `CHANGELOG.md` references audit findings
    F1–F6 and F8–F18; no merged PR title and no CHANGELOG entry references
    F7. The gap is real and documented as the next milestone in the
    sibling Phase 6 file (shared run context). This is a content gap,
    not a doc error — listed here so the appeal does not overclaim
    "all audit findings closed".

## 13. What this audit did not do

- Did not run `cargo test`, `cargo build`, `cargo clippy`, or any repo
  script (execution-risk block — see Method). CI results on HEAD are
  from the GitHub API, not a local run.
- Did not probe any live Stellar endpoint, publish or touch crates.io,
  submit any appeal, or merge anything.
- Did not fix any of the §12 inconsistencies (Worker B owns fixes).
- Did not verify the `complexity:*` / `good first issue` labels exist on
  GitHub (only that the docs reference them).
