# Plan: one register row per function path across cfg variants (#37)

**change_class**: hotfix

**doc_tier**: standard

**terms**: none introduced.

**boundaries**:
- limitations:
  - Rust only, in `crates/uorust/src/project.rs` and its tests.
  - No `.github/workflows/**` edit and no template-locked file.
  - No file in the certified scope (`uorust::mir::`, `lift::`, `lex::`;
    `certify.rs:48`), so UE-18 sees no new uncertified translator function.
- non_goals:
  - Changing `Residue::Collision`'s detail text, which lives in `lift.rs:97`
    in the certified scope (audit v1 #4). The cfg predicates are not added to
    it.
  - Deciding `target_*` options from the dump host's `rustc --print cfg`.
    That is a later improvement. A projection without `--mir` must not
    depend on the host.
  - Changing κ for any function that has a single definition.
- exclusions: generated code changes only through its generators
  (`frontier.toml` via `just register`).

This is v2, revised after audit v1 (VETO, `plan-issue-37-cfg-variant-rows.audit-v1.md`).

Issue: UOR-Foundation/UORust#37. Base: `main` eca7ec2c. Branch:
`fix/37-cfg-variant-rows`. One PR, which closes #37.

## Findings this plan rests on

These were read at eca7ec2c and not run.

- A cfg pair whose rows land in the same table already projects to one row:
  `two_functions_of_one_path_share_one_row` (project.rs:6423). There, the
  second `width` takes an `f64`, so its row is residue `Type` from the
  signature.
  - A lift candidate sharing a name becomes `Residue::Collision`
    (project.rs:4021-4030), with `Refusal::Collision` (:4022, :4026).
- `names::stated` (names.rs:2565, called at project.rs:278) already drops a
  variant the dump's `Config` compiles out, with `Refusal::CfgVariant`.
  - It acts only when every variant's `hold` is decided.
  - `Config::dump` (names.rs:64) decides features and `mir::FLAGS`, never
    `unix` or `target_os`, so a platform split keeps both variants.
- `Notes` keeps one map per table, keyed by path (project.rs:98-110). Two
  rows for one path arise only across tables:
  - `stopped` inserts into `effects` without clearing `residue` (:203-205).
  - `record_residue` clears `foreign` but not `effects` (:189-190).
  - The MIR lift removes `residue` and inserts `lifted` without clearing
    `effects` or `foreign` (:4727-4728).
  - So an effect variant beside a residue variant gives two rows and "has
    more than one row" (register.rs:286). lexlean's `acquire_lock` is that
    case: an fs4 lock beside a refusal.
- `pathed` (project.rs:3766-3768) already counts the product definitions of
  each path. The rule at :3798 already stops every definition of a
  multi-definition *trait method* path with `Residue::Collision`, before
  candidacy.
- `kappas` (project.rs:358-367) is a `BTreeMap<path, κ>`. A path with two
  variants gets the κ of whichever variant `all_fns` visits last, so the κ
  depends on source order.
- Path uniqueness carries weight downstream: certify `uncertified` and
  `lost` (certify.rs:3752-3812), `product`, `callees` and the MIR lookup
  (project.rs:4466-4487, 4154), and UE-16 (engine.rs:1294-1366). Keying rows
  by κ alone would miscount the UE-18 ratchet, so path uniqueness stays.

## Open Questions

- Q1 (decided). One row per function path, always.
  - A path whose variants the dump's `Config` decides keeps today's
    behaviour (`names::stated`).
  - A path that still has two or more product definitions is recorded at its
    least claim. It gets one residue row, reason `Collision`, with the
    existing detail (`lift.rs:97`, unchanged), and `Refusal::Collision`. It
    is never effect, foreign or lifted, because the source cannot say which
    body the build or the dump compiled.
  - Mechanism (audit v1 #2, #3, #8):
    - The `pathed` rule at :3798 is extended from trait methods to every
      function. Every definition of such a path is then held back before it
      becomes a lift candidate, so no decl is emitted for it.
    - For every multi-definition path, trait method or not, the rule calls
      `record_residue` with `Residue::Collision` directly, not `ctx.stopped`.
      `stopped` would send an effectful variant to `effects` (:203-205).
    - The rule records one `Refusal::Collision` per path, the same refusal
      :4022/:4026 record today. Its `span` is the first definition's by source
      order, and its `name` is the path's qualified crate path, because the
      LexLean name is not yet computed at :3798. The collision branches
      (:4011-4030) then never see a same-path rival.
    - The set of multi-definition paths is computed once in `project()`, as
      `fn multi_definition_paths(ctx) -> BTreeSet<String>`, from the same
      product-definition count `pathed` makes. It is stored as a field of
      `Notes` (`multi`), which the guarded insert, the `pathed` rule, the MIR
      loop and `kappas` all read.
    - The existing `two_functions_of_one_path_share_one_row` (:6423) stays
      one row, but its reason becomes `Collision` instead of `Type`, and its
      expectation is updated.
    - The MIR residue loop (:4476) skips these paths before
      `callees.insert`, so no MIR translation or decl is made for them.
    - Every `Notes` insert goes through one guarded insert. That covers
      `stopped`, `record_residue` and the foreign insert (:184-205), the
      syntactic lifted insert (:4188), the MIR residue inserts (:4509, :4548,
      :4601) and the MIR lift (:4727-4728).
    - The guarded insert keeps today's precedence instead of letting the last
      insert win:
      - residue over foreign over effect over lifted, as at :183 (a foreign
        insert yields to residue) and :4181-4186 (a lifted insert yields to
        residue, foreign or effect);
      - the MIR lift alone may replace a residue row;
      - a lower insert when a higher row exists is dropped, and a higher
        insert removes the lower rows, so a path never has two;
      - for a multi-definition path, the `Collision` residue is never
        replaced, not even by the MIR lift.
  - No function of uorust or of the fixtures has two product definitions of
    one path today; `just register` confirms this. Only lexlean-style pairs
    change, and none of them is lifted today.
- Q2 (decided). The κ of a multi-definition path is
  `register::kappa(path, &framed)` (register.rs:57-77).
  - To build `framed`: take each definition's `tokens` string, sort the
    strings ascending by bytes, and concatenate
    `format!("{}:{}\n", tokens.len(), tokens)` for each, where `len` is the
    byte length in decimal.
  - Only paths in `Notes::multi` take this branch. A single-definition path
    keeps `kappa(path, tokens)`. Restoring the last-wins κ for multi-definition
    paths (plant b) makes the κ depend on source order again, which
    `variant_order_does_not_change_the_kappa` detects.
  - The length prefix keeps the encoding unambiguous even when a raw string
    carries a newline in its tokens. The κ no longer depends on source order.
  - The κ model's framing (`Kappa::kappaPreimage`, app/src/Kappa.lex.tex) is
    untouched: it still frames one path and one token text.
  - A single-definition path keeps `kappa(path, tokens)` exactly, so for
    every ordinary function incumbent rows, certified manifests and UE-18
    are untouched.
  - Multi-definition paths are never lifted (Q1), so they never meet a
    certified root.
- Q3 (decided, audit v1 #6). UE-16's walker is not changed.
  - No uorust or fixture function has two definitions of one path, so its
    census already matches.
  - Merging its `"{file}: impl {name}"` entries would merge unrelated
    methods.

## Phase 1: the invariant, then the κ

### Affected Files

- `crates/uorust/src/project.rs`:
  - The `pathed` rule (:3798) covers every function (Q1).
  - The MIR residue loop (:4476) skips multi-definition paths.
  - `Notes` gets one guarded insert, used at every insert site Q1 lists.
  - `kappas` (:358) computes a multi-definition path's κ per Q2.
  - Each new function is 40 lines or fewer.
- `frontier.toml` is regenerated by `just register`. No row moves.

### Unit Tests

These go in project.rs's trailing test module and use `frontier_of` and
`rows_of` (project.rs:6267-6305) unless noted.

- `an_effect_and_a_residue_variant_share_one_row`:
  `cfg(unix) fn g() -> u8 { let _ = std::fs::read("x"); 1 }` beside
  `cfg(not(unix)) fn g() -> u8 { 2 }`. It projects with one residue
  `Collision` row for `g`, and fails today with "g has more than one row".
- `a_foreign_and_an_effect_variant_share_one_row`: through
  `resolved_frontier` (:7407) with `serde_json = "1"`, as
  `a_registry_type_a_use_binds_is_a_foreign_row` (:7445) does. One variant
  takes a `serde_json::Value`; the other does I/O. Expect one `Collision`
  row.
- `a_lifting_variant_emits_no_decl`: one variant would lift
  (`fn k() -> u8 { 1 }`) and the other does I/O. The lifting variant comes
  first in the source, the order in which today's code would make it the
  candidate and emit its decl. The test also runs the reverse order.
  - It uses a new test helper, `projection_of(name, files) ->
    BTreeMap<String, Vec<u8>>`. That helper is `frontier_of`'s body,
    returning the whole projection map, because `frontier_of` returns only
    `frontier.toml`.
  - Expect one `Collision` row, no `k` definition in the Behavior module's
    bytes, and `Refusal::Collision` in the admission record the projection
    writes.
- `variant_order_does_not_change_the_kappa`: the same pair in both source
  orders gives the same κ for `g`.
- `a_single_definition_keeps_its_kappa`: a regression check that a plain
  `fn h` has κ `register::kappa(path, tokens)`.
- `the_guarded_insert_keeps_the_precedence`: a unit test of the guarded
  insert on a single-definition path.
  - An effect row, then a lifted insert, leaves the effect row.
  - A residue row, then a foreign insert, leaves the residue.
  - A residue row, then the MIR lift's insert, leaves the lifted row.
  - On a path in `multi`, the MIR lift's insert leaves the `Collision`
    residue.
- `two_functions_of_one_path_share_one_row` still passes.

Plants, each recorded in `TEMPLATE-VERIFICATION.md`:

| Plant | Test that refuses it |
| --- | --- |
| (a) the guarded insert bypassed in `stopped` | `an_effect_and_a_residue_variant_share_one_row` |
| (b) the last-wins κ restored | `variant_order_does_not_change_the_kappa` |
| (c) the `pathed` rule limited to trait methods again | `a_lifting_variant_emits_no_decl` |
| (d) the guarded insert made last-wins | `the_guarded_insert_keeps_the_precedence` |

| (e) the MIR loop's skip (:4476) removed | `a_cfg_pair_reaches_no_mir_translation` |

The MIR loop's skip is load-bearing on #37's own path, and it is tested through
the dump fixture (audit v2.1 #1, option a):

- `crates/uorust/tests/fixtures/mir-path/src/lib.rs` gains one documented
  pair: `#[cfg(unix)] pub fn split(x: u32) -> u32 { x.wrapping_add(1) }`
  beside `#[cfg(not(unix))] pub fn split(x: u32) -> u32 { x }`.
  - The Linux dump compiles one body for it, as lexlean's does for
    `acquire_lock`.
  - It needs no verdict. It is never translated, so the 11 committed digests
    and `just prove-fixture` are unaffected.
- `a_cfg_pair_reaches_no_mir_translation` goes in `crates/uorust/tests/engine.rs`,
  beside the UE-17 tests. It reuses `walk(Default::default(), Trial::All)`
  (engine.rs:1458), which dumps the fixture once per run.
  - `residue_detail(files, "walk::split")` is the `Collision` detail.
  - `src/Behavior.lex.tex` holds no `split` definition, so it was neither
    translated nor declared.
  - The plant that removes the skip fails it, because under `Trial::All` the
    loop would translate and declare `split`.
- Any existing UE-17 assertion that counts the fixture's functions or residue
  rows is updated for the one new path. The PR states the change.

## Definition of Done

- **D1**: A workspace whose functions split across exclusive cfgs projects
  with one register row per path at its least claim, and a κ that does not
  depend on source order.
- **D2**: The Phase 1 changes. `just register` shows no row change for
  uorust, which checks that no uorust function has two product definitions of
  one path. Otherwise a row would move to `Collision`.
- **D3**: `TEMPLATE-VERIFICATION.md` gets a section with the plant table. The
  PR closes #37 and states the corrected cause.
- **D4**: The tests above pass, and each plant fails its test. `just vv` and
  `factory.sh run test` pass in the pinned SDK image.
  - Where practical, `uorust project` also runs on lexlean `release/v0.4`, and
    `acquire_lock`'s row is reported.

## CI Commands

- `cargo test -p uorust --lib project::tests`
- `cargo test -p uorust --test engine`: a regression run only. UE-16 and its
  walker are unchanged.
- `just register`, then `git diff --stat frontier.toml`
- `just vv`, in the pinned SDK image on uor-render
- `FACTORY_HOST=... bash prism-factory/factory.sh run test`

## Audit v1 findings, answered

| Finding | Answered in |
| --- | --- |
| #1 | Findings |
| #2 | Q1 (MIR loop) |
| #3 | Q1 (`pathed` rule) |
| #4 | non_goals, Q1 (detail unchanged) |
| #5 | Q2 (length-prefixed framing); plant (c) replaced |
| #6 | Q3 |
| #7 | foreign test via `resolved_frontier` |
| #8 | Q1 (every insert site) |
| #9 | Q1 and `a_lifting_variant_emits_no_decl` (`Refusal::Collision`) |
