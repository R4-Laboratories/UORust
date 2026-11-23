# Audit: plan-issue-37-cfg-variant-rows.md, confirming round

**Verdict: PASS.** Same independent read-only judge, 2026-11-22, on v2.2,
after VETOs on v1, v2 and v2.1. No finding from those rounds is outstanding.

Checked:
- `walk(Default::default(), Trial::All)` (engine.rs:1456-1464) dumps
  `tests/fixtures/mir-path` live, and `residue_detail` (:1467) reads its
  residue rows.
- The fixture pair `split` reaches the MIR loop's skip on any host, as
  lexlean's `acquire_lock` does.
- Plant (e), removing the skip, fails `a_cfg_pair_reaches_no_mir_translation`.
  The test asserts the decl, not only the row.
- The committed verdict digests and `just prove-fixture` are unchanged.
- Plants (a) to (e) are independent.

Left to the implementer:
- Show that plant (e) fails. If `Trial::All` does not admit `split` on the
  host, use bodies the fixture already admits.
- Match the "no `split` definition" assertion against the LexLean name the
  MIR path would give it (project.rs:4497-4506), not a bare substring.
