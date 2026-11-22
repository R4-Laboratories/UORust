//! Content-bound pairs of primary and runtime MIR from a single compiler invocation.
use super::{io, parse, IrBody, UorustError, DUMPED};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const RUNTIME: &str = ".runtime-optimized.after.mir";
const DIRECTORY: &str = "residue-mir";
type Pairs = BTreeMap<String, String>;

/// The compiler numbers each pass independently. Only the complete item stem
/// preceding that pass number identifies the item within one crate target.
fn item<'a>(file: &'a str, suffix: &str) -> Option<&'a str> {
    let (stem, number) = file.strip_suffix(suffix)?.rsplit_once('.')?;
    (number.split('-').count() == 3
        && number
            .split('-')
            .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())))
    .then_some(stem)
}

pub(super) fn collect(target: &Path) -> Result<(), UorustError> {
    let dir = target.join(DIRECTORY);
    let mut phases = BTreeMap::new();
    let mut early = Vec::new();
    for entry in std::fs::read_dir(target).map_err(|e| io(target, e))? {
        let path = entry.map_err(|e| io(target, e))?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if let Some(stem) = item(name, RUNTIME) {
            phases
                .entry(stem.to_owned())
                .and_modify(|slot| *slot = None)
                .or_insert(Some(path));
        } else if let Some(stem) = item(name, DUMPED) {
            early.push((stem.to_owned(), path));
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| io(&dir, e))?;
    let mut index = Pairs::new();
    let mut ambiguous = BTreeSet::new();
    for (stem, path) in early {
        let Some(Some(runtime)) = phases.get(&stem) else {
            continue;
        };
        let primary = std::fs::read(&path).map_err(|e| io(&path, e))?;
        let secondary = std::fs::read(runtime).map_err(|e| io(runtime, e))?;
        let digest = crate::project::sha(&secondary);
        let destination = dir.join(&digest);
        std::fs::write(&destination, secondary).map_err(|e| io(&destination, e))?;
        let key = crate::project::sha(&primary);
        if index.get(&key).is_some_and(|previous| previous != &digest) {
            ambiguous.insert(key.clone());
        }
        index.insert(key, digest);
    }
    index.retain(|key, _| !ambiguous.contains(key));
    let file = dir.join("pairs.json");
    std::fs::write(
        &file,
        serde_json::to_vec(&index).expect("string digest map"),
    )
    .map_err(|e| io(&file, e))
}

pub(super) fn index(target: &Path) -> Result<Pairs, UorustError> {
    let path = target.join(DIRECTORY).join("pairs.json");
    match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| UorustError::Malformed {
            path,
            reason: e.to_string(),
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Pairs::new()),
        Err(e) => Err(io(&path, e)),
    }
}

pub(super) fn read(
    target: &Path,
    index: &Pairs,
    text: &str,
    primary: &IrBody,
) -> Result<Option<IrBody>, UorustError> {
    let Some(digest) = index.get(&crate::project::sha(text.as_bytes())) else {
        return Ok(None);
    };
    let dir = target.join(DIRECTORY);
    if digest.len() != 64 || !digest.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(UorustError::Malformed {
            path: dir,
            reason: "invalid compiler pass digest".into(),
        });
    }
    let path = dir.join(digest);
    let bytes = std::fs::read_to_string(&path).map_err(|e| io(&path, e))?;
    let bad = || UorustError::Malformed {
        path: path.clone(),
        reason: "runtime MIR differs from its bound compiler body or interface".into(),
    };
    if crate::project::sha(bytes.as_bytes()) != *digest {
        return Err(bad());
    }
    // Constants and compiler identities remain owned by the primary capture.
    if !text.lines().any(|s| s.starts_with("fn ")) {
        return Ok(None);
    }
    let header = format!("// MIR for `{}`", primary.path);
    if text.lines().next() != Some(format!("{header} before ElaborateBoxDerefs").as_str()) {
        return Ok(None);
    }
    if bytes.lines().next() != Some(format!("{header} after runtime-optimized").as_str()) {
        return Err(bad());
    }
    let mut parsed = parse::bodies(&bytes).into_iter();
    let Some(body) = parsed.next() else {
        // Unsupported optimized control flow leaves the original residue open.
        return Ok(None);
    };
    if parsed.next().is_some() || body.path != primary.path {
        return Err(bad());
    }
    // Rust can specialize the printed ABI in later phases. Those captures
    // cannot discharge this particular primary interface.
    // The caller constructs its environment from the primary MIR. The runtime
    // provider must read precisely the same ordered fields with the same types.
    if primary.path.contains("{closure#")
        && (super::closure_type(primary).is_none()
            || super::closure_type(primary) != super::closure_type(&body)
            || primary.upvars != body.upvars
            || primary.upvars.iter().any(Option::is_none))
    {
        return Ok(None);
    }
    Ok((body.arity == primary.arity
        && primary.locals.get(..=primary.arity).is_some()
        && primary.locals.get(..=primary.arity) == body.locals.get(..=body.arity))
    .then_some(body))
}

