//! The honesty meta-gate (R2).
//!
//! Three levels only mean something if the suite respects them, and nothing in
//! the arithmetic can enforce that. What can is a check on the *names* and the
//! *prose*: an `open` claim that a test asserts, or a `some-true` authority
//! that the README presents as this repository's own result, is exactly the
//! blurring of registers the discipline exists to prevent.
//!
//! The gate is deliberately about language, because that is where the failure
//! mode lives. Nobody sets out to claim they proved an upstream theorem; they
//! write "proves" where they meant "is evidence for", and six months later the
//! sentence is load-bearing.

use std::collections::BTreeSet;
use std::path::Path;

use repo_model::{Level, Model};

use crate::runner::{Scenario, SuiteReport};

/// What the meta-gate found.
#[derive(Clone, Debug, Default)]
pub struct HonestyReport {
    /// Every problem, each naming the rule it breaks.
    pub violations: Vec<String>,
    /// How many registered IDs were checked.
    pub ids_checked: usize,
    /// How many scenarios were read.
    pub scenarios_checked: usize,
    /// Distances to requirements: measured and reported as open claims,
    /// never violations. Today the lift register's (`frontier.toml`) functions
    /// that are not lifted yet, against the requirement that every function
    /// of product code lifts (threshold 0).
    pub open: Vec<String>,
}

impl HonestyReport {
    /// Did everything hold?
    pub fn is_clean(&self) -> bool {
        self.violations.is_empty()
    }
}

/// Words that assert a claim as established.
///
/// A `build` claim may use them --- it *is* evidence, constructed here. An
/// `open` claim may not, because it is a measurement, and a `some-true` claim
/// may not, because it belongs to someone else.
const ASSERTIVE: &[&str] = &[
    "proves",
    "proven",
    "proof that",
    "guarantees",
    "establishes",
    "demonstrates that",
    "shows that",
    "confirms",
];

/// Whether the test name `test` discharges the ID whose slug is `slug`: the
/// name, after its last `::`, is the slug or ends in `_` and the slug. Without
/// the boundary `due_1` would discharge `UE-1`.
fn names_id(test: &str, slug: &str) -> bool {
    let name = test.rsplit("::").next().unwrap_or(test);
    name == slug || name.ends_with(&format!("_{slug}"))
}

