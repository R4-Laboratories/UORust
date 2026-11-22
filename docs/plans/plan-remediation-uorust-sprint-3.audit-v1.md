# Audit v1: plan-remediation-uorust-sprint-3.md (C5)

**Verdict: VETO.** Phase GATE, risk grade L2. Independent read-only judge,
2026-11-22.

Checked and correct:
- `push --force-with-lease` to a new branch and after a rebase works (git 2.55).
- `template.lock` pins none of the touched files, and no workflow is touched.
- AGENTS.md and CLAUDE.md say nothing about lanes.
- `change_impact.py` already treats `scripts/hooks/` as a whole.
- Each of plants (a)-(e) is caught by the scenario named for it.

Findings:

1. **Major.** The claim that "nothing else writes `lane/<n>`" is false.
   - `generate.yml` and `certified.yml` (`land_branch`) push regeneration
     commits to a PR's branch.
   - The lease is taken after `git fetch`, so it always matches.
   - The rebase plus the forced push then drops those bot commits silently.
   - Fix: an ancestry check before the rebase, a lease on that exact sha, a new
     scenario and a new plant.
2. **Major.** The Q2 diff base is never tested. Scenario 5's fake cargo fails
   at `fmt`, which runs before the base is chosen. Fix: test the base choice.
3. **Major.** Q3's reason is wrong.
   - `script_suites_pass` checks only suite paths, and the new suite is already
     inside `scripts/ci/`.
   - `factory_closure_holds` scans only Rust sources.
   - Neither check would notice if the widening were left out. Fix: run the
     `test` obligation in its closure.
4. **Minor.** Scenarios 5 and 6 must run inside a fixture that holds the hooks,
   because the hook sources `lane-cfg.sh` from the repository root.
5. **Minor.** The fake `gh` is under-specified, and the first `pr view` must be
   guarded under `set -e`.
6. **Minor.** The fixture is not hermetic: the global `core.hooksPath`, the
   commit identity and a leaked `GIT_DIR` can all reach it.
7. **Minor.** Nothing checks that `flock` exists in the SDK image. Fix: make
   the suite fail loudly when it is missing.
8. **Minor.** No scenario checks that main is still gated, or the refusal when
   `gh` is missing.
9. **Minor.** Stale text the plan misses:
   - `passes.py:5` and `pre-push:68` still describe the retry loop.
   - LANES.md's report bullet.
   - The brief cites LANES.md:51-57, but the file has 37 lines.
10. **Minor.** The plan does not state the Actions cost. `bootstrap.yml` has no
    draft skip, so every lane push now starts a PR run.
