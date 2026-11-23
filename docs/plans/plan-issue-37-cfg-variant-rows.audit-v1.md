# Audit v1: plan-issue-37-cfg-variant-rows.md

**Verdict: VETO.** Independent read-only judge, 2026-11-22. Citations
confirmed at eca7ec2c.

1. **Low.** The root cause is right: rows come from separate tables for one
   path. But in `two_functions_of_one_path_share_one_row` the row is residue
   `Type`, not `Collision`.
2. **High.** Forcing residue sends multi-variant paths into the MIR residue
   loop (:4476). Their decls and `callees` are emitted before the row insert
   (:4721-4724, :4529-4538). Fix: skip them before `callees.insert`.
3. **Medium.** A variant from the syntactic lift still becomes a candidate,
   and its decl is emitted. Fix: extend the `pathed` rule at :3798 to every
   function, so it is stopped before candidacy.
4. **High.** Naming cfg predicates in `Collision`'s detail edits lift.rs:97,
   which is inside the certified scope. Fix: keep the existing detail.
5. **Medium.** The Q2 κ has no framing. A single input hashes to `kappa()`
   itself, so plant (c) cannot fail. Fix: frame it explicitly, and don't rely
   on that plant.
6. **Medium.** The UE-16 walker change would merge unrelated
   `"{file}: impl {name}"` entries. Fix: drop it.
7. **Medium.** `frontier_of` has no dependencies, so the foreign test is
   infeasible there. Fix: use `resolved_frontier` with `serde_json` (:7407,
   :7445).
8. **Medium.** These insert sites were missed: :4188, :4509, :4548, :4601.
9. **Low.** The plan doesn't say which refusal an undecided pair records
   (`Refusal::Collision`, :4022/:4026). Fix: state it and pin it in a test.