/// Run the meta-gate.
///
/// `root` is the repository root. `tests` are the test names collected from the
/// workspace, which the caller gathers because it knows how to run `cargo`.
pub fn check_honesty(root: &Path, tests: &BTreeSet<String>) -> std::io::Result<HonestyReport> {
    let mut report = HonestyReport::default();
    let model = match Model::load(&root.join("model")) {
        Ok(m) => m,
        Err(e) => {
            report
                .violations
                .push(format!("R1: the model does not load: {e}"));
            return Ok(report);
        }
    };
    let suites: SuiteReport = crate::runner::scenarios_in(&root.join("features/suites"))?;
    report.scenarios_checked = suites.scenarios.len();
    report.ids_checked = model.ids.id.len();

    let scenario_ids = suites.ids();

    // R3, CM-02: every registered ID has a scenario, and a test named for it.
    for row in &model.ids.id {
        if !scenario_ids.contains(row.id.as_str()) {
            report.violations.push(format!(
                "R3: {} is registered but has no scenario in features/suites/. Every \
                 capability begins as a Gherkin scenario.",
                row.id
            ));
        }
        let slug = row.id.to_lowercase().replace('-', "_");
        if !tests.iter().any(|t| names_id(t, &slug)) {
            report.violations.push(format!(
                "CM-02: {} is registered but no test name is `{slug}` or ends in `_{slug}`. A claim with \
                 no test is an assertion.",
                row.id
            ));
        }
    }

    // CM-02, the other direction: every scenario names a registered ID.
    for s in &suites.scenarios {
        if model.ids.get(&s.id).is_none() {
            report.violations.push(format!(
                "CM-02: scenario `{}` in {} names `{}`, which is not in the register.",
                s.statement, s.suite, s.id
            ));
        }
        if s.steps.is_empty() {
            report.violations.push(format!(
                "R3: scenario `{}` in {} has no steps. There are no pending steps.",
                s.statement, s.suite
            ));
        }
        // R2: the scenario's tag must agree with the register.
        if let Some(row) = model.ids.get(&s.id) {
            if s.level != row.level.as_str() {
                report.violations.push(format!(
                    "R2: {} is tagged `{}` in {} but `{}` in the register.",
                    s.id,
                    s.level,
                    s.suite,
                    row.level.as_str()
                ));
            }
        }
    }

    // CM-02, the third direction: every ID a *test* names is registered.
    //
    // Without this the register can be a subset of what the suite claims: a test
    // called `..._ct_04` looks like it discharges `CT-04`, but if `CT-04` is not
    // a row then nothing checks it has a scenario and `CONFORMANCE.md` does not
    // list it. Three IDs were in exactly that state --- `CK-08`, `CT-04`, and
    // `CT-05` --- with passing tests and no register rows, which is a claim made
    // by a name and by nothing else.
    //
    // Only prefixes the register already uses are checked, so a test whose name
    // merely happens to end in two letters and two digits is not a claim.
    let prefixes: BTreeSet<String> = model
        .ids
        .id
        .iter()
        .filter_map(|r| r.id.split('-').next().map(str::to_lowercase))
        .collect();
    for name in tests {
        let Some(tail) = name.rsplit("::").next() else {
            continue;
        };
        let parts: Vec<&str> = tail.rsplitn(3, '_').collect();
        if parts.len() < 3 {
            continue;
        }
        let (digits, letters) = (parts[0], parts[1]);
        if digits.len() != 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if letters.len() != 2 || !prefixes.contains(letters) {
            continue;
        }
        let id = format!("{}-{digits}", letters.to_uppercase());
        if model.ids.get(&id).is_none() {
            report.violations.push(format!(
                "CM-02: test `{name}` names `{id}`, which is not in the register. An ID \
                 that exists only in a test name has no scenario and no row in \
                 CONFORMANCE.md."
            ));
        }
    }

    // R2: an `open` claim must not be asserted as established, anywhere, and
    // a `some-true` authority is reproduced, not established here.
    let open = open_ids(&model);
    open_in_docs(root, &open, &mut report);
    open_in_claims(&model, &suites, tests, &open, &mut report);
    authorities_in_docs(root, &model, &mut report);
    // R3: each ID is one scenario, in its row's suite; a ledger feature exists.
    scenario_placement(&model, &suites, &mut report);
    ledger_features(root, &model, &mut report);

    // An open claim: the excess of the lift register over the requirement
    // that every function of product code lifts. The gate is UE-16 (no lifted
    // κ turns unlifted); this number is a distance, not a gate.
    if let Ok(text) = std::fs::read_to_string(root.join("frontier.toml")) {
        let rows = |table: &str| {
            let head = format!("[[{table}]]");
            text.lines().filter(|l| l.trim() == head).count()
        };
        let (residue, foreign, effect) = (rows("residue"), rows("foreign"), rows("effect"));
        let unlifted = residue + foreign + effect;
        report.open.push(format!(
            "UE-16, requirementEveryFunctionLifted: {unlifted} of {} functions of product code \
             are not lifted yet (residue {residue}, foreign {foreign}, effect {effect}); \
             measureUnliftedFunctions has threshold 0, so the excess is {unlifted}",
            unlifted + rows("lifted")
        ));
    }

    Ok(report)
}

/// The tokens of `text`, lowercased: maximal runs of ASCII alphanumerics and
/// `-`. `UE-01` is one token, distinct from `XUE-01` and `UE-010`, and a
/// snake_case test name splits into its words.
fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether `text` names `id` as a whole token.
fn mentions(text: &str, id: &str) -> bool {
    let id = id.to_lowercase();
    tokens(text).contains(&id)
}

/// The first word or phrase of [`ASSERTIVE`] that `text` holds as whole,
/// consecutive tokens: `proves` is found in `x_proves_y`, not in `unproven`.
fn assertive(text: &str) -> Option<&'static str> {
    let words = tokens(text);
    ASSERTIVE.iter().copied().find(|phrase| {
        let want: Vec<&str> = phrase.split(' ').collect();
        words
            .windows(want.len())
            .any(|w| w.iter().zip(&want).all(|(a, b)| a == b))
    })
}

/// Every `open` claim: the register's open rows and the ledger's open claims.
fn open_ids(model: &Model) -> BTreeSet<String> {
    let register = model.ids.id.iter().filter(|r| r.level == Level::Open);
    let ledger = model.ledger.claim.iter().filter(|c| c.level == Level::Open);
    register
        .map(|r| r.id.clone())
        .chain(ledger.map(|c| c.id.clone()))
        .collect()
}

