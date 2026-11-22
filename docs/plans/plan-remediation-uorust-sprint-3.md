# Plan: remediation Sprint 3, lanes through pull requests (C5)

**change_class**: hotfix

**doc_tier**: standard

**terms**: none introduced.

**boundaries**:
- limitations: Shell, Markdown, a Python docstring, and `prism-factory/graph.toml`
  with its regenerated outputs. No `.github/workflows/**` edit. Template-locked
  files (`template.lock`) are not touched.
- non_goals: C3, C4, C6 and C9 are *(wf)*. They wait for an owned issue, owner
  approval, and the decisions in #47 and #48. O6, the ruleset that removes the
  bypass, is the owner's action and follows this slice.
- exclusions: Generated code changes only through its generators. In
  `prism-factory/`, only `graph.toml` is edited by hand.

Parent plan: `docs/plans/plan-remediation-uorust.md` (v14, PASS), sprint table
row 3. Gap: GAP-GOV-02 in `docs/audits/RESEARCH_BRIEF.md`. Statuses are as
the parent defines them. The repository is Qortara-governed; the seal is
NOT_ESTABLISHED. Revised after audits v1-v3 (all VETO,
`plan-remediation-uorust-sprint-3.audit-v1.md` to `-v3.md`). Each finding is
answered where it applies and listed at the end.

Branch: `remediation/c5-lanes`, stacked on C11
(`remediation/c11-confinement`). One PR, base `main`.

## Open Questions

- Q1 (decided). GOVERNANCE.md:7 requires every change to reach main through a
  pull request that passes `just vv` and that the accountable owner approves.
  - A lane pushes its own branch `lane/<n>` and opens a draft pull request
    against `main`.
  - It never pushes `main` and never merges.
