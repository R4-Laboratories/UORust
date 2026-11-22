//! Typed registries parsed from `model/*.toml`.
//!
//! The model is authored once and has exactly one source (R1): the conformance
//! ID register, the claim ledger, and the authorities this repository cites.
//! `CONFORMANCE.md` is generated from it by [`codegen`], so a claim cannot exist
//! in the documentation without a ledger row, or in the ledger without appearing
//! in the documentation.
//!
//! This crate is build-time and CI infrastructure. It is not a dependency of
//! any shipped crate, and it may use `std`.

#![deny(missing_docs)]

pub mod codegen;
pub mod registry;

pub use registry::{Authorities, AuthorityRow, Claim, IdRow, Ids, Ledger, Level};

use std::path::{Path, PathBuf};

/// Everything `model/*.toml` says, parsed and cross-checked.
#[derive(Debug, Clone)]
pub struct Model {
    /// `model/ledger.toml`: one row per claim, at exactly one honesty level.
    pub ledger: Ledger,
    /// `model/ids.toml`: the conformance ID register.
    pub ids: Ids,
    /// `model/authorities.toml`: what this repository cites rather than proves.
    pub authorities: Authorities,
}

/// A failure to load or to cross-check the model.
#[derive(Debug)]
pub enum ModelError {
    /// A model file could not be read: the file and what the operating
    /// system reported.
    Io(PathBuf, String),
    /// A model file could not be parsed: the file and what the parser
    /// reported.
    Parse(PathBuf, String),
    /// The model disagrees with itself, or with a derivation (CM-01).
    Inconsistent(String),
}

impl std::fmt::Display for ModelError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(p, e) => write!(f, "reading {}: {e}", p.display()),
            Self::Parse(p, e) => write!(f, "parsing {}: {e}", p.display()),
            Self::Inconsistent(m) => write!(f, "model is inconsistent: {m}"),
        }
    }
}

impl std::error::Error for ModelError {}

impl Model {
    /// Load every model file from a `model/` directory.
    pub fn load(dir: &Path) -> Result<Self, ModelError> {
        Ok(Self {
            ledger: read(dir, "ledger.toml")?,
            ids: read(dir, "ids.toml")?,
            authorities: read(dir, "authorities.toml")?,
        })
    }

    /// Load the model from the repository root, resolved from this crate's
    /// manifest directory so that it works from any working directory.
    pub fn load_from_repo_root() -> Result<Self, ModelError> {
        Self::load(&repo_root().join("model"))
    }

    /// Cross-check the model against itself: every ID well formed, every claim
    /// well formed for its level, and every `some-true` claim bound to an
    /// authority that exists (`CM-01` .. `CM-03`, R2).
    pub fn check(&self) -> Result<(), ModelError> {
        self.ledger.check()?;
        self.check_ids()?;
        self.check_authorities()?;
        Ok(())
    }

    /// `CM-02`: every registered ID is well formed.
    ///
    /// The structural rules only. Rules about a *class* of ID --- that a fitted
    /// exponent is always `open`, that a cross-library result is never
    /// `some-true` --- belong to the repository that has those classes. A
    /// repository adding one adds its rule here, in the same commit that adds the
    /// first ID in it.
    fn check_ids(&self) -> Result<(), ModelError> {
        let bad = |m: String| ModelError::Inconsistent(m);
        let mut seen: Vec<&str> = Vec::new();
        for row in &self.ids.id {
            if seen.contains(&row.id.as_str()) {
                return Err(bad(format!("{}: registered twice", row.id)));
            }
            seen.push(&row.id);

            if !id_is_well_formed(&row.id) {
                return Err(bad(format!(
                    "{}: an ID is two uppercase letters, a hyphen and two digits, such as CX-01",
                    row.id
                )));
            }
            if row.statement.trim().is_empty() {
                return Err(bad(format!(
                    "{}: an untagged claim does not ship (R2)",
                    row.id
                )));
            }
            if row.suite.trim().is_empty() {
                return Err(bad(format!(
                    "{}: every ID names the Gherkin suite its scenario lives in (R3)",
                    row.id
                )));
            }
        }
        Ok(())
    }

    /// `CM-03`: every `some-true` claim has a row in `model/authorities.toml`
    /// with a citation, and every authority names IDs that exist.
    fn check_authorities(&self) -> Result<(), ModelError> {
        let bad = |m: String| ModelError::Inconsistent(m);
        for a in &self.authorities.authority {
            if a.citation.trim().is_empty() {
                return Err(bad(format!("{}: an authority with no citation", a.id)));
            }
            if a.checksum == "none" && a.checksum_reason.trim().is_empty() {
                return Err(bad(format!(
                    "{}: no checksum and no reason. A missing checksum must be a stated \
                     fact, not an omission (R6)",
                    a.id
                )));
            }
            for id in &a.realized_by {
                if self.ids.get(id).is_none() {
                    return Err(bad(format!("{}: realized_by names unknown ID {id}", a.id)));
                }
            }
        }
        // Every some-true claim in the ledger names a known authority.
        for c in &self.ledger.claim {
            if c.level != Level::SomeTrue {
                continue;
            }
            let Some(name) = &c.authority else {
                return Err(bad(format!(
                    "{}: a some-true claim must name an authority",
                    c.id
                )));
            };
            if !self.authorities.authority.iter().any(|a| &a.id == name) {
                return Err(bad(format!(
                    "{}: cites {name}, which has no row in model/authorities.toml (CM-03)",
                    c.id
                )));
            }
        }
        Ok(())
    }
}