/// R2: no line of the documents that names an `open` claim asserts it.
fn open_in_docs(root: &Path, open: &BTreeSet<String>, report: &mut HonestyReport) {
    for doc in [
        "README.md",
        "CONFORMANCE.md",
        "VERIFICATION.md",
        "ANALYSIS.md",
    ] {
        let Ok(text) = std::fs::read_to_string(root.join(doc)) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            for id in open.iter().filter(|id| mentions(line, id)) {
                if let Some(word) = assertive(line) {
                    report.violations.push(format!(
                        "R2: {doc}:{}: `{id}` is an `open` claim --- measured and reported, \
                         never asserted --- but this line says `{word}`.\n    {}",
                        i + 1,
                        line.trim()
                    ));
                }
            }
        }
    }
}

/// R2: no test asserts an `open` claim: neither the claim's own statement (in
/// the register, the ledger or its scenario) nor the name of a test that
/// discharges it holds an assertive word.
fn open_in_claims(
    model: &Model,
    suites: &SuiteReport,
    tests: &BTreeSet<String>,
    open: &BTreeSet<String>,
    report: &mut HonestyReport,
) {
    for id in open {
        let register = model.ids.get(id).map(|r| r.statement.as_str());
        let ledger = model.ledger.get(id).map(|c| c.statement.as_str());
        let scenarios = suites.scenarios.iter().filter(|s| &s.id == id);
        let statements = register
            .into_iter()
            .chain(ledger)
            .chain(scenarios.map(|s| s.statement.as_str()));
        for statement in statements {
            if let Some(word) = assertive(statement) {
                report.violations.push(format!(
                    "R2: `{id}` is an `open` claim, but its statement says `{word}`: {statement}"
                ));
            }
        }
        let slug = id.to_lowercase().replace('-', "_");
        for test in tests.iter().filter(|t| names_id(t, &slug)) {
            if let Some(word) = assertive(test) {
                report.violations.push(format!(
                    "R2: test `{test}` discharges the `open` claim `{id}`, but its name says \
                     `{word}`. A measurement is reported, never asserted."
                ));
            }
        }
    }
}

/// R2: a `some-true` authority is cited, never asserted as established here.
fn authorities_in_docs(root: &Path, model: &Model, report: &mut HonestyReport) {
    for doc in ["README.md", "CONFORMANCE.md"] {
        let Ok(text) = std::fs::read_to_string(root.join(doc)) else {
            continue;
        };
        for (i, line) in text.lines().enumerate() {
            for authority in &model.authorities.authority {
                if !mentions(line, &authority.id) {
                    continue;
                }
                if let Some(word) = assertive(line) {
                    report.violations.push(format!(
                        "R2: {doc}:{}: `{}` is cited, not established here, but this line \
                         says `{word}`.\n    {}",
                        i + 1,
                        authority.id,
                        line.trim()
                    ));
                }
            }
        }
    }
}

/// R3: each registered ID is tagged in exactly one scenario, and that
/// scenario lives in the suite its row names.
fn scenario_placement(model: &Model, suites: &SuiteReport, report: &mut HonestyReport) {
    for row in &model.ids.id {
        let tagged: Vec<&Scenario> = suites.scenarios.iter().filter(|s| s.id == row.id).collect();
        if tagged.len() > 1 {
            let files: Vec<&str> = tagged.iter().map(|s| s.suite.as_str()).collect();
            report.violations.push(format!(
                "R3: {} is tagged in {} scenarios (suites {}); one ID is one scenario.",
                row.id,
                tagged.len(),
                files.join(", ")
            ));
        }
        for scenario in tagged.iter().filter(|s| s.suite != row.suite) {
            report.violations.push(format!(
                "R3: {} is registered in suite `{}` but its scenario is in {}.feature.",
                row.id, row.suite, scenario.suite
            ));
        }
    }
}

