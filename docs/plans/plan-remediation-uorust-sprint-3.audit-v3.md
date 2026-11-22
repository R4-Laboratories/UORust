# Audit v3: plan-remediation-uorust-sprint-3.md (C5)

**Verdict: VETO.** Phase GATE, risk grade L2. Same judge, re-audit, 2026-11-22.

Confirmed:
- Scenario 11 refuses plant (j), and scenario 12 refuses plant (k).
- Plants (a)-(h) are refused as in v2.
- No workflow or locked file is touched.

Findings:

1. **Blocker.** Plant (i) is not refused. The script's `fetch --prune` deletes
   the stale local ref, so the plant gives the right answer. Fix: drop
   `--prune` from the script, or define the plant to include it.
2. **Major.** Scenario 10's setup is underspecified. With a reset, it cannot
   tell the script from the plant. Without one, the correct script fails it.
   Fix: merge `lane/3` into `main` with `--no-ff`, delete `lane/3`, and make
   one new commit with no fetch.
3. **Major.** The LANES.md instruction to dispatch `generate.yml` conflicts
   with the Actions budget rule, which allows `workflow_dispatch` only when the
   owner asks. Fix: make the dispatch the owner's action.
4. **Minor.** Scenario 13 assumes the closure keeps the git mode. Fix: also
   test `-x`.
5. **Minor.** A failing `ls-remote` is read as "branch absent". Fix: refuse on
   any exit other than 0 or 2.