/// Whether `id` is a register ID: two uppercase letters, a hyphen and two
/// digits, such as `CX-01`. The meta-gate reads an ID back from a test name
/// by exactly this shape (`_cx_01`), so a register ID of any other shape
/// could never be discharged by name.
pub fn id_is_well_formed(id: &str) -> bool {
    let Some((prefix, number)) = id.split_once('-') else {
        return false;
    };
    prefix.len() == 2
        && number.len() == 2
        && prefix.bytes().all(|b| b.is_ascii_uppercase())
        && number.bytes().all(|b| b.is_ascii_digit())
}

fn read<T: serde::de::DeserializeOwned>(dir: &Path, name: &str) -> Result<T, ModelError> {
    let path = dir.join(name);
    let text =
        std::fs::read_to_string(&path).map_err(|e| ModelError::Io(path.clone(), e.to_string()))?;
    toml::from_str(&text).map_err(|e| ModelError::Parse(path, e.to_string()))
}

/// The repository root: the nearest ancestor of the running package's
/// manifest directory (which cargo sets for `cargo run` and `cargo test`)
/// that holds this crate, else the root this crate was compiled in. A
/// workspace member's build is shared by every worktree of the repository
/// (cargo hashes its path relative to the workspace), so the root a reused
/// build was compiled in can be another worktree's.
pub fn repo_root() -> PathBuf {
    let holds_model = |dir: &Path| dir.join("crates/model/Cargo.toml").is_file();
    std::env::var_os("CARGO_MANIFEST_DIR")
        .and_then(|dir| {
            Path::new(&dir)
                .ancestors()
                .find(|d| holds_model(d))
                .map(Path::to_path_buf)
        })
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .expect("crates/model is two levels below the repository root")
                .to_path_buf()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// CM-01: the model is self-consistent and every numeral in it derives.
    #[test]
    fn model_is_consistent_cm_01() {
        let model = Model::load_from_repo_root().expect("model loads");
        model.check().expect("model checks");
    }

    /// CM-02: every registered ID is unique and well formed.
    #[test]
    fn the_id_register_is_well_formed_cm_02() {
        let model = Model::load_from_repo_root().expect("model loads");
        model.check().expect("model checks");
        // No lower bound on the count. "More than fifty IDs" was a fact about
        // the repository this template was cut from, not a property of a
        // well-formed register, and a threshold copied forward would fail here
        // for the whole time the register is being rebuilt --- teaching whoever
        // is rebuilding it to delete the assertion. What `check` above enforces
        // is the part that is true at every size: no duplicate, no untagged
        // claim, no ID without a suite.
        let ids = model.ids.id.len();
        eprintln!("CM-02: {ids} registered IDs, each unique and tagged");
    }

    /// CM-03: every `some-true` claim cites an authority that exists.
    #[test]
    fn every_some_true_claim_cites_an_authority_cm_03() {
        let model = Model::load_from_repo_root().expect("model loads");
        for c in &model.ledger.claim {
            if c.level == Level::SomeTrue {
                let name = c
                    .authority
                    .as_ref()
                    .expect("a some-true claim names its authority");
                assert!(
                    model.authorities.authority.iter().any(|a| &a.id == name),
                    "{name}"
                );
            }
        }
    }

    const IDS: &str = "spec = \"t/1\"\n[[id]]\nid = \"XX-01\"\nlevel = \"build\"\nsuite = \"x\"\nstatement = \"s\"\n";
    const LEDGER: &str = "spec = \"t/1\"\nclaim = []\n";
    const AUTHORITIES: &str = "spec = \"t/1\"\nauthority = []\n";
    const AUTHORITY: &str = "spec = \"t/1\"\n[[authority]]\nid = \"AU-01\"\nname = \"n\"\ncitation = \"c\"\nchecksum = \"none\"\nchecksum_reason = \"r\"\nstatement = \"s\"\n";

    fn model(ids: &str, ledger: &str, authorities: &str) -> Model {
        Model {
            ids: toml::from_str(ids).expect("ids parse"),
            ledger: toml::from_str(ledger).expect("ledger parses"),
            authorities: toml::from_str(authorities).expect("authorities parse"),
        }
    }

    fn claim(fields: &str) -> String {
        format!("spec = \"t/1\"\n[[claim]]\nid = \"C-1\"\nstatement = \"s\"\n{fields}")
    }

    /// Every `ModelError::Inconsistent` refusal, planted once, is reported in
    /// its words: ten through `check()`, and `check_authorities`' two ledger
    /// refusals directly, because `Ledger::check` refuses an authority-less
    /// some-true claim first.
    #[test]
    fn every_inconsistency_is_refused() {
        assert!(
            model(IDS, LEDGER, AUTHORITIES).check().is_ok(),
            "the control is clean"
        );
        let twice = format!("{IDS}{}", IDS.trim_start_matches("spec = \"t/1\"\n"));
        let rows: Vec<(String, String, String, &str)> = vec![
            (
                IDS.into(),
                claim("level = \"some-true\"\n"),
                AUTHORITIES.into(),
                "must name the authority it is reproduced from",
            ),
            (
                IDS.into(),
                claim("level = \"build\"\n"),
                AUTHORITIES.into(),
                "must name the Gherkin scenario",
            ),
            (
                IDS.into(),
                claim("level = \"build\"\nfeature = \"x.feature\"\nauthority = \"AU-01\"\n"),
                AUTHORITY.into(),
                "a build claim is evidence",
            ),
            (
                IDS.into(),
                claim("level = \"open\"\nauthority = \"AU-01\"\n"),
                AUTHORITY.into(),
                "an open claim is a measurement",
            ),
            (
                twice,
                LEDGER.into(),
                AUTHORITIES.into(),
                "XX-01: registered twice",
            ),
            (
                IDS.replace("statement = \"s\"", "statement = \" \""),
                LEDGER.into(),
                AUTHORITIES.into(),
                "an untagged claim does not ship",
            ),
            (
                IDS.replace("suite = \"x\"", "suite = \"\""),
                LEDGER.into(),
                AUTHORITIES.into(),
                "names the Gherkin suite",
            ),
            (
                IDS.into(),
                LEDGER.into(),
                AUTHORITY.replace("citation = \"c\"", "citation = \"\""),
                "an authority with no citation",
            ),
            (
                IDS.into(),
                LEDGER.into(),
                AUTHORITY.replace("checksum_reason = \"r\"", "checksum_reason = \"\""),
                "no checksum and no reason",
            ),
            (
                IDS.into(),
                LEDGER.into(),
                format!("{AUTHORITY}realized_by = [\"XX-09\"]\n"),
                "realized_by names unknown ID XX-09",
            ),
            (
                IDS.into(),
                claim("level = \"some-true\"\nauthority = \"AU-09\"\n"),
                AUTHORITY.into(),
                "cites AU-09, which has no row",
            ),
        ];
        for (ids, ledger, authorities, want) in rows {
            let error = model(&ids, &ledger, &authorities)
                .check()
                .expect_err(want)
                .to_string();
            assert!(error.contains(want), "want `{want}`, got `{error}`");
        }
        let unnamed = model(IDS, &claim("level = \"some-true\"\n"), AUTHORITY);
        let error = unnamed
            .check_authorities()
            .expect_err("unnamed")
            .to_string();
        assert!(
            error.contains("a some-true claim must name an authority"),
            "{error}"
        );
        let unknown = model(
            IDS,
            &claim("level = \"some-true\"\nauthority = \"AU-09\"\n"),
            AUTHORITY,
        );
        let error = unknown
            .check_authorities()
            .expect_err("unknown")
            .to_string();
        assert!(error.contains("cites AU-09"), "{error}");
    }

    /// GATE-09: a register ID is two uppercase letters, a hyphen and two digits.
    #[test]
    fn a_malformed_id_is_refused() {
        for bad in ["ue-01", "UE-1", "UEX-01", "UE01", "UE-010", "U1-01"] {
            assert!(!id_is_well_formed(bad), "{bad}");
            let ids = IDS.replace("XX-01", bad);
            let error = model(&ids, LEDGER, AUTHORITIES)
                .check()
                .expect_err(bad)
                .to_string();
            assert!(
                error.contains("two uppercase letters, a hyphen and two digits"),
                "{bad}: {error}"
            );
        }
        assert!(id_is_well_formed("CX-01"));
    }

    /// GATE-09: a ledger ID is claimed once.
    #[test]
    fn a_duplicate_ledger_id_is_refused() {
        let one = claim("level = \"open\"\n");
        let twice = format!("{one}[[claim]]\nid = \"C-1\"\nstatement = \"t\"\nlevel = \"open\"\n");
        assert!(model(IDS, &one, AUTHORITIES).check().is_ok());
        let error = model(IDS, &twice, AUTHORITIES)
            .check()
            .expect_err("twice")
            .to_string();
        assert!(
            error.contains("C-1: claimed twice in the ledger"),
            "{error}"
        );
    }
}
