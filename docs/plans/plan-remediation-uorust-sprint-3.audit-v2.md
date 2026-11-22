# Audit v2: plan-remediation-uorust-sprint-3.md (C5)

**Verdict: VETO.** Phase GATE, risk grade L2. Same judge, re-audit, 2026-11-22.

Confirmed:
- The fast-forward-only push protects bot commits. `push-branch.sh` pushes a
  merge that fast-forwards `lane/<n>`.
- `push-base.sh` makes the diff base testable.
- Every plant except (c) is refused by its named scenario as written.
- No workflow or locked file is touched.

Findings:

1. **Major.** The restart after a merge is broken.
   - A non-pruning fetch leaves a stale `origin/lane/<n>`, so the "branch
     absent" test is wrong in exactly that case.
   - `gh pr merge --delete-branch` contradicts "the lane never merges"
     (GOVERNANCE.md:7).
   - Fix: ask the remote (`ls-remote`) and add a restart scenario.
2. **Major.** The plan does not keep the zero-`lsha` (deletion) skip ahead of
   `push-base.sh`, so `git push --delete lane/<n>` could be refused.
3. **Minor.** Scenario 3 needs a new commit, or no push happens and the hook
   never runs.
4. **Minor.** Nothing tests that a `push-base.sh` failure fails the hook.
5. **Minor.** "merge-main.sh already merges it" overclaims: `merge-main.sh` runs
   only on a dispatch. Say who dispatches it, and when the lane merges main.
6. **Minor.** The helper's executable bit is not stated.
7. **Minor.** Q5's cost comparison is imprecise. A push to main ran bootstrap
   on two runners; a PR push runs one.
