//! Repository gates.
//!
//! `cargo xtask <task>`; `just vv` runs the whole normative acceptance gate.
//! Each task below enforces one of the rules `AGENTS.md` sets out, and each
//! names the rule it enforces when it fails, so that a red gate says *which
//! promise* was broken rather than merely that something is wrong.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use repo_model::{codegen, Model};

mod audit;
mod bootstrap;
mod proof;
mod scaffold;

fn main() -> ExitCode {
    let task = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "help".to_string());
    let write = std::env::args().nth(2).is_some_and(|a| a == "--write");
    let root = repo_model::repo_root();

    let result = match task.as_str() {
        "check-model" => check_model(&root, write),
        "audit-limits" => audit::audit_limits(&root),
        "audit-deferral" => audit::audit_deferral(&root),
        "audit-bootstrap" => bootstrap::audit(&root),
        "audit-dependency-updates" => bootstrap::audit_dependency_updates(&root),
        "validate" => validate(&root),
        "proof-reuse" => proof::reuse(&root),
        "proof-keep" => proof::keep(&root, &std::env::args().nth(2).unwrap_or_default()),
        "new-capability" => {
            let args: Vec<String> = std::env::args().skip(2).collect();
            scaffold::new_capability(&root, &args)
        }
        _ => {
            eprintln!(
                "cargo xtask <task>\n\
                 \n\
                 check-model       R1: model/*.toml is the single source; regenerate and diff\n\
                 audit-limits      R5:  no bound that cannot be traced to a parameter\n\
                 audit-deferral    R4: no deferral marker, no stub, no capability behind a flag\n\
                 audit-bootstrap   immutable SDK and least-privilege workflow trust root\n\
                 audit-dependency-updates   SDK ownership and ordinary dependency maintenance\n\
                 validate          run every gate above\n\
                 new-capability <ID> <level> <suite> <statement>\n\
                                   R3: write the register row, scenario and failing test\n\
                 \n\
                 --write           check-model only: rewrite the generated file"
            );
            return ExitCode::from(2);
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gate failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// A gate failure, reported with the rule it broke.
type Fail = Box<dyn std::error::Error>;

/// R1, `CM-01`: the generated Rust consts equal the model, numeral for
/// numeral.
fn check_model(root: &Path, write: bool) -> Result<(), Fail> {
    let model = Model::load(&root.join("model"))?;
    model.check()?;

    let conformance = codegen::render_conformance(&model);
    let conformance_path: PathBuf = root.join(codegen::CONFORMANCE_PATH);

    if write {
        std::fs::write(&conformance_path, &conformance)?;
        println!("wrote {}", conformance_path.display());
        return Ok(());
    }

    let committed = std::fs::read_to_string(&conformance_path).map_err(|e| {
        format!(
            "{}: {e}\nrun `cargo xtask check-model --write`",
            conformance_path.display()
        )
    })?;
    if committed != conformance {
        return Err(format!(
            "{} is stale: it disagrees with model/ids.toml.\n\
             R2: a claim cannot exist in the documentation without a ledger row. \
             Run `cargo xtask check-model --write`.",
            conformance_path.display()
        )
        .into());
    }
    println!(
        "check-model: CONFORMANCE.md equals the model, {} ids (CM-01)",
        model.ids.id.len()
    );
    Ok(())
}

/// The whole normative acceptance gate, in one place.
fn validate(root: &Path) -> Result<(), Fail> {
    check_model(root, false)?;
    audit::audit_limits(root)?;
    audit::audit_deferral(root)?;
    bootstrap::audit(root)?;
    println!("validate: every gate passed");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::check_model;

    /// A scratch root holding this repository's `model/` and the
    /// `CONFORMANCE.md` given, removed when dropped.
    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    use std::path::PathBuf;

    fn scratch(conformance: Option<&str>) -> Scratch {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("check-model-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("model")).expect("scratch model");
        let real = repo_model::repo_root();
        for name in ["ids.toml", "ledger.toml", "authorities.toml"] {
            std::fs::copy(real.join("model").join(name), root.join("model").join(name))
                .expect("model file");
        }
        if let Some(text) = conformance {
            std::fs::write(root.join("CONFORMANCE.md"), text).expect("conformance");
        }
        Scratch(root)
    }

    /// `check-model` refuses a CONFORMANCE.md that is not the rendering of
    /// the register, and accepts the one it writes.
    #[test]
    fn a_stale_conformance_is_refused() {
        let root = scratch(Some("# CONFORMANCE\n\nnot the rendering\n"));
        let error = check_model(&root.0, false).expect_err("stale").to_string();
        assert!(
            error.contains("is stale: it disagrees with model/ids.toml"),
            "{error}"
        );
        check_model(&root.0, true).expect("writes");
        check_model(&root.0, false).expect("the written file is current");
    }

    /// `check-model` refuses a missing CONFORMANCE.md and says how to write it.
    #[test]
    fn a_missing_conformance_is_refused() {
        let root = scratch(None);
        let error = check_model(&root.0, false)
            .expect_err("missing")
            .to_string();
        assert!(
            error.contains("run `cargo xtask check-model --write`"),
            "{error}"
        );
    }
}
