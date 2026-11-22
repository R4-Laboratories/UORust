# Plan: remediation Sprint 4, gate negatives and translator pins (C10, C12)

**change_class**: hotfix

**doc_tier**: standard

**terms**: none introduced.

**boundaries**:
- limitations: Rust, Gherkin and `model/` TOML only. No `.github/workflows/**`
  edit, and no file that `template.lock` pins.
- non_goals:
  - No change to what the translator outputs.
  - No new product row in `uorust::lift::`, `mir::` or `lex::`: UE-18 refuses
    a new uncertified function in `SCOPE` (`certify.rs:48`).
  - No verdict digests, since those need `just prove-fixture` in the SDK.
  - No `bridge::verify` success path, since that needs `lexlean`.
  - No statement equality between register and scenario (Q2).
- exclusions:
  - Generated code changes only through its generators:
    - `crates/certified/**`
    - `crates/uorust/src/certified.rs`
    - `CONFORMANCE.md`, through `check-model --write`
    - `crates/uorust/src/mir/spec.rs`, written by `scripts/mir/fetch-syntax.sh`
  - In `prism-factory/`, only `graph.toml` may be edited by hand.

Parent plan: `docs/plans/plan-remediation-uorust.md` (v14, PASS), sprint table
row 4. Its prerequisite, C7, is merged. Gaps: GAP-TEST-01..05 and
GAP-GATE-05, 06, 08 and 09 in `docs/audits/RESEARCH_BRIEF.md`. Statuses are as
the parent defines them. Repository is Qortara-governed; seal NOT_ESTABLISHED.
This is v2.1. Audit v1 was a VETO (`plan-remediation-uorust-sprint-4.audit-v1.md`); v2 passed
(`plan-remediation-uorust-sprint-4.audit.md`), and its four implementation notes are
folded in here. Each finding is answered where it applies and is listed at the end.

Five PRs, stacked linearly so the brief's status edits and the appended
`TEMPLATE-VERIFICATION.md` sections never conflict. Every PR has base `main`.

