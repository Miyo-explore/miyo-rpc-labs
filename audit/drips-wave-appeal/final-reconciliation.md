# Final Reconciliation — Drips Wave Appeal Package

**Repository:** `Miyo-explore/miyo-rpc-labs`
**Date:** 30 November 2026
**Reconciled against:** `main` @ `9ee6f1a9740415f6d1a40bea5d95b97cb7218c3b`
(Merge PR #83, 30 November 2026)
**Target document:** `audit/drips-wave-appeal/FINAL-APPEAL.md`
**Reconciliation PR:** #84 (this file + the corrections to `FINAL-APPEAL.md`)

## 1. Identity verification (live, 30 Nov 2026)

| Item | Value | Evidence |
|---|---|---|
| Default branch | `main` | GitHub API |
| Current main HEAD | `9ee6f1a9740415f6d1a40bea5d95b97cb7218c3b` | GitHub API + `git log` (local `main` == `origin/main`) |
| PR #80 | merged `0086f7f`, 30 Nov 06:33 UTC | GitHub API |
| PR #81 | merged `5f679f2`, 30 Nov 06:47 UTC | GitHub API |
| PR #82 | merged `d4fd0e0`, 30 Nov 06:52 UTC | GitHub API |
| PR #83 | merged `9ee6f1a`, 30 Nov 06:55 UTC | GitHub API |
| Latest release | v0.7.0, 2026-11-29T06:53:33Z, 8 assets | GitHub API |
| Releases total | 9 (v0.1.0–v0.7.0) | GitHub API |
| Open issues | 10 (#68–#77, all `open`) | GitHub API |
| Open PRs | 0 | GitHub API |
| Stars / forks / watchers | 0 / 0 / 0 | GitHub API |
| Contributors | 1 (`naninu123`, 141 contributions); 0 external | GitHub API |
| crates.io | `miyo-rpc` max_version 0.7.0, 5 versions, 18 total downloads (0.7.0: 4, 0.6.1: 3, 0.6.0: 4, 0.5.0: 4, 0.4.0: 3) | crates.io API |
| CI on main @ `9ee6f1a` | run 46369802721 (CI) `completed/success`, run 46369802725 (Malware scan) `completed/success` | GitHub API |

Main has **not** advanced beyond the reported HEAD `9ee6f1a`; no
reconciliation against a newer HEAD was needed.

## 2. Counting method (reproducible)

The previous reports disagreed (96 vs 100 commits; 44 vs 45 merged PRs
since rejection; 54 vs 55 total). All three figures were correct —
under different scopes. The discrepancy is resolved here by fixing one
method and stating it in the appeal itself (§1):

- **Commit boundary:** `db27c50` is the last commit on `main` before the
  rejection (3 Nov 2026, Merge PR #20). The repository was idle 4–12 Nov
  (`git log --since=2026-11-04 --until=2026-11-13` returns 0 commits), so
  the SHA-range method and a date filter give the same result.
- **Commits since rejection:** `git rev-list --count db27c50..HEAD`.
  Verified: `db27c50..5f679f2` = 96, `db27c50..d4fd0e0` (#82) = 98,
  `db27c50..9ee6f1a` (final HEAD) = 100. Date method
  (`git log --since=2026-11-12`) independently returns 100.
  Pre-rejection baseline: `git rev-list --count db27c50` = 41.
  Total: `git rev-list --count HEAD` = 141 (= 41 + 100).
- **Merged PRs since rejection:** `gh search prs is:pr is:merged
  merged:>=2026-11-13` = 46. Pre-rejection:
  `merged:<2026-11-13` = 10. Total merged: `gh pr list --state
  merged` = 56 (= 10 + 46). At the packaging base `5f679f2` the
  since-rejection figure was 44 and the total was 54; PRs #82 and #83
  each added 1 merged PR.
- **Only non-merged PR in repo history:** #64 (Dependabot reqwest bump,
  closed unmerged, superseded by manual PR #65) — verified via
  `gh search prs is:pr is:unmerged`.

## 3. Claim-by-claim verification

| Claim | Previous value | Final verified value | Evidence | Status |
|---|---|---|---|---|
| Packaging HEAD | `5f679f2` (Merge PR #81) | `9ee6f1a` (Merge PR #83) | GitHub API + `git log` | CORRECTED |
| Commits since rejection | 96 (at packaging base) | 100 (at final HEAD; 96 at base, 98 after #82) | `git rev-list --count db27c50..HEAD` = 100; date method = 100 | CORRECTED |
| Merged PRs since rejection | 44 (at packaging base) | 46 (at final HEAD; 44 at base, 45 after #82) | `gh search prs merged:>=2026-11-13` = 46 | CORRECTED |
| Total historical merged PRs | 54 (at packaging base) | 56 (at final HEAD; 54 at base, 55 after #82) | `gh pr list --state merged` = 56 | CORRECTED |
| Pre-rejection baseline | 41 commits, 10 merged PRs, 1 release | 41 commits, 10 merged PRs, 1 release (v0.1.0) | `git rev-list --count db27c50` = 41; `merged:<2026-11-13` = 10 | VALID |
| Latest release | v0.7.0, 8 assets | v0.7.0, 2026-11-29T06:53:33Z, 8 assets | GitHub API | VALID |
| Releases since rejection | 8 (v0.2.0–v0.7.0) | 8 (v0.2.0, v0.3.0, v0.3.1, v0.4.0, v0.5.0, v0.6.0, v0.6.1, v0.7.0) | GitHub API release list | VALID |
| Tests | 298 passed, 0 failed (88 lib / 33 CLI / 177 integration) | 298 passed, 0 failed (88 / 0 / 33 / 177) | Own `cargo test --all-targets` run at `9ee6f1a`, 30 Nov 2026 | VALID |
| CI jobs on main | 5/5 green | 5/5 green at `9ee6f1a` (runs 46369802721 + 46369802725) | GitHub API | VALID |
| Malware scan on repo | 59 files, 0 hits, exit 0 | 60 files, 0 hits, exit 0 | Own `bash scripts/malware-scan.sh` run at `9ee6f1a`; +1 file is `FINAL-APPEAL.md` itself (added by #82) | CORRECTED |
| Malware positive fixtures | 7 files, 14 hits, exit 1 | 7 files, 14 hits, exit 1 | Own scanner run on `~/workspace/malware-fixtures/` | VALID |
| Malware negative fixtures | 2 files, 0 hits, exit 0 | 2 files, 0 hits, exit 0 | Own scanner run on standalone `clean.js` + `clean.rs` dir | VALID |
| Error taxonomy | 19 shapes | 19 shapes | 19 rows in `docs/checks.md` taxonomy table (lines 84–102); `simulation_error` in `src/error.rs` | VALID |
| Default checks | 13 (12 method + httpConnectivity; 14th `contractTtl` on demand) | 13, live 13/13 passed, exit 0 | Own live `check --url https://soroban-testnet.stellar.org --output json` at `9ee6f1a` (13 named checks) | VALID |
| Direct dependencies | 9 | 9 | `Cargo.toml` `[dependencies]` count | VALID |
| Largest file after F6 split | 784 lines | 807 lines (`src/diagnostics/tests.rs`) | `wc -l`; 807 also at tag v0.7.0, so 784 was already wrong at v0.7.0, not merely stale | CORRECTED |
| 4evergent integration | Latest run 46255989050 success 29 Nov 11:11 UTC; pin 0.4.0 | Same | GitHub API (4 success runs 26–29 Nov); workflow file pin `MIYO_RPC_VERSION: "0.4.0"` | VALID |
| soroban-devkit integration | Latest run 46255515510 success 29 Nov 11:05 UTC; pin 0.4.0; 2,072 bytes | Same | GitHub API (4 success runs 26–29 Nov); workflow file pin + size 2,072 | VALID |
| crates.io downloads | 18 total (v0.7.0: 4) | 18 total (v0.7.0: 4, 0.6.1: 3, 0.6.0: 4, 0.5.0: 4, 0.4.0: 3) | crates.io API (crate + versions endpoints) | VALID |
| Stars / forks / watchers | 0 / 0 / 0 | 0 / 0 / 0 | GitHub API | VALID |
| External contributors | 0 | 0 (sole contributor `naninu123`) | GitHub API contributors | VALID |
| F7 status | Open, issue #68 | Open, issue #68 (`open`) | GitHub API | VALID |
| Ten contributor issues | #68–#77 open, titles as listed | #68–#77 all `open`; titles verified against §4 table | GitHub API | VALID |
| Open PRs | 0 | 0 | GitHub API | VALID |
| Only unmerged PR | #64 | #64 only | `gh search prs is:unmerged` | VALID |
| §7 PR ranges | #21–#23, #24–#31, #38–#53, #55–#67, #78–#81 (omits #54) | #21–#23, #24–#31, #38–#54, #55–#67, #78–#83 | PR #54 merged `775cb72` (GitHub API); ranges now sum to 46 merged (47 listed − #64 unmerged) | CORRECTED |
| Appeal statement figures | 96 commits, 44 merged PRs | 100 commits, 46 merged PRs | Same counting method as §2 | CORRECTED |
| §3 execution HEAD | `0086f7f` ("only later change, PR #81") | Final HEAD `9ee6f1a` (own runs); PRs #81–#83 docs-only | Own `cargo test` + scanner runs at `9ee6f1a` | CORRECTED |

## 4. Discrepancies corrected (9 items, all in `FINAL-APPEAL.md`)

1. Header "Package verified against" `5f679f2` → `9ee6f1a` (Merge PR #83).
2. §1 table "HEAD at packaging" → "HEAD at final verification" `9ee6f1a`.
3. §1 scoping paragraph extended with the PR #83 step (→100 / →46 /
   →56) and the reproducible counting method.
4. §2 headline figures 96 / 44 / 54 → 100 / 46 / 56, with the base
   figures retained as explicitly historical.
5. §2 "largest file now 784 lines" → 807 lines (`src/diagnostics/tests.rs`).
6. §3 execution HEAD `0086f7f` → final HEAD `9ee6f1a` (own runs).
7. §3 malware scan "59 files" → 60 files.
8. §7 PR ranges: added #54, extended #78–#81 → #78–#83.
9. §8 appeal statement "96 commits and 44 merged pull requests" →
   "100 commits and 46 merged pull requests".

No other content was changed. Technical evidence, honest adoption
limits, the open F7 finding, the ten contributor issues, historical
context, and the appeal narrative and structure are preserved.

## 5. Documentation consistency

- `baseline-audit.md`, `post-rejection-improvements.md`, and
  `ecosystem-relevance.md` each identify their snapshot base as `main` @
  `24f9f30` (Merge PR #67) on their title lines — properly labeled
  historical snapshots, left untouched. `FINAL-APPEAL.md` already notes
  the baseline's §1 "0 open issues" was a snapshot taken before issues
  #68–#77 existed.
- Companion figures that overlap with the appeal (298 tests, 18
  downloads, 0 stars, F7 open) agree with the final verified values.
- No stale packaging SHA remains in `FINAL-APPEAL.md`: `5f679f2` appears
  only twice, both explicitly framed as the original (historical)
  packaging base. `9ee6f1a` is the stated verification HEAD throughout.
- The appeal statement (§8) now uses the exact same figures as §2
  (100 commits, 46 merged PRs, eight releases, 13 checks, 19 shapes,
  298 tests, 10 issues, 18 downloads, 0 stars, F7 open).

## 6. Links verified

- Repository, v0.7.0 release, crates.io, and both integration workflow
  links resolve to the named resources (GitHub API + crates.io API).
- PR references #21–#83: all merged except #64 (closed unmerged).
- Issue references #68–#77: all open with the titles listed in §4.
- Companion document references (`baseline-audit.md`,
  `post-rejection-improvements.md`, `ecosystem-relevance.md`) exist in
  `audit/drips-wave-appeal/` on `main`.

## 7. Verdict

**GO — READY TO SUBMIT.** Every numerical and factual claim in
`FINAL-APPEAL.md` is now verified against live evidence at the final
HEAD `9ee6f1a`, the counting method is documented and reproducible, and
the statement agrees with the detailed sections. The appeal is still
**not submitted** — the dashboard click remains the owner's.
