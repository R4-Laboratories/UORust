# Audit: plan-remediation-uorust-sprint-4.md, confirming round

**Verdict: PASS.** Phase GATE, risk grade L2. Same judge, re-audit of v2,
2026-11-22.

Checked against the code:
- **v1 #1:** the intrinsic table's 40 keys are unique.
- **v1 #2:** `core_decls(root)` (`mir/core.rs:985`) reads a library directory,
  so a planted `CoreLink` is feasible.
- **v1 #3 to #7, #9, #10, #13:** fixed.
- **v1 #8:** every non-test `Result<` line ends in exactly `UorustError` or
  `Residue`, and all three new plants pass the old check.
- **Prefix test:** it fails today on `cm` and passes once CM is registered.

Implementation notes (answered in v2.1):
1. Also plant the bootstrap refusals before the inventory read
   (`:507-520`), or C10b overclaims.
2. `compare_sdk_inventory` checks the host's platform against schema `/2`.
   Plant schema `/1`, or compute the platform.
3. `Candidate` carries `imports` and `aliases` (`lift.rs:10551-10555`), so the
   alias case can be pinned. Homonyms are set through `rust`, `called` and
   `homonyms`.
4. `:148` is also reachable through `check()`.
