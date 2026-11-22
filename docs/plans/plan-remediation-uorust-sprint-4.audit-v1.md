# Audit v1: plan-remediation-uorust-sprint-4.md

**Verdict: VETO.** Phase GATE, risk grade L2. Independent read-only judge,
2026-11-22.

Confirmed:
- Q3's premise holds: model, xtask and conformance are outside UE-18's scope.
- `model.feature` needs no step runner.
- No README or `app/` file lists every ID.
- All 30 registered IDs match `XX-NN`, each scenario's suite matches its row,
  and each ID has exactly one tag.
- Every planned test input lies inside the `test` closure.

Findings:
1. **Blocker.** `intrinsic.rs` `TABLE` is grouped by meaning, not sorted.
   Assert uniqueness only.
2. **Blocker.** `int_intrinsic` is reachable only through
   `intrinsic(link: &CoreLink)`, which needs `cx.core = Some(link)`. Plant a
   `CoreLink` from a one-line `#[rustc_intrinsic]` declaration, as
   `embed.rs:6776` does.
3. **Major.** There are no vendored core intrinsic declarations, so the test
   against them breaks R-c. Cut it, or use the planted declarations.
4. **Major.** The workspace test census lives in `bdd.rs`, not `meta.rs`. The
   prefix-subset test would also trip on C12's `_by_32`-style names. Require
   two-letter alphabetic tails, and give C12 a naming rule.
5. **Major.** R-a misses the self-projection: assertions over lifted
   functions become `Holds` theorems (`project.rs:4289-4330`) that
   `lexlean verify` must pass. Gate every slice on `just uorust`.
6. **Major.** The `rust` set, which `lint` and `fmt-check` read, excludes
   `crates/uorust/tests/fixtures/`. Read fixtures at runtime rather than with
   `include_str!`.
7. **Major.** The SDK has `lexlean` on PATH, so the "lexlean absent" text
   depends on the environment. Pin only the refusals before lexlean runs.
8. **Minor.** Two of the GATE-08 plants are already refused today. Plant
   `Result<UorustError, String>` and `Result<(), crate::Residue>`.
9. **Minor.** `lib.rs:142` is unreachable through `check()`. Call
   `check_authorities` directly.
10. **Minor.** Snake-case test names need tokenizing on non-alphanumerics, and
    the `UE-1` example is malformed under Q1.
11. **Minor.** Say "tag". Exclude `AUTH-` and `OPEN-` ledger IDs from the
    format rule. Append the CM rows at the end of `ids.toml`, which `app/`
    cites by line. Update `scaffold.rs:44` and the Justfile example.
12. **Minor.**
    - Q5's rationale is weak.
    - The policy-file test overlaps existing tests.
    - "`vv` counts tests" is false.
    - `lift_many` can't express aliases.
    - The absent-manifest pin lives in `tests/certify.rs`.
    - R-b must also cover C12 literals and the prose in
      `TEMPLATE-VERIFICATION.md`.
13. **Minor.** Keep each new check at 40 lines or fewer, and split C10 into
    C10a (model and meta) and C10b (xtask).