/// Retain closed recursive components. Each provider requires every native
/// dependency it calls. An unavailable provider is pruned transitively;
/// the first surviving provider preserves the primary compiler form.
pub(crate) fn closed_providers<'a>(
    native: &BTreeSet<&'a str>,
    graph: &BTreeMap<&'a str, Vec<Vec<&'a str>>>,
) -> BTreeMap<&'a str, usize> {
    solve_domain(native, graph, || {})
}

fn solve_domain<'a>(
    native: &BTreeSet<&'a str>,
    graph: &BTreeMap<&'a str, Vec<Vec<&'a str>>>,
    mut visit_edge: impl FnMut(),
) -> BTreeMap<&'a str, usize> {
    // ProviderDomain.solve starts from every candidate, so a recursive component
    // survives unless an unavailable native prerequisite reaches it. Propagate
    // those removals using the transpose of the provider-to-prerequisite relation.
    let nodes: BTreeMap<_, _> = graph
        .keys()
        .enumerate()
        .map(|(i, &name)| (name, i))
        .collect();
    let mut consumers = vec![Vec::new(); nodes.len()];
    let mut viable = Vec::with_capacity(nodes.len());
    let mut counts = Vec::with_capacity(nodes.len());
    let mut removed = Vec::new();

    for (owner, providers) in graph.values().enumerate() {
        let mut flags = vec![true; providers.len()];
        for (priority, needs) in providers.iter().enumerate() {
            for &need in needs {
                visit_edge();
                if native.contains(need) {
                    if let Some(&dependency) = nodes.get(need) {
                        consumers[dependency].push((owner, priority));
                    } else {
                        flags[priority] = false;
                    }
                }
            }
        }
        let count = flags.iter().filter(|&&valid| valid).count();
        if count == 0 {
            removed.push(owner);
        }
        counts.push(count);
        viable.push(flags);
    }

    while let Some(dependency) = removed.pop() {
        for &(owner, priority) in &consumers[dependency] {
            visit_edge();
            if std::mem::replace(&mut viable[owner][priority], false) {
                counts[owner] -= 1;
                if counts[owner] == 0 {
                    removed.push(owner);
                }
            }
        }
    }

    graph
        .keys()
        .zip(viable)
        .filter_map(|(&name, flags)| {
            flags
                .iter()
                .position(|&valid| valid)
                .map(|priority| (name, priority))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_domain_matches_every_closed_subset_ue_134() {
        // Two modeled identities, one absent native identity, and every ordered
        // pair of alternatives (including a missing provider and an empty body).
        let identities = ["a", "b", "missing"];
        let native = identities.into_iter().collect();
        let choices: Vec<_> = (0..8)
            .map(|mask| {
                identities
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| mask & (1 << i) != 0)
                    .map(|(_, &name)| name)
                    .collect::<Vec<_>>()
            })
            .map(Some)
            .chain(std::iter::once(None))
            .collect();
        let alternatives: Vec<Vec<Vec<_>>> = choices
            .iter()
            .flat_map(|first| {
                choices.iter().map(move |second| {
                    [first, second]
                        .into_iter()
                        .filter_map(|p| p.as_ref().cloned())
                        .collect()
                })
            })
            .collect();
        for left in &alternatives {
            for right in &alternatives {
                let graph = BTreeMap::from([("a", left.clone()), ("b", right.clone())]);
                let mut greatest = BTreeSet::new();
                for mask in 0..4 {
                    let set: BTreeSet<_> = (0..2)
                        .filter(|i| mask & (1 << i) != 0)
                        .map(|i| identities[i])
                        .collect();
                    if set.iter().all(|id| {
                        graph[id]
                            .iter()
                            .any(|p| p.iter().all(|dep| set.contains(dep)))
                    }) {
                        greatest.extend(set);
                    }
                }
                let expected: BTreeMap<_, _> = greatest
                    .iter()
                    .map(|&id| {
                        let first = graph[id]
                            .iter()
                            .position(|p| p.iter().all(|dep| greatest.contains(dep)))
                            .unwrap();
                        (id, first)
                    })
                    .collect();
                assert_eq!(closed_providers(&native, &graph), expected, "{graph:?}");
            }
        }
    }

    #[test]
    fn provider_domain_propagates_once_per_incidence_ue_134() {
        let ids: Vec<_> = (0..257).map(|n| format!("node{n}")).collect();
        let native = ids.iter().map(String::as_str).collect();
        let graph = ids
            .windows(2)
            .map(|pair| (pair[0].as_str(), vec![vec![pair[1].as_str()]]))
            .collect();
        let mut visits = 0;
        assert!(solve_domain(&native, &graph, || visits += 1).is_empty());
        assert!(
            visits <= 2 * (ids.len() - 1),
            "{visits} dependency visits on a 256-edge chain"
        );
    }

    #[test]
    fn closure_pairs_reject_changed_capture_fields_and_owners_ue_128() {
        let root =
            std::env::temp_dir().join(format!("uorust-closure-fields-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let primary = "// MIR for `owner::{closure#0}` before ElaborateBoxDerefs\n\nfn owner::{closure#0}(_1: {closure@src/lib.rs:1:23: 1:26}, _2: bool) -> bool {\n    debug flag => (*(_1.0: &bool));\n    let mut _0: bool;\n    bb0: {\n        _0 = copy _2;\n        return;\n    }\n}\n";
        let baseline = parse::bodies(primary).remove(0);
        assert_eq!(baseline.upvars.len(), 1);
        let runtime = primary.replace("before ElaborateBoxDerefs", "after runtime-optimized");
        let early = root.join("test.owner-{closure#0}.2-2-009.ElaborateBoxDerefs.before.mir");
        let late = root.join("test.owner-{closure#0}.3-3-000.runtime-optimized.after.mir");
        std::fs::write(&early, primary).unwrap();
        let inspect = |text: &str| {
            std::fs::write(&late, text).unwrap();
            collect(&root).unwrap();
            read(&root, &index(&root).unwrap(), primary, &baseline)
        };
        assert!(inspect(&runtime).unwrap().is_some());
        for changed in [
            runtime.replace("_1.0: &bool", "_1.0: &u16"),
            runtime.replace("debug flag", "debug other"),
            runtime.replace("(_1.0:", "(_1.1:"),
        ] {
            assert!(inspect(&changed).unwrap().is_none());
        }
        assert!(inspect(&runtime.replace("owner::{closure#0}", "other::{closure#0}")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn transitive_residue_selects_closed_compiler_dependencies_ue_125() {
        use std::collections::BTreeSet;
        let graph = BTreeMap::from([
            ("caller", vec![vec!["middle"]]),
            ("middle", vec![vec!["missing"], vec!["a"]]),
            ("a", vec![vec!["b"]]),
            ("b", vec![vec!["a"]]),
            ("open", vec![vec!["missing"], vec!["still_open"]]),
            ("still_open", vec![vec!["missing"]]),
            ("optional", vec![vec![], vec!["missing"]]),
        ]);
        let names = graph
            .keys()
            .copied()
            .chain(["missing"])
            .collect::<BTreeSet<_>>();
        let selected = closed_providers(&names, &graph);
        assert_eq!(
            selected,
            BTreeMap::from([
                ("caller", 0),
                ("middle", 1),
                ("a", 0),
                ("b", 0),
                ("optional", 0)
            ])
        );
    }

    #[test]
    fn runtime_recovery_binds_the_compiler_pair_and_preserves_the_interface_ue_124() {
        let root = std::env::temp_dir().join(format!("uorust-pass-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let primary = "// MIR for `f` before ElaborateBoxDerefs\n\nfn f(_1: u32) -> u32 {\n    let mut _0: u32;\n\n    bb0: {\n        _0 = copy _1;\n        return;\n    }\n}\n";
        let late = primary.replace("before ElaborateBoxDerefs", "after runtime-optimized");
        let early_path = root.join("neutral.f.2-2-009.ElaborateBoxDerefs.before.mir");
        let late_path = root.join("neutral.f.3-3-000.runtime-optimized.after.mir");
        std::fs::write(&early_path, primary).unwrap();
        std::fs::write(&late_path, &late).unwrap();
        collect(&root).unwrap();
        let entries = index(&root).unwrap();
        let original = parse::bodies(primary).remove(0);
        assert_eq!(
            read(&root, &entries, primary, &original).unwrap(),
            Some(original.clone())
        );
        assert!(
            read(&root, &entries, &(primary.to_owned() + "\n"), &original)
                .unwrap()
                .is_none()
        );
        let content = root
            .join(DIRECTORY)
            .join(crate::project::sha(late.as_bytes()));
        std::fs::write(content, "different bytes").unwrap();
        assert!(read(&root, &entries, primary, &original).is_err());
        std::fs::write(late_path, late.replace("_1: u32", "_1: u64")).unwrap();
        collect(&root).unwrap();
        assert!(read(&root, &index(&root).unwrap(), primary, &original)
            .unwrap()
            .is_none());
        std::fs::write(
            root.join("neutral.other.2-2-009.ElaborateBoxDerefs.before.mir"),
            primary,
        )
        .unwrap();
        std::fs::write(
            root.join("neutral.other.3-3-000.runtime-optimized.after.mir"),
            late,
        )
        .unwrap();
        collect(&root).unwrap();
        assert!(index(&root).unwrap().is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