- Q2 (decided, v1 #1). Other writers do push to `lane/<n>`:
  `scripts/ci/push-branch.sh`, from `generate.yml` and `certified.yml`, pushes
  the merge of main and its outputs onto a PR's branch.
  - So a lane never rewrites its branch on the remote, and there is no force
    push.
  - The first push, when the remote has no `refs/heads/lane/<n>`, rebases onto
    `origin/main` and creates the branch. Existence is asked of the remote
    (`git ls-remote --exit-code origin refs/heads/lane/<n>`), never of a local
    `origin/lane/<n>`, which a non-pruning fetch leaves behind after the forge
    deletes the branch (audit v2 #1).
  - Every later push is a plain fast-forward push. When the remote branch has
    commits the worktree lacks (a bot's merge, or the lane's own amend), the
    forge refuses the push. `lane-push.sh` exits 1 and says to merge
    `origin/lane/<n>` first.
  - A rebase would also drop the bot's merge commits, and their outputs with
    them, so there is no rebase once the branch exists.
  - When the PR falls behind main or conflicts with it, the lane runs
    `git merge origin/main` and pushes again (audit v2 #5). `merge-main.sh`
    runs only when `generate.yml` or `certified.yml` is dispatched on the
    branch. Dispatching `generate.yml --ref lane/<n>` is the owner's action. A
    lane dispatches it only when the owner asks for it on that PR (audit v3 #3;
    the Actions budget rule allows `workflow_dispatch` only when the owner asks
    or the change is OS-specific). LANES.md says so, and notes that each
    dispatch costs Actions minutes.
  - The push lock stays: the lanes' pre-push hooks share one build dir.
  - The lane never merges and never deletes its branch. The owner merges, and
    the forge (or the owner) deletes `lane/<n>`. Before new work the lane runs
    `git fetch --prune origin` and `git reset --hard origin/main`. LANES.md
    says so.
- Q3 (decided, v1 #2). The pre-push hook gates `refs/heads/main` and now
  `refs/heads/lane/*`. Both the ref filter and the diff base move into one new
  helper, `scripts/hooks/push-base.sh <rref> <rsha> <lsha>`, so the base choice
  is tested directly.
  - It prints nothing for an ungated ref.
  - For `refs/heads/main` it prints `<rsha>` when that is a known commit and
    not all zeros; otherwise it prints `git merge-base origin/main <lsha>`.
  - For `refs/heads/lane/*` it always prints `git merge-base origin/main
    <lsha>`, so the hook tests everything the PR adds over main, not only the
    commits since the last lane push.
  - It exits non-zero on a git failure. The hook's assignment
    `base=$(scripts/hooks/push-base.sh ...)` then fails under `set -e`, so a
    failure never skips the gates. An empty `base` means `continue`.
  - The hook's two existing skips stay first, as today: an empty `rref`, and an
    all-zero `lsha` (a deletion). `push-base.sh` runs after them, before the
    first gate (audit v2 #2).
  - It is committed as mode 100755, as `lane-push.sh` and `pre-push` are, and
    the suite checks that mode (audit v2 #6).
- Q4 (decided, v1 #3). Why the factory input widens: the `test` obligation
  runs `cargo test` in a closure holding only its declared `inputs`. The new
  suite runs `scripts/hooks/lane-push.sh`, `pre-push`, `push-base.sh` and
  `lane-cfg.sh`, and today only `scripts/hooks/passes.py` is declared.
  - In the closure the suite would fail. `script_suites_pass` (path coverage)
    and `factory_closure_holds` (Rust sources only) would not notice.
  - So `"scripts/hooks/passes.py"` becomes `"scripts/hooks/"`.
  - The evidence is a run of that obligation in its closure:
    `bash prism-factory/factory.sh run test` on uor-render.
  - The factory is regenerated by `prism-factory/README.md`, "Changing the
    graph", in the pinned SDK image, as C1 did (`~/vm-factory-regen.sh`).
- Q5 (stated, v1 #10). Actions cost: `bootstrap.yml` runs on every
  `pull_request`, with no draft skip. Each lane push now starts one PR
  bootstrap run on one runner (`bootstrap.yml:32`: `ubuntu-24.04` for a
  `pull_request`). Each merge starts the push-to-main run, on two runners
  (`ubuntu-24.04` and `ubuntu-24.04-arm`), plus the main-only workflows. That
  is what a direct push to main started before. So each lane push adds one
  single-runner PR run, and each `generate.yml` dispatch adds its own cost
  (Q2). A draft skip is *(wf)* work and the owner's call; it is not added
  here.

## Phase 1: lanes push a branch and open a pull request

### Affected Files

- `scripts/hooks/lane-push.sh`, rewritten:
  - Refuses an empty or non-numeric `LANE_N` (exit 2) before anything else.
  - `cd` to the worktree root and takes the push lock (`flock 8`).
  - Runs `git fetch -q origin`, without `--prune`, because `ls-remote` decides
    whether the branch exists (audit v3 #1).
  - Runs `git ls-remote --exit-code origin refs/heads/lane/$LANE_N`.
    - Exit 2 means there is no branch, so it runs `git rebase -q origin/main`.
    - Exit 0 means the branch exists, so there is no rebase.
    - Any other exit refuses the run with exit 1 (audit v3 #5).
  - Runs `git push origin HEAD:refs/heads/lane/$LANE_N`, with no force.
    - If the push fails, prints `lane-push: the push was refused (above); if
      lane/<n> has commits this worktree lacks, merge origin/lane/<n> first`
      and exits 1.
  - Then `state=$(gh pr view lane/$LANE_N --json state -q .state 2>/dev/null ||
    true)`. Unless `$state` is `OPEN`, it runs
    `gh pr create --draft --base main --head lane/$LANE_N --fill`.
  - Prints `gh pr view lane/$LANE_N --json url -q .url`.
  - Its header comment states Q1 and Q2.
- `scripts/hooks/push-base.sh`, new: Q3's helper.
- `scripts/hooks/pre-push`:
  - The loop body keeps `[ -n "$rref" ] || continue` and
    `[ "$lsha" = "$zero" ] && continue` first.
  - It then sets `root` and runs `cd`, then
    `base=$("$root/scripts/hooks/push-base.sh" "$rref" "$rsha" "$lsha")` and
    `[ -n "$base" ] || continue`.
  - Only the `[ "$rref" = refs/heads/main ] || continue` line and the old base
    block (:50-54) are removed.
  - The header says it gates pushes to main and to lane branches.
  - The comment at :65-68 no longer cites lane-push's retry.
- `scripts/hooks/passes.py:4-6` (v1 #9), docstring: the hook skips a patch
  with a pass on record when main moved under it. The cause is no longer
  "lane-push.sh rebases and pushes again"; it is a later push of the same patch
  over a newer main.
- `LANES.md`, Rules (now :21-37):
  - The first two bullets say a lane pushes with `LANE_N=<n>
    scripts/hooks/lane-push.sh` to `lane/<n>`, which opens a draft PR.
  - The PR reaches main only through the accountable owner's review and merge
    after `just vv` passes (GOVERNANCE.md).
  - A lane never force-pushes its branch. It merges `origin/lane/<n>` when the
    branch has moved, and `origin/main` when the PR is behind or conflicts.
  - The owner dispatches `generate.yml --ref lane/<n>`. A lane does so only
    when the owner asks for it on that PR. Each dispatch costs Actions minutes.
  - A lane never merges its PR or deletes its branch. After the owner merges,
    the lane runs `git fetch --prune origin` and `git reset --hard
    origin/main` before new work.
  - The versioned hooks, never `--no-verify`, never weaken a gate, and the
    ratchet bullets are kept.
  - "A code push turns bootstrap red until generate's regeneration commit
    lands" becomes "a lane PR stays red until the regeneration commit lands on
    its branch".
  - The report bullet says "blocked counts from CI before and after the PR".
- `scripts/ci/test-lane-push.sh`, new (below).
- `scripts/ci/suites.txt`: lists it.
- `prism-factory/graph.toml`, `test` obligation:
  - `"scripts/hooks/passes.py"` becomes `"scripts/hooks/"`.
  - The comment names the lane suite.
  - The `untouched` text drops the `passes.py` qualifier.
  - The outputs are regenerated (Q4).
- `docs/audits/RESEARCH_BRIEF.md`: GAP-GOV-02 becomes **RESOLVED**, with
  evidence at the real lines: `LANES.md:21-37`, `lane-push.sh`, `push-base.sh`
  and the test names. The line citation `LANES.md:51-57` is corrected, and the
  index row is updated.
- `TEMPLATE-VERIFICATION.md`: a new section, "Lanes through pull requests",
  with one row per plant.

### Unit Tests

`scripts/ci/test-lane-push.sh` builds the fixtures it needs, with no network:
- **Hermetic setup (v1 #6, #7)**:
  - `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1`.
  - Fixed `GIT_AUTHOR_*` and `GIT_COMMITTER_*`.
  - `GIT_DIR`, `GIT_INDEX_FILE`, `GIT_WORK_TREE` and `GIT_PREFIX` unset.
  - `CARGO_BUILD_BUILD_DIR` and `CARGO_TARGET_DIR` in the temporary directory.
  - It fails loudly when `flock` or `git` is missing.
- **The remote**: a bare `origin.git` whose `main` holds one commit, plus a
  seed clone that moves `main`, and a "bot" clone that pushes to `lane/3`.
- **The lane clone**: `scripts/hooks/` from the checkout under test is copied
  into it and committed on `main`, so the hook's `$root/scripts/hooks/...`
  resolve (v1 #4).
- **Fake `gh` (v1 #5)** on `PATH`:
  - It logs its arguments.
  - `pr create` writes `OPEN` to a state file and prints a URL.
  - `pr view --json state` prints the state, or exits 1 when the file is empty.
  - `pr view --json url` prints the URL when the state is `OPEN`.
- **Fake `cargo`**: logs its arguments and exits 1.

The real scripts run from the lane clone's copy. The suite ends with
`<n> isolated shell scenarios passed`.

1. **The first push opens a draft PR.**
   - Setup: a lane commit; `LANE_N=3`.
   - The script exits 0, and `lane/3` on the remote is HEAD.
   - `main` is unchanged.
   - The `gh` log holds `pr create --draft --base main --head lane/3`.
2. **A later push fast-forwards and opens no second PR.**
   - Setup: `main` moves on the remote, and the lane adds a commit.
   - The script exits 0, and `lane/3` is the new HEAD.
   - The parent of `lane/3` is the previous lane commit; there was no rebase.
   - `main` is still not written.
   - The `gh` log holds no `pr create`.
3. **A push the remote refuses fails.**
   - Setup: the lane adds a new commit, so there is something to push (audit
     v2 #3). Origin has a `pre-receive` hook that exits 1; it is removed after
     this scenario.
   - The script exits 1 and prints `the push was refused`.
   - The `gh` log holds no `pr create`.
4. **No lane, no push.**
   - Setup: `LANE_N` unset, then `LANE_N=x`.
   - Both exit non-zero, and the remote's refs are unchanged.
5. **A bot commit on the branch is never lost (v1 #1).**
   - Setup: the bot clone pushes a commit to `lane/3`. The lane adds its own
     commit without the bot's.
   - The script exits 1 with the merge hint.
   - `lane/3` on the remote is still the bot commit.
6. **The hook gates a lane push.**
   - Setup: stdin `refs/heads/x <sha> refs/heads/lane/3 <zero>`.
   - The hook exits non-zero, and the cargo log starts with `fmt`.
7. **The hook still gates main (v1 #8).**
   - Setup: the same, with `refs/heads/main`.
   - The hook exits non-zero, and the cargo log starts with `fmt`.
8. **Other refs stay ungated.**
   - Setup: the same, with `refs/heads/feature/x`.
   - The hook exits 0, and the cargo log is empty.
9. **Lane base is the merge base with main (v1 #2).**
   - Setup: `lsha` is a lane commit on an older main, and `rsha` is an earlier
     lane commit. `push-base.sh refs/heads/lane/3 <rsha> <lsha>` runs.
   - It prints `git merge-base origin/main <lsha>`, not `<rsha>`.
   - For `refs/heads/main` with a known `<rsha>`, it prints `<rsha>`.
   - For `refs/heads/feature/x`, it prints nothing and exits 0.
10. **A restart after a merge starts again from main (audit v2 #1).**
    - Setup (audit v3 #2), on a fresh lane clone:
      - The lane clone is reset to the remote's `lane/3`, which drops scenario
        5's refused commit.
      - The seed clone merges `lane/3` into `main` with `--no-ff`, pushes
        `main`, and deletes `lane/3` on the remote.
      - The lane clone does not fetch, so its `origin/lane/3` stays stale. It
        makes one commit without resetting.
    - The script exits 0.
    - The new `lane/3` is HEAD, and HEAD's parent is the remote's new `main`.
      The rebase replays only the new commit, because the earlier ones are
      already in `main`.
    - The `gh` log holds a new `pr create`, because the state file was cleared
      to model a merged PR.
11. **A deletion is not gated (audit v2 #2).**
    - Setup: the hook gets the line
      `(delete) <zero> refs/heads/lane/3 <sha>`.
    - It exits 0, and the cargo log is empty.
12. **A base failure fails the hook (audit v2 #4).**
    - Setup: the hook gets a lane line whose `lsha` is not a commit
      (`deadbeef` repeated to 40 characters).
    - It exits non-zero, and the cargo log is empty.
13. **The helper is executable (audit v2 #6).**
    - `[ -x scripts/hooks/push-base.sh ]` holds in the checkout under test,
      which covers the factory closure, where `factory.sh run test` is the
      evidence (audit v3 #4).
    - Where a git index is present, `git ls-files -s` also shows mode 100755.

Plants, each recorded in `TEMPLATE-VERIFICATION.md` with the scenario that
refuses it:

| Plant | Change | Refused by |
|---|---|---|
| (a) | push destination reverted to `HEAD:main` | 1 |
| (b) | the `OPEN` check removed | 2 |
| (c) | the push's failure ignored (`\|\| true`) | 3 |
| (d) | the `LANE_N` check removed | 4, through `LANE_N=x` |
| (e) | `--force` added to the push | 5 |
| (f) | the rebase run on every push | 2 |
| (g) | the lane pattern removed from `push-base.sh` | 6 and 9 |
| (h) | `push-base.sh` prints `<rsha>` for a lane ref | 9 |
| (i) | branch existence read from the local `origin/lane/<n>` | 10 |
| (j) | the zero-`lsha` skip moved after `push-base.sh` | 11 |
| (k) | `base=$(...) \|\| true` | 12 |

Plant (i) reads the local `origin/lane/<n>` ref instead of calling
`ls-remote`. The script fetches without `--prune`, so the stale ref survives:
the planted script sees the branch as existing and does not rebase, and
HEAD's parent is the old lane commit, not `main`.

Plant (f): with the rebase on every push, scenario 2's push is a
non-fast-forward and is refused, or its parent is `main`.

## Definition of Done

### Deliverable: C5 (GAP-GOV-02)

- **D1**: No lane tooling pushes `main` or rewrites a lane branch. A lane's
  work reaches main only through a pull request (GOVERNANCE.md:7).
- **D2**: `lane-push.sh`, `push-base.sh`, `pre-push`, `passes.py`'s docstring
  and `LANES.md` change as in Phase 1. `graph.toml` widens, and the factory is
  regenerated.
- **D3**: The brief marks GAP-GOV-02 RESOLVED, with file:line evidence.
  `TEMPLATE-VERIFICATION.md` lists the plants. The PR body records the `vv`
  result, the `factory.sh run test` result, the flock check, and the Actions
  cost note (Q5).
- **D4**:
  - `scripts/ci/test-lane-push.sh` passes its 13 scenarios, and fails under
    each of plants (a)-(k).
  - `bash prism-factory/factory.sh run test` proves the `test` obligation in
    its closure.
  - `just factory-model` and `just vv` pass in the uor-render VM.

## CI Commands

- `bash scripts/ci/test-lane-push.sh`: the 13 scenarios.
- `just factory-model`: the regenerated factory matches `graph.toml`.
- `bash prism-factory/factory.sh run test`: the suite inside the obligation's
  closure.
- `just vv`, in the pinned SDK image on uor-render: the full gate.

## Audit v1 findings, answered

| Finding | Answered in |
|---|---|
| #1 | Q2, scenario 5, plant (e) |
| #2 | Q3, scenario 9, plant (h) |
| #3 | Q4, D4 |
| #4 | fixture copies the hooks into the lane clone |
| #5 | fake `gh` spec, guarded first `view` |
| #6, #7 | hermetic setup |
| #8 | scenario 7. The missing-`gh` preflight is dropped: `gh` fails after the push with its own error, and the branch is already safe on the remote. |
| #9 | `passes.py`, the `pre-push` comment, the LANES.md report bullet, the brief's line citation |
| #10 | Q5 |

## Audit v2 findings, answered

| Finding | Answered in |
|---|---|
| #1 | Q2 (existence from the remote, the owner merges, prune and reset), scenario 10, plant (i) |
| #2 | Q3 (the existing skips stay first), scenario 11, plant (j) |
| #3 | scenario 3 |
| #4 | scenario 12, plant (k) |
| #5 | Q2, LANES.md bullets |
| #6 | Q3, scenario 13 |
| #7 | Q5 |

## Audit v3 findings, answered

| Finding | Answered in |
|---|---|
| #1 | no `--prune` in the script; plant (i) note |
| #2 | scenario 10 setup |
| #3 | Q2 and LANES.md: the dispatch is the owner's |
| #4 | scenario 13 |
| #5 | `ls-remote` exit handling |