| Slice | Branch | Stacked on | Gaps |
|---|---|---|---|
| C10a | `remediation/c10a-model-gates` | `remediation/factory-test-deny` (#59) | GATE-05, 06, 09; TEST-01 (meta, model) |
| C10b | `remediation/c10b-xtask-gates` | C10a | GATE-08; TEST-01 (check-model, audit_deferral, bootstrap) |
| C12a | `remediation/c12a-lift-pins` | C10b | TEST-02 |
| C12b | `remediation/c12b-mir-pins` | C12a | TEST-03 |
| C12c | `remediation/c12c-goldens` | C12b | TEST-04, TEST-05 |

Rules for every slice:

- **R-a. Where tests go.** New tests and test helpers go only in the trailing
  `#[cfg(test)]` module of a file, or in a new module appended at its end.
  - The register keys closures inside impls by source line. The highest such
    keys are `lift.rs:9762`, `mir/link.rs:56`, `bridge.rs:150`, `site.rs:36`
    and `layout.rs:104`, all above the trailing modules. Appending therefore
    renames no row.
  - Test code is never a register row (`ingest.rs:872`, `:1050`;
    `project.rs:213`).
  - In `embed.rs` the trailing module is `platform_tests` (:6762); new tests
    go there.
- **R-a2. The self-projection.** `project.rs:4289-4330` turns every closed
  assertion over a lifted function into an `accept…Root`/`Holds` theorem, so
  new tests over lifted functions change the self-projection. `just uorust`,
  which runs inside `just vv`, must verify them. Every slice is gated on
  `just vv`, not only on a `frontier.toml` diff (audit v1 #5).
- **R-b. Planted text.**
  - Planted source is a one-line, `\n`-escaped literal.
  - Deferral markers ("TODO"-class words, "XXX", "for now") are built with
    `concat!` wherever they appear in a test, a C12 literal or a comment.
  - `TEMPLATE-VERIFICATION.md` prose names a marker indirectly, never
    verbatim, because `audit_deferral` scans root `.md` files (audit v1 #12).
- **R-b2. Test names.** No new test name ends in `_<letters>_<digits>` unless
  it discharges that registered ID. This covers C12's names: say `_by_thirty_two`,
  not `_by_32`, or end on a word (audit v1 #4).
- **R-c. The closure.** No new test reads `template.lock`,
  `template-contract.json` or `.devcontainer/` from the root; the factory
  `test` closure lacks them. Their inputs are planted as literals.
- **R-c2. Fixture reads.** A test reads files under `crates/uorust/tests/fixtures/`
  at runtime (`env!("CARGO_MANIFEST_DIR")`), never through `include_str!`.
  The `rust` set that `lint` and `fmt-check` compile excludes that directory
  (`graph.toml:31-33`) (audit v1 #6).
- **R-d. The register.** A slice that edits product code in conformance,
  model, xtask or uorust runs `just register` and commits `frontier.toml`.
  C10a and C10b do. C12a-c edit test code only, so `just register` must give
  no diff.
- **R-e. Red then green.** Every fix lands with a test that fails on the
  unfixed code, and each plant is recorded in `TEMPLATE-VERIFICATION.md`.
- **R-f. Razor.** Each new gate check is its own function of 40 lines or
  fewer, called from `check_honesty` or `Model::check`. Neither grows by more
  than the calls (audit v1 #13).

## Open Questions

- Q1 (decided). A *register* ID (`model/ids.toml`) matches
  `^[A-Z]{2}-[0-9]{2}$`.
  - All 30 registered IDs match, and `meta.rs:162-165` already assumes this
    form.
  - Ledger and authority IDs are not register IDs and are not checked.
  - One predicate, `repo_model::id_is_well_formed`, lives in `crates/model`.
    `xtask/src/scaffold.rs:85-95` calls it instead of its looser rule.
  - The scaffold refusal at `scaffold.rs:44` becomes "an ID is two uppercase
    letters, a hyphen and two digits, such as CX-01". The `justfile:142`
    example (`CX-01`) already fits.
- Q2 (decided). GATE-09 checks only what main already satisfies:
  - each ID is *tagged* in exactly one scenario;
  - that scenario's suite (the file stem) equals `row.suite`;
  - ledger IDs are unique;
  - a ledger `feature` path resolves under the root.
  Statement equality stays open: UE-15..UE-19's register statements are long
  and their scenario lines are short summaries. The brief marks GATE-09
  PARTLY RESOLVED.
- Q3 (decided). GATE-06 applies R2 as `meta.rs:4-6` writes it: no test
  asserts an open claim.
  - Open IDs are the union of the register's open rows and the ledger's
    `Level::Open` claims.
  - IDs and words are matched as tokens: text is split on characters that are
    not ASCII alphanumeric or `-`, and multi-word `ASSERTIVE` phrases are
    matched as consecutive tokens. This makes `UE-01` distinct from `XUE-01`
    and `UE-010`, and `proves` distinct from `unproven` (audit v1 #10).
  - An open ID is refused when its register or scenario statement, or the
    name of a test that discharges it (`names_id`), holds an assertive token.
  - Tests for open IDs are not forbidden: CM-02 requires one.
- Q4 (decided). GATE-05 registers CM-01..CM-03.
  - Their rows are appended at the end of `model/ids.toml`, because `app/`
    cites its lines 29-107 by κ.
  - They get suite `model`, with `features/suites/model.feature` (one tagged
    scenario per ID, with steps; `runner.rs:31-35` needs no step code).
  - `CONFORMANCE.md` is regenerated.
  - The guard is `claimed_prefixes_are_registered` in `crates/conformance/tests/bdd.rs`,
    which can use `workspace_test_names`. Its prefixes are the two-letter
    alphabetic tails `_[a-z]{2}_[0-9]{2}` of test names, a subset of the
    registered prefixes. It fails on main today, because `cm` is claimed and
    not registered.
- Q5 (decided). `xtask/src/bootstrap.rs` `audit()` becomes
  `audit_with(root, inventory: &[u8])`.
  - `audit()` reads `PRISMPM_SDK_INVENTORY` and calls it.
  - The split is needed only for the refusals after the inventory read
    (`:523-669`). `compare_sdk_inventory` already takes bytes and has tests
    (`:888-899`); they are not duplicated.
- Q6 (decided). C12b pins lowering on hand-written MIR text: `parse::bodies`,
  then `lower(&Cx{..}, ..)`. The MIR text comes from a real dump on the pinned
  toolchain, and the dump command is recorded in a comment.
  - `binary_on` and memory/place cases use `core: None`, as
    `project.rs:4562`'s `Cx` does.
  - `int_intrinsic` is reachable only through
    `intrinsic(link: &CoreLink, ..)` (`lower.rs:5730`, `:5761`, `:5837`). Its
    tests build a `CoreLink` through `core_decls(root)` (`mir/core.rs:985`) over
    a scratch `core/src/intrinsics/mod.rs` of `#[rustc_intrinsic]`
    declarations, as the test at `embed.rs:6767` plants a library (audit v1 #2).
  - Cases that need non-empty `layouts` (raw pointer reads, transmute) are not
    pinned here (audit v1 #2).

## Phase 1: C10a, model and meta-gate refusals

### Affected Files

- `crates/conformance/src/meta.rs`:
  - `fn open_ids(model) -> BTreeSet<String>`, the union in Q3.
  - `fn tokens(text) -> Vec<&str>` (Q3).
  - `fn asserted_open_claims(..)` (GATE-06).
  - `fn scenario_placement(..)` (GATE-09: one tag per ID, suite equals row).
  - `fn ledger_features(root, model)` (GATE-09: each `feature` resolves).
  - Each function is 40 lines or fewer and is called from `check_honesty` (R-f).
  - The old substring checks at `:197`, `:200`, `:220` and `:224` are replaced.
  - The `:170` message literal gets its `\` continuation, which removes its
    runs of spaces.
  - New trailing tests (below).
- `crates/model/src/lib.rs`:
  - `pub fn id_is_well_formed` (Q1).
  - `check_ids` refuses a malformed register ID.
  - New trailing tests.
- `crates/model/src/registry.rs`: `Ledger::check` refuses a duplicate ledger ID.
- `xtask/src/scaffold.rs`:
  - Its `id_is_well_formed` calls the model's predicate.
  - The `:44` message (Q1).
  - Its existing scaffold tests still pass, because `CX-01` and `CX-02` are
    well formed.
- `crates/conformance/tests/bdd.rs`: `claimed_prefixes_are_registered` (Q4).
- `model/ids.toml` (CM rows appended), `features/suites/model.feature`, and
  `CONFORMANCE.md` (regenerated).
- `frontier.toml` (`just register`).
- `docs/audits/RESEARCH_BRIEF.md`:
  - GATE-05 and GATE-06 become RESOLVED.
  - GATE-09 becomes PARTLY RESOLVED (Q2).
  - TEST-01 becomes PARTLY RESOLVED: meta and model are done, xtask follows
    in C10b.
- `TEMPLATE-VERIFICATION.md`: the section "Meta-gate and model refusals that
  are tested".

### Unit Tests

Scratch roots live under `std::env::temp_dir()`, made unique with the pid and
an atomic counter (the `shipped_crate` pattern, `audit.rs:528`), and are
removed at the end. Model tests build `Model` from `toml::from_str` literals,
with no disk.

- `meta.rs`, `every_honesty_refusal_is_reported`: table-driven over a scratch
  root (`model/*.toml`, `features/suites/x.feature`, `README.md`). Each row
  plants one defect and asserts its message:
  - R1: the model does not load (`:79`);
  - R3: no scenario (`:92`);
  - CM-02: a scenario names an unknown ID (`:112`);
  - R3: no steps (`:118`);
  - R2: the tag differs from the register (`:126`);
  - CM-02: a test names an unknown ID (`:170`);
  - R2: an open claim with an assertive word (`:201`);
  - R2: an authority with an assertive word (`:225`).
- GATE-06:
  - `open_ledger_claims_are_scanned`: a ledger `Level::Open` claim whose
    discharging test is named `..._proves_..` is refused. The old code never
    reads the ledger's open claims.
  - `ids_and_words_match_as_tokens`: `UE-01` is not found in a line naming
    `XUE-01` or `UE-010`, and `unproven` is not flagged.
- GATE-09:
  - `an_id_tagged_twice_is_refused`;
  - `a_scenario_outside_its_rows_suite_is_refused`;
  - `an_unresolved_ledger_feature_is_refused`.
- `crates/model/src/lib.rs`:
  - `every_inconsistency_is_refused`: one row per `Inconsistent` message,
    asserting its text. Ten are reached through `Model::check`
    (`registry.rs` `:78`, `:87`, `:94`, `:103`; `lib.rs` `:95`, `:100`, `:106`,
    `:121`, `:124`, `:132`). Two are reached by calling `check_authorities`
    directly (`:148`, and `:142`, which `check()` cannot reach because
    `registry.rs:78` refuses first; audit v1 #9).
  - `a_malformed_id_is_refused`: `ue-01`, `UE-1`, `UEX-01` and `UE01`.
  - `a_duplicate_ledger_id_is_refused`.
- `bdd.rs`, `claimed_prefixes_are_registered`: on the real tree.

Plants (R-e), each failing the test named for it:
- (a) the substring `ASSERTIVE` match (`ids_and_words_match_as_tokens`);
- (b) open IDs from the register only (`open_ledger_claims_are_scanned`);
- (c) no format check (`a_malformed_id_is_refused`);
- (d) no duplicate-ledger check;
- (e) no suite check;
- (f) the CM rows removed (`claimed_prefixes_are_registered`).

## Phase 2: C10b, xtask refusals

### Affected Files

- `xtask/src/audit.rs`:
  - GATE-08: `fn sanctioned(tail) -> bool` takes the last top-level generic
    argument of `Result<..>`, then its last path segment, and compares it
    exactly with `UorustError` or `Residue`. So `crate::Residue` passes.
  - The dead names `NotAProduct`, `ObservedBound` and `KappaError` are
    dropped.
  - Main is unaffected: all 137 shipped `Result<` lines end in `UorustError`,
    and 6 in `Residue`.
- `xtask/src/bootstrap.rs`: `audit_with` (Q5), plus trailing tests.
- `xtask/src/main.rs`: a trailing `#[cfg(test)] mod tests`.
- `frontier.toml` (`just register`).
- `docs/audits/RESEARCH_BRIEF.md`: GATE-08 becomes RESOLVED, and TEST-01
  becomes RESOLVED.
- `TEMPLATE-VERIFICATION.md`: the section "xtask refusals that are tested".

### Unit Tests

- `audit.rs`:
  - `a_non_sanctioned_error_type_is_refused`. Refused:
    `Result<UorustError, String>`, `Result<(), ResidueX>` and
    `Result<(), UorustErrors>`. All three pass under the old `contains`, so
    this test is red then green (audit v1 #8). Passing: `Result<u8, Residue>`,
    `Result<(), crate::Residue>` and `Result<Vec<u8>, UorustError>`.
  - `a_deferral_marker_is_refused`: markers built with `concat!` in a scratch
    crate are refused, and the same marker inside a backtick span is not.
- `bootstrap.rs`:
  - `audit_with_refuses_each_planted_defect`: a scratch root with planted
    policy files and inventory bytes. One row per refusal of `audit_with`
    that the existing tests at `:888-899`, `:995` and `:1082` do not already
    cover, each asserting its message. The rows cover the refusals before the
    inventory read (`:507-520`: a copied wrapper, a missing or non-canonical
    `prismpm.lock`, a mutable image) and those after it (`:523-669`).
    - The planted lock uses schema `/1`, or a platform computed from the
      host, so the row also passes on a Windows host (`compare_sdk_inventory`
      checks the host's platform under `/2`).
  - `audit_policy_files_refusals_are_reported`: only the refusals of
    `:206-295` that `:995` and `:1082` leave untested (audit v1 #12).
- `main.rs`:
  - `a_stale_conformance_is_refused`;
  - `a_missing_conformance_is_refused`.
  - Both call `check_model(&scratch, false)` on a scratch root with `model/`
    and a planted `CONFORMANCE.md`.

Plants:
- (g) the `contains` sanction (`a_non_sanctioned_error_type_is_refused`);
- (h) `audit_deferral` returns `Ok` (`a_deferral_marker_is_refused`);
- (i) check-model never compares the file (`a_stale_conformance_is_refused`).

## Phase 3: C12a, translator pins in `lift.rs`

### Affected Files

- `crates/uorust/src/lift.rs`, trailing `mod tests` only (from `:11608`):
  - About 55 tests.
  - A test helper, `lift_modules(&[(&str, &str)], &Types)`: one `Candidate`
    per (module path, function source), run through `lift_all`, returning
    each function's rendering or its `Residue`. Module paths express
    homonyms.
  - `lift_modules` derives each `Candidate`'s `rust`, `called` and `homonyms`
    from the module paths. `Candidate` carries `imports` and `aliases`
    (`lift.rs:10551-10555`), so alias resolution is pinned too.
- `docs/audits/RESEARCH_BRIEF.md`: GAP-TEST-02 becomes RESOLVED.

### Unit Tests

Each test feeds a function's source through `lift()` (`:11612`), or through
`lift_modules` for the cross-candidate cases. It asserts one LexLean fragment
of the arm, and for each arm that can refuse, the exact `Residue`.

- **Text methods** (`text_method`): len, trim, trim_start, trim_end,
  starts_with, ends_with, replace, lines, split_whitespace, chars, repeat,
  ASCII case, `is_ascii_*`, parse.
- **Integer arms** (`method_typed`, `method_nat_*`, `method_int_*`): the
  checked, saturating and wrapping forms, pow, abs, signum, min, max,
  rem_euclid, and the residue for an unmodelled method.
- **Option and Result** (`wrapped_method`): map, map_or, map_err, and_then,
  filter, ok_or, err, unwrap_or, unwrap_or_else.
- **List combinators** (`combinator`, `comb_*`): map, filter, fold, any, all,
  find, position, sum, count, rev, zip, enumerate.
- **`cast_value`**: widening, narrowing, signed to unsigned.
- **Formatting and comparison**: `write_macro` and `format_macro`, then
  `comparison` over ints, text and enums.
- **`updated`**: a field, a nested field, an enum payload.
- **Cross-candidate**:
  - a caller of a failed function is dropped at the fixpoint;
  - a mutual group lifts;
  - an ill-founded cycle is refused;
  - same-named functions in two modules stay apart;
  - an alias resolves to its target.

One plant per family: change one emitted fragment in the arm, and the
family's test fails.

## Phase 4: C12b, MIR pins

### Affected Files

- `crates/uorust/src/mir/lower.rs`, trailing `mod tests`:
  - `binary_on`: add, sub and mul with overflow checks, shl and shr, signed
    and unsigned comparisons.
  - Memory: deref of a reference, field projection, array index.
  - `int_intrinsic`, through the planted `CoreLink` (Q6): ctpop, ctlz, cttz,
    bswap, rotate_left, unchecked_add.
- `crates/uorust/src/mir/link.rs`: a new end-of-file test module, about 3
  tests on `CoreLink`. Fixture text is read at runtime (R-c2).
- `crates/uorust/src/mir/intrinsic.rs`: a new end-of-file test module,
  `table_keys_are_unique`. Uniqueness only: the table is grouped by meaning
  and lookup is a linear `find` (audit v1 #1, #3).
- `crates/uorust/src/mir/ir.rs`: a new end-of-file test module.
  - The parser keeps an unknown line as kind plus text (`ir.rs:7-8`).
  - Every `spec` kind round-trips through `mir::coverage::report()`.
- `docs/audits/RESEARCH_BRIEF.md`: GAP-TEST-03 becomes RESOLVED, except
  layout-dependent lowering (raw pointer reads, transmute), which stays open.

### Unit Tests

As listed, with one plant per family.

## Phase 5: C12c, goldens and texts

### Affected Files

- `crates/uorust/src/embed.rs`, trailing `platform_tests`:
  `embed_project_is_byte_stable`.
  - It runs `embed_project("core", &[], BTreeMap::new(), MAX_FILE_BYTES)` and
    pins the sorted path list and each file's sha256 in an inline table.
  - A comment says to regenerate the table by running the test and copying
    the table its failure prints.
- `crates/uorust/src/bridge.rs`, trailing tests:
  - `project_is_byte_stable`, over the core fixture's embed output;
  - the refusals of `verify` that come before `lexlean` runs: a missing
    `STATE` file and malformed state JSON (`:936-941`). They do not depend on
    PATH (audit v1 #7).
- `crates/uorust/src/layouts.rs`, trailing tests: a write-and-read round trip
  of `tests/fixtures/layouts/sample.json`, read at runtime (R-c2).
- `crates/uorust/tests/cli.rs`:
  - `layouts_of_no_aggregate_ask_for_nothing_ue_19` also byte-compares the
    empty `layouts.json`;
  - new pins of the `uorust: ` prefix, a malformed `--link`, and project and
    check stdout on the thermostat fixture.
  - The absent-manifest pin already exists (`tests/certify.rs:195`) and is
    not added again.
- `crates/uorust/src/error.rs`, trailing tests: `every_error_reads_as_documented`,
  table-driven over the 12 variants, each `assert_eq!` on `to_string()`.
- `docs/audits/RESEARCH_BRIEF.md`:
  - GAP-TEST-04 becomes RESOLVED for embed, bridge project and layouts; the
    `bridge::verify` success path stays open as SDK-only.
  - GAP-TEST-05 becomes RESOLVED.

### Unit Tests

As listed. Plants: one changed byte in an embed output, one changed word in an
error's text, one changed CLI prefix. Each fails its test.

## Definition of Done

### Deliverable: C10a, C10b

- **D1**: Every refusal named in GAP-TEST-01 for the slice's files has a test
  that plants it and asserts its text. The GATE gaps close as Q1-Q5 state.
- **D2**: The Phase 1 and Phase 2 changes, `just register` and
  `check-model --write`. New checks follow R-f.
- **D3**: The brief's statuses with file:line evidence, the
  `TEMPLATE-VERIFICATION.md` sections, and the PR bodies with `vv`.
- **D4**: The tests listed pass, and each of plants (a)-(i) fails its test.
  `just vv` passes, and so does `factory.sh run test` (with a `FACTORY_HOST`
  built in the SDK image, after #59).

### Deliverable: C12a, C12b, C12c

- **D1**: The paths listed for TEST-02..05 fail a test when their output
  changes.
- **D2**: Test-only code in trailing modules (R-a), and `just register` gives
  no diff.
- **D3**: The brief's statuses and the plant tables.
- **D4**: The tests pass, each family's plant fails, and `just vv` (including
  `just uorust`, R-a2) and the factory `test` closure pass.

## CI Commands

- `cargo test -p repo-model -p repo-conformance -p xtask`: C10a and C10b.
- `cargo test -p uorust --lib` and `cargo test -p uorust --test cli`: C12.
- `just register`, then `git diff --exit-code frontier.toml`: no diff for C12.
- `cargo xtask check-model`: `CONFORMANCE.md` is current (C10a).
- `just vv`, in the pinned SDK image on uor-render.
- `FACTORY_HOST=... bash prism-factory/factory.sh run test`: the closure.

## Audit v1 findings, answered

| Finding | Answered in |
|---|---|
| #1 | Phase 4: `table_keys_are_unique` checks uniqueness only |
| #2 | Q6: a planted `CoreLink`; layout-dependent cases cut |
| #3 | Phase 4: the vendored-declarations test is cut |
| #4 | Q4: the test moves to `bdd.rs` and uses two-letter alphabetic tails; R-b2 |
| #5 | R-a2 |
| #6 | R-c2 |
| #7 | Phase 5: only refusals before `lexlean` runs |
| #8 | Phase 2: plants that pass the old check |
| #9 | Phase 1: `check_authorities` called directly |
| #10 | Q3: tokens; examples `UE-01`, `XUE-01` and `UE-010` |
| #11 | Q1 (register IDs only, `scaffold.rs:44`), Q2 ("tagged"), Q4 (CM rows appended) |
| #12 | Q5 rationale; the overlap removed; "vv counts" removed; `lift_modules`; the `certify.rs` pin reused; R-b |
| #13 | R-f; C10 split into C10a and C10b |