/// R3: the Gherkin file a ledger claim names exists, from the root or from
/// `features/suites/`.
fn ledger_features(root: &Path, model: &Model, report: &mut HonestyReport) {
    for claim in &model.ledger.claim {
        let Some(feature) = &claim.feature else {
            continue;
        };
        let found = [
            root.join(feature),
            root.join("features/suites").join(feature),
        ]
        .iter()
        .any(|p| p.is_file());
        if !found {
            report.violations.push(format!(
                "R3: ledger claim {} names feature `{feature}`, which is not a file.",
                claim.id
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The gate's own vocabulary check must be able to fire, or every clean
    /// run above means nothing.
    #[test]
    fn the_assertive_vocabulary_is_recognised() {
        for word in ASSERTIVE {
            let line = format!("CG-01 {word} the exponent is one");
            assert_eq!(assertive(&line), Some(*word), "{word} must be recognised");
        }
        // And an honest sentence about an open claim does not trip it.
        let honest = "CG-01 reports the fitted exponent with its confidence interval";
        assert_eq!(assertive(honest), None);
    }

    #[test]
    fn names_id_needs_an_underscore_boundary() {
        assert!(!names_id("due_1", "ue_1"));
        assert!(!names_id("m::due_1", "ue_1"));
        assert!(names_id("ue_1", "ue_1"));
        assert!(names_id("x_ue_1", "ue_1"));
        assert!(names_id("m::x_ue_1", "ue_1"));
    }

    /// A scratch repository root holding `files`, removed when dropped.
    struct Scratch(std::path::PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const IDS: &str = "spec = \"t/1\"\n[[id]]\nid = \"XX-01\"\nlevel = \"build\"\nsuite = \"x\"\nstatement = \"a thing holds\"\n";
    const LEDGER: &str = "spec = \"t/1\"\nclaim = []\n";
    const AUTHORITIES: &str = "spec = \"t/1\"\nauthority = []\n";
    const FEATURE: &str =
        "Feature: x\n  @XX-01 @build\n  Scenario: a thing holds\n    Given a thing\n";
    const TEST: &str = "m::a_thing_xx_01";

    /// The clean scratch model with the files of `over` replaced or added.
    fn scratch(over: &[(&str, &str)]) -> Scratch {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("meta-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let base = [
            ("model/ids.toml", IDS),
            ("model/ledger.toml", LEDGER),
            ("model/authorities.toml", AUTHORITIES),
            ("features/suites/x.feature", FEATURE),
        ];
        for (path, text) in base.iter().chain(over) {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dir");
            std::fs::write(path, text).expect("scratch file");
        }
        Scratch(root)
    }

    /// A planted defect: what it is, the files it replaces, the test names,
    /// and the words its violation must hold.
    type Row<'a> = (&'a str, Vec<(&'a str, &'a str)>, Vec<&'a str>, &'a str);

    fn violations(over: &[(&str, &str)], tests: &[&str]) -> Vec<String> {
        let root = scratch(over);
        let tests = tests.iter().map(|t| t.to_string()).collect();
        check_honesty(&root.0, &tests)
            .expect("the gate runs")
            .violations
    }

    /// The scratch model is clean, so each row below fails for its plant alone.
    #[test]
    fn the_scratch_model_is_clean() {
        assert_eq!(violations(&[], &[TEST]), Vec::<String>::new());
    }

    /// Every refusal of the meta-gate, planted once, is reported in its words.
    #[test]
    fn every_honesty_refusal_is_reported() {
        let open_ids = "spec = \"t/1\"\n[[id]]\nid = \"XX-01\"\nlevel = \"open\"\nsuite = \"x\"\nstatement = \"a thing is measured\"\n";
        let open_feature =
            "Feature: x\n  @XX-01 @open\n  Scenario: a thing is measured\n    Given a thing\n";
        let authority = "spec = \"t/1\"\n[[authority]]\nid = \"AU-01\"\nname = \"a\"\ncitation = \"c\"\nchecksum = \"none\"\nchecksum_reason = \"r\"\nstatement = \"s\"\n";
        let rows: Vec<Row> = vec![
            ("R1", vec![("model/ids.toml", "not [ toml")], vec![TEST], "R1: the model does not load"),
            ("no scenario", vec![("features/suites/x.feature", "Feature: x\n")], vec![TEST], "R3: XX-01 is registered but has no scenario"),
            ("unknown scenario ID", vec![("features/suites/x.feature", "Feature: x\n  @XX-01 @build\n  Scenario: a thing holds\n    Given a\n  @XX-02 @build\n  Scenario: another\n    Given b\n")], vec![TEST], "names `XX-02`, which is not in the register"),
            ("no steps", vec![("features/suites/x.feature", "Feature: x\n  @XX-01 @build\n  Scenario: a thing holds\n")], vec![TEST], "has no steps"),
            ("tag differs", vec![("features/suites/x.feature", "Feature: x\n  @XX-01 @open\n  Scenario: a thing holds\n    Given a\n")], vec![TEST], "R2: XX-01 is tagged `open`"),
            ("unknown test ID", vec![], vec![TEST, "m::other_xx_09"], "test `m::other_xx_09` names `XX-09`"),
            ("asserted open claim", vec![("model/ids.toml", open_ids), ("features/suites/x.feature", open_feature), ("README.md", "XX-01 proves the bound\n")], vec![TEST], "`XX-01` is an `open` claim"),
            ("asserted authority", vec![("model/authorities.toml", authority), ("README.md", "AU-01 proves it\n")], vec![TEST], "`AU-01` is cited, not established here"),
        ];
        for (what, over, tests, want) in rows {
            let found = violations(&over, &tests);
            assert!(
                found.iter().any(|v| v.contains(want)),
                "{what}: want `{want}` in {found:?}"
            );
        }
    }

    /// GATE-06: an `open` claim of the ledger is scanned too, and the name of
    /// a test that discharges an open claim may not assert it.
    #[test]
    fn open_ledger_claims_are_scanned() {
        let ledger = "spec = \"t/1\"\n[[claim]]\nid = \"OPEN-X\"\nlevel = \"open\"\nstatement = \"the rate is measured\"\n";
        let found = violations(
            &[("model/ledger.toml", ledger)],
            &[TEST, "m::it_proves_open_x"],
        );
        assert!(
            found
                .iter()
                .any(|v| v.contains("discharges the `open` claim `OPEN-X`")),
            "{found:?}"
        );
        let asserted = "spec = \"t/1\"\n[[claim]]\nid = \"OPEN-X\"\nlevel = \"open\"\nstatement = \"this proves the rate\"\n";
        let found = violations(&[("model/ledger.toml", asserted)], &[TEST]);
        assert!(
            found
                .iter()
                .any(|v| v.contains("its statement says `proves`")),
            "{found:?}"
        );
    }

    /// GATE-06: IDs and words are tokens, not substrings.
    #[test]
    fn ids_and_words_match_as_tokens() {
        assert!(mentions("see `XX-01`: yes", "XX-01"));
        assert!(!mentions("see XUE-01", "UE-01"));
        assert!(!mentions("see UE-010", "UE-01"));
        assert_eq!(assertive("it is unproven"), None);
        assert_eq!(assertive("this proves it"), Some("proves"));
        assert_eq!(assertive("a proof that holds"), Some("proof that"));
        assert_eq!(assertive("m::rate_proves_the_bound"), Some("proves"));
        assert_eq!(assertive("the proof holds; that is all"), None);
    }

    /// GATE-09: one ID is one scenario, in the suite its row names.
    #[test]
    fn an_id_tagged_twice_is_refused() {
        let twice = "Feature: x\n  @XX-01 @build\n  Scenario: a thing holds\n    Given a\n  @XX-01 @build\n  Scenario: a thing holds again\n    Given b\n";
        let found = violations(&[("features/suites/x.feature", twice)], &[TEST]);
        assert!(
            found
                .iter()
                .any(|v| v.contains("XX-01 is tagged in 2 scenarios")),
            "{found:?}"
        );
    }

    #[test]
    fn a_scenario_outside_its_rows_suite_is_refused() {
        let root = scratch(&[(
            "features/suites/y.feature",
            FEATURE.replace("Feature: x", "Feature: y").as_str(),
        )]);
        std::fs::remove_file(root.0.join("features/suites/x.feature")).expect("moved");
        let tests = BTreeSet::from([TEST.to_string()]);
        let found = check_honesty(&root.0, &tests).expect("runs").violations;
        assert!(
            found
                .iter()
                .any(|v| v.contains("registered in suite `x` but its scenario is in y.feature")),
            "{found:?}"
        );
    }

    /// GATE-09: a ledger claim's feature resolves to a file.
    #[test]
    fn an_unresolved_ledger_feature_is_refused() {
        let ledger = "spec = \"t/1\"\n[[claim]]\nid = \"B-1\"\nlevel = \"build\"\nstatement = \"s\"\nfeature = \"none.feature\"\n";
        let found = violations(&[("model/ledger.toml", ledger)], &[TEST]);
        assert!(
            found
                .iter()
                .any(|v| v.contains("names feature `none.feature`")),
            "{found:?}"
        );
        let resolved = ledger.replace("none.feature", "x.feature");
        assert_eq!(
            violations(&[("model/ledger.toml", &resolved)], &[TEST]),
            Vec::<String>::new()
        );
    }
}
