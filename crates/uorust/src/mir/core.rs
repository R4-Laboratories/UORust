//! The core register: every body of Rust's `core`, as `scripts/mir/dump-core.sh`
//! dumps it one module at a time, translated by the MIR path at the canonical
//! instantiation, and recorded by κ with its outcome. Core is the subject the
//! MIR path grows against: std, the workspace and every other crate stand on
//! it.
//!
//! A generic body is translated once, each of its type parameters bound to
//! [`CANONICAL`]: a type every bound core states of a parameter it lifts is
//! met by. A bound the canonical type does not meet shows as residue where
//! the body uses it. A body over a const parameter is residue until its
//! instantiations are drawn from its uses.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::{lower, parse, IrBody};
use crate::lift::{self, Types};
use crate::UorustError;

/// The type each type parameter of a generic body is bound to.
pub const CANONICAL: &str = "u32";

/// What the register records of one body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreRow {
    /// `core::module::Type::name`, an impl named by the type it implements.
    pub path: String,
    /// The body's identity: its path and its MIR text.
    pub kappa: String,
    /// The bindings of its type parameters, `T=u32, U=u32`; empty when the
    /// body is not generic.
    pub at: String,
    /// The translation's digest, or `None` for residue.
    pub digest: Option<String>,
    /// The residue's cause, `mir::Kind: detail`.
    pub cause: Option<String>,
    /// The digest of the body's embedding in LexLean (`uorust embed`),
    /// which every body has.
    pub embedded: Option<String>,
    /// The constructs its embedding uses that the evaluator does not
    /// define.
    pub blocked: Vec<String>,
    /// The translation's LexLean, its declarations rendered, whose digest
    /// `digest` is: what the bridge (`crate::bridge`) states the
    /// evaluator refines. Never written to the register.
    pub shallow: Option<crate::bridge::Shallow>,
}

/// Whose bodies a census translates: core, std, or a crate of crates.io.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    /// The crate's name, as its paths begin: `core`, `std`, `serde`.
    pub krate: String,
    /// Whether every path the MIR prints without a crate is one of std's:
    /// true in core's and std's own scope, where MIR prints their paths
    /// without the crate.
    pub own_std: bool,
    /// What the bodies were dumped from: `rust-src 1.97.1`, `serde 1.0.0`.
    pub source: String,
    /// The command that writes the register, named in its header.
    pub command: String,
}

impl Scope {
    /// Core at the rust-src of `toolchain`.
    pub fn core(toolchain: &str) -> Self {
        Self::library("core", toolchain)
    }

    /// A crate of the rust-src of `toolchain`: `core`, `std`. The toolchain
    /// is the caller's (the pinned one, [`super::spec::TOOLCHAIN`]), so the
    /// scope is a function of its arguments alone and lifts.
    pub fn library(krate: &str, toolchain: &str) -> Self {
        Scope {
            krate: krate.to_string(),
            own_std: true,
            source: format!("rust-src {toolchain}"),
            command: format!("uorust {krate}"),
        }
    }

    /// A crate of crates.io at a version.
    pub fn registry(krate: &str, version: &str) -> Self {
        Scope {
            krate: krate.to_string(),
            own_std: false,
            source: format!("{krate} {version}"),
            command: format!("uorust crate {krate}@{version}"),
        }
    }
}

/// The census of one module shard.
#[derive(Clone, Debug, Default)]
pub struct CoreShard {
    /// The module, a top-level module of core.
    pub module: String,
    /// Its bodies' rows, by path.
    pub rows: Vec<CoreRow>,
}

impl CoreShard {
    /// How many of its bodies translate.
    pub fn translated_count(&self) -> usize {
        self.rows.iter().filter(|r| r.digest.is_some()).count()
    }
}

/// Translate every body of the module shards under `dumps` (one directory
/// per module) whose impls are named by the sources under `library` (the
/// rust-src `library` directory the dumps were built from).
pub fn core_census(library: &Path, dumps: &Path) -> Result<Vec<CoreShard>, UorustError> {
    // The dumps name sources `library/core/src/..`.
    census(
        &Scope::core(super::spec::TOOLCHAIN),
        library.parent().unwrap_or(library),
        dumps,
        &[],
    )
}

/// Translate every body of the module shards under `dumps` (one directory
/// per module) of the crate `scope` names, whose dumps name their sources
/// relative to `root`.
///
/// Every module's dumps are linked, so a call into another module is that
/// module's body; with `only` nonempty, only the modules it names are
/// translated (a CI shard's), and their rows are those of the whole census.
pub fn census(
    scope: &Scope,
    root: &Path,
    dumps: &Path,
    only: &[String],
) -> Result<Vec<CoreShard>, UorustError> {
    // A library's declarations are read from its sources: without them
    // every type the bodies name is unknown, so the census refuses.
    if scope.own_std {
        crate::embed::dir_paths(&root.join("library").join(&scope.krate).join("src"))?;
    }
    let modules: Vec<PathBuf> = crate::embed::dir_paths(dumps)?
        .into_iter()
        .filter(|p| p.is_dir())
        .collect();
    // The pointer width the dumps were built for, from the `target.toml`
    // that `scripts/mir/dump-lib.sh` writes beside them (the target triple
    // and its `target_pointer_width` as rustc prints it); every width a
    // target may have when there is none.
    let file = dumps.join("target.toml");
    let mut layouts = Vec::new();
    let widths = match crate::embed::read_text(&file) {
        Err(_) => lift::pointer_widths(&[]),
        Ok(text) => {
            let bad = |reason: String| UorustError::Malformed {
                path: file.clone(),
                reason,
            };
            let doc: toml::Table = text.parse().map_err(|e| bad(format!("{e}")))?;
            let triple = doc
                .get("triple")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| bad("no triple".into()))?;
            let width = doc
                .get("pointer_width")
                .and_then(toml::Value::as_integer)
                .and_then(|w| u32::try_from(w).ok())
                .ok_or_else(|| bad("no pointer_width".into()))?;
            // Its data layout, which `dump-lib.sh` records beside them.
            layouts = super::layout::from_target_toml(&doc)
                .map_err(|r| bad(super::layout::reason(&r)))?;
            vec![(width, vec![triple.to_string()])]
        }
    };
    let mut read = Vec::new();
    for dir in modules {
        let module = dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let files = crate::embed::dir_paths(&dir)?;
        let mut dumps = Vec::new();
        for file in &files {
            let name = file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            dumps.push((name, crate::embed::read_plain_dump(file)?));
        }
        read.push((module, dumps));
    }
    // Every module's bodies, which each module's calls name, with the
    // names of the files they are dumped to.
    let link = super::link::CoreLink::new(
        core_decls(root),
        root,
        root,
        read.iter()
            .flat_map(|(_, dumps)| dumps.iter().map(|(n, t)| (n.as_str(), t))),
    );
    Ok(read
        .iter()
        .filter(|(module, _)| only.is_empty() || only.contains(module))
        .map(|(module, dumps)| shard(scope, root, module, dumps, &widths, &layouts, &link))
        .collect())
}

/// One module's census of the crate `scope` names from its dumps (each
/// file's name and text), at the pointer widths they were built for, its
/// calls into the crate those of `link`'s bodies.
pub(crate) fn shard(
    scope: &Scope,
    root: &Path,
    module: &str,
    dumps: &[(String, String)],
    widths: &[(u32, Vec<String>)],
    layouts: &[super::layout::DataLayout],
    link: &super::link::CoreLink,
) -> CoreShard {
    let krate = scope.krate.as_str();
    // Each body at its instantiation, with the bindings and its own text.
    let mut bodies: Vec<(IrBody, String, String)> = Vec::new();
    // Each body's instance at its `Fn`-bounded parameters' functions, where
    // it has any: lowered first, the canonical instance where it does not
    // lower.
    let mut variants: Vec<Option<(IrBody, String)>> = Vec::new();
    let mut consts: BTreeMap<String, IrBody> = BTreeMap::new();
    let mut closures: BTreeMap<String, IrBody> = BTreeMap::new();
    for (_, text) in dumps {
        // The generic parameters core's source declares for the dump's
        // function, which its signature prints by their bare names among
        // the bare names of its types.
        let printed = text
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("// MIR for `"))
            .and_then(|l| l.split_once('`'))
            .map(|(p, _)| p);
        let resolved = printed.and_then(|p| super::resolve_impls(root, root, p));
        // The const parameters of the impls the path names by their spans.
        let impl_consts = printed
            .map(|p| impl_const_types(root, p))
            .unwrap_or_default();
        let declared = resolved
            .as_deref()
            .map(|p| link.decls.parameters(p))
            .unwrap_or_default();
        let generics = canonical_bindings(text, &|w| declared.contains(w), &|w| {
            resolved
                .as_deref()
                .and_then(|p| link.decls.const_type(p, w))
                .or_else(|| {
                    let written = printed.and_then(|p| written_impls(root, p))?;
                    link.decls.const_type(&written, w)
                })
                .or_else(|| impl_consts.get(w).cloned())
        });
        // A parameter bounded by `Fn` or `FnOnce` is the function its bound
        // states, at the other parameters' bindings: the body lifts for
        // every function of that type, and `<F as FnOnce<A>>::Output` is
        // the bound's result.
        let mut fn_generics = generics.clone();
        let mut outputs: Vec<(String, String)> = Vec::new();
        if let Some(fns) = resolved
            .as_deref()
            .and_then(|p| link.decls.fn_bounds.get(p))
        {
            for (p, bound) in fns {
                if generics.get(p).map(String::as_str) == Some(CANONICAL) {
                    let bound = super::stdlib::substitute(bound, &generics);
                    if let Some((_, out)) = bound.rsplit_once(" -> ") {
                        outputs.push((p.clone(), out.to_string()));
                    }
                    fn_generics.insert(p.clone(), bound);
                }
            }
        }
        let at = generics
            .iter()
            .map(|(p, t)| format!("{p}={t}"))
            .collect::<Vec<_>>()
            .join(", ");
        let instance: String = text
            .lines()
            .map(|l| super::stdlib::substitute(&opaque_projections(l, &generics), &generics) + "\n")
            .collect();
        // The body at its `Fn`-bounded parameters' functions, where it has
        // any, which is lowered first.
        let fn_at = fn_generics
            .iter()
            .map(|(p, t)| format!("{p}={t}"))
            .collect::<Vec<_>>()
            .join(", ");
        let fn_instance: Option<String> = (!outputs.is_empty()).then(|| {
            text.lines()
                .map(|l| {
                    // `<F as FnOnce<A>>::Output` of a function parameter:
                    // its bound's result.
                    let mut l = l.to_string();
                    for (p, out) in &outputs {
                        let open = format!("<{p} as ");
                        while let Some(at) = l.find(&open) {
                            let mut depth = 0i64;
                            let mut end = None;
                            let cs: Vec<(usize, char)> = l[at..].char_indices().collect();
                            for (j, (i, c)) in cs.iter().enumerate() {
                                match c {
                                    '<' => depth += 1,
                                    '>' if j > 0 && cs[j - 1].1 == '-' => {}
                                    '>' => {
                                        depth -= 1;
                                        if depth == 0 {
                                            end = Some(at + i + 1);
                                            break;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            match end.filter(|e| l[*e..].starts_with("::Output")) {
                                Some(e) => l.replace_range(at..e + "::Output".len(), out),
                                None => break,
                            }
                        }
                    }
                    super::stdlib::substitute(&opaque_projections(&l, &fn_generics), &fn_generics)
                        + "\n"
                })
                .collect()
        });
        let mut fn_bodies = fn_instance
            .as_deref()
            .map(parse::bodies)
            .unwrap_or_default()
            .into_iter();
        for (body, original) in parse::bodies(&instance)
            .into_iter()
            .zip(parse::bodies(text))
        {
            let fn_body = fn_bodies.next();
            // A constant: a promoted one, a constant item, or an anonymous
            // constant (`u16::{constant#0}`, an expression in a const
            // context of its function's body, which its uses name).
            if body.arity == 0
                && (body.path.contains("promoted[")
                    || body.path.contains("{constant#")
                    || !body.path.contains('{'))
            {
                consts.insert(body.path.clone(), body.clone());
                // A constant item's dump names it by its full path (`//
                // MIR for `fmt::flags::WIDTH_FLAG``), which its uses print,
                // where its own text names it by its name alone.
                let full = text
                    .lines()
                    .next()
                    .and_then(|l| l.strip_prefix("// MIR for `"))
                    .and_then(|r| r.split_once('`'))
                    .map(|(p, _)| p);
                if let Some(full) = full.filter(|f| f.ends_with(&format!("::{}", body.path))) {
                    consts
                        .entry(full.to_string())
                        .or_insert_with(|| body.clone());
                }
            }
            if let Some(t) = super::closure_type(&body) {
                closures.insert(t, body.clone());
            }
            if body.path.contains("{closure")
                || body.path.contains("promoted[")
                || body.path.contains("{constant")
            {
                continue;
            }
            // An impl a macro writes has no source of its own to name it by.
            let path =
                super::resolve_impls(root, root, &body.path).unwrap_or_else(|| body.path.clone());
            let kappa = crate::project::sha(
                format!("{krate}::{}\n{}", original.path, numbered_allocations(text)).as_bytes(),
            );
            let mut body = body;
            body.path = path.clone();
            variants.push(fn_body.map(|mut b| {
                b.path = path;
                (b, fn_at.clone())
            }));
            bodies.push((body, at.clone(), kappa));
        }
    }
    // Core's own scope, with `cmp::Ordering` the lift's ordering.
    let mut types = Types {
        core: scope.own_std,
        // Each float type at the format core's own constants define, where
        // the root holds core's sources (rust-src).
        floats: super::float::formats(&root.join("library")),
        ..Types::default()
    };
    types.enums.insert(
        crate::order::ORDERING.to_string(),
        crate::order::ORDERINGS
            .iter()
            .map(|v| v.to_string())
            .collect(),
    );
    types.aliases.insert(
        crate::order::RUST_ORDERING.to_string(),
        crate::order::ORDERING.to_string(),
    );
    // A closure's type is the struct of the values it captures, as the
    // crate path reads it.
    types.closures = closures
        .iter()
        .filter(|(_, b)| b.upvars.iter().all(Option::is_some))
        .map(|(t, b)| {
            let captures = b.upvars.iter().flatten().map(|(_, t)| t.clone()).collect();
            (t.clone(), captures)
        })
        .collect();
    // The structs the bodies name, and those their instances at their
    // `Fn`-bounded parameters' functions name (`FromFn<impl Fn() -> T>`).
    let scanned: Vec<(IrBody, String, String)> = bodies
        .iter()
        .cloned()
        .chain(
            variants
                .iter()
                .flatten()
                .map(|(b, a)| (b.clone(), a.clone(), String::new())),
        )
        .collect();
    let mut explicit = instantiate_structs(&mut types, link, &scanned, &closures);
    // The discriminants an enum's declarations set (`cmp::Ordering`'s -1,
    // 0 and 1), where those whose variants the lift's enum holds agree on
    // them: a switch reads them, and so does a discriminant read as a
    // value. One whose declarations disagree, or set them by no literal,
    // is refused.
    let enums: Vec<(String, Vec<String>)> = types
        .enums
        .iter()
        .map(|(n, vs)| (n.clone(), vs.clone()))
        .collect();
    for (n, vs) in enums {
        let mut found = link
            .decls
            .structs
            .iter()
            .filter(|s| s.explicit && s.variants.as_ref() == Some(&vs))
            .map(|s| s.values.clone());
        let Some(first) = found.next() else {
            continue;
        };
        let agreed = found.all(|v| v == first);
        match first {
            Some(v) if agreed && v.len() == vs.len() => {
                types.discriminants.insert(n.clone(), v.clone());
                explicit.remove(&n);
            }
            _ => {
                explicit.insert(n);
            }
        }
    }
    // A raw pointer: an address, its provenance and its metadata.
    types
        .structs
        .insert(lower::POINTER.to_string(), lower::pointer_fields());
    // The memory raw pointers reach (see `super::memory`).
    types.structs.insert(
        super::memory::MEMORY.to_string(),
        super::memory::memory_fields(),
    );
    let callees = BTreeMap::new();
    let none = std::collections::BTreeSet::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut rows = Vec::new();
    for ((body, at, kappa), variant) in bodies.into_iter().zip(variants) {
        let mut path = format!("{krate}::{}", body.path);
        let n = seen.entry(path.clone()).or_default();
        *n += 1;
        if *n > 1 {
            path = format!("{path}#{n}");
        }
        let segs: Vec<&str> = std::iter::once(krate)
            .chain(parse::split_path(&body.path))
            .collect();
        let name = crate::lex::camel(&segs);
        let active = [name.clone()];
        let cx = lower::Cx {
            types: &types,
            source_sigs: &BTreeMap::new(),
            widths,
            source_width: None,
            callees: &callees,
            compiler_scope: String::new(),
            compiler_definitions: &BTreeMap::new(),
            compiler_bindings: &BTreeMap::new(),
            sysroot_unshadowed: false,
            consumer_dispatch: None,
            dictionary_frames: &BTreeMap::new(),
            closure_scopes: &BTreeMap::new(),
            constants: &BTreeMap::new(),
            krate: krate.to_string(),
            taken: &none,
            explicit: &explicit,
            limit: crate::project::MAX_FILE_BYTES,
            consts: &consts,
            closures: &closures,
            residual_closures: &BTreeMap::new(),
            active: &active,
            core: Some(link),
            library: None,
            library_module: String::new(),
            layouts,
            backward: false,
        };
        let lowered = |b: &IrBody| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| lower::lower(&cx, b, &name)))
                .map_err(|_| "mir::Translator: panicked".to_string())
                .and_then(|r| r.map_err(|e| crate::project::mir_residue(e).detail()))
        };
        // The instance at its parameters' functions where it lowers, else
        // the canonical one; where neither does, the cause is the former's,
        // which got further than an instance its bounds refuse.
        let mut at = at;
        let outcome = match variant.map(|(b, a)| (lowered(&b), a)) {
            Some((Ok(l), a)) => {
                at = a;
                Ok(l)
            }
            Some((Err(e), a)) => lowered(&body).map_err(|_| {
                at = a;
                e
            }),
            None => lowered(&body),
        };
        let (digest, cause, shallow) = match outcome {
            Ok(lowered) => {
                let text: String = lowered
                    .aux
                    .values()
                    .chain(&lowered.decls)
                    .map(crate::lex::render_decl)
                    .collect();
                let shallow = crate::bridge::Shallow::of(&name, &lowered, &types);
                (Some(crate::project::sha(text.as_bytes())), None, shallow)
            }
            Err(cause) => (None, Some(cause), None),
        };
        rows.push(CoreRow {
            path,
            kappa,
            at,
            digest,
            cause,
            // The embedding's, which `uorust embed --register` stamps on
            // the row by its κ: the evaluator's census is the authority.
            embedded: None,
            blocked: Vec::new(),
            shallow,
        });
    }
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    CoreShard {
        module: module.to_string(),
        rows,
    }
}

/// A dump's text with its allocations numbered by their first mention and
/// its statics named without their build's indices:
/// rustc numbers them in the order the whole build makes them, which varies
/// from one build of core to the next.
pub(crate) fn numbered_allocations(text: &str) -> String {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("alloc") {
        out.push_str(&rest[..at]);
        let after = &rest[at + "alloc".len()..];
        let digits = after.len() - after.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let word_start = !rest[..at].ends_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        if digits > 0 && word_start {
            let n = seen.len();
            let k = *seen.entry(after[..digits].to_string()).or_insert(n);
            out.push_str(&format!("alloc#{k}"));
            rest = &after[digits..];
        } else {
            out.push_str("alloc");
            rest = after;
        }
    }
    out.push_str(rest);
    without_def_ids(&out)
}

/// A dump's text without what names a static by its build: `DefId(0:54051 ~
/// core[59f9]::m::X)` is `DefId(core::m::X)`, its index and the crate's
/// disambiguator varying from one build of core to the next.
fn without_def_ids(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("DefId(") {
        out.push_str(&rest[..at + "DefId(".len()]);
        let after = &rest[at + "DefId(".len()..];
        let after = after
            .find(" ~ ")
            .map_or(after, |i| &after[i + " ~ ".len()..]);
        // The crate's name, then its disambiguator in brackets.
        let name = after.len()
            - after
                .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_')
                .len();
        out.push_str(&after[..name]);
        let tail = &after[name..];
        rest = match tail
            .strip_prefix('[')
            .and_then(|t| t.find(']').map(|i| &t[i + 1..]))
        {
            Some(t) => t,
            None => tail,
        };
    }
    out.push_str(rest);
    out
}

/// A struct core's source declares: its path from core's root, its type
/// parameters and its fields (a tuple struct's by position), each with its
/// type as written.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct CoreStruct {
    pub(crate) path: String,
    pub(crate) params: Vec<String>,
    /// The type each type parameter that has one defaults to, as written:
    /// rustc prints a type with its defaulted arguments left out.
    pub(crate) defaults: BTreeMap<String, String>,
    pub(crate) fields: Vec<(Option<String>, String)>,
    /// For an enum whose variants hold no data, its variants; such an enum
    /// has no fields.
    pub(crate) variants: Option<Vec<String>>,
    /// For an enum whose variants hold data, each variant and its fields.
    #[allow(clippy::type_complexity)]
    pub(crate) data: Option<Vec<(String, Vec<(Option<String>, String)>)>>,
    /// Whether such an enum's variants set their own discriminants.
    pub(crate) explicit: bool,
    /// Such an enum's discriminants, in its variants' order, where each is
    /// a literal or follows one.
    /// Each is held as its low 64 bits, two's complement, as `discriminant`
    /// reads it back: the workspace's own lift holds no wider signed
    /// integer, and `1 << 63` of a `usize` enum is past `i64`'s range.
    pub(crate) values: Option<Vec<i64>>,
    /// The representations its `#[repr(..)]` attributes name (`transparent`,
    /// `u8`, `C`), as written.
    pub(crate) repr: Vec<String>,
    /// Its type parameters bounded `?Sized`, in its generics or its where
    /// clause: every other type parameter is `Sized`.
    pub(crate) unsized_params: Vec<String>,
}

/// A discriminant `CoreStruct::values` holds, read at an integer type of
/// the given signedness.
pub(crate) fn discriminant(held: i64, signed: bool) -> i128 {
    if signed {
        i128::from(held)
    } else {
        i128::from(held.cast_unsigned())
    }
}

impl CoreStruct {
    /// Its name, the last segment of its path.
    pub(crate) fn name(&self) -> &str {
        self.path.rsplit("::").next().unwrap_or(&self.path)
    }
}

/// Exact positions where a standard trait declaration names its implementor.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct SelfSlots {
    pub(crate) returns_self: bool,
    pub(crate) inputs: BTreeMap<usize, String>,
}

/// What core's source declares that names its types: its structs and enums
/// of unit variants, and each module's `use` names, by module and name, to
/// the path each names from core's root.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(from = "DeclarationSnapshot", into = "DeclarationSnapshot")]
pub(crate) struct CoreDecls {
    /// Standard declaration evidence, carried separately from historical MIR graph snapshots.
    self_slots: BTreeMap<String, SelfSlots>,
    pub(crate) structs: Vec<CoreStruct>,
    /// Source schemas with conditional fields or variants need target selection.
    conditional: BTreeSet<String>,
    ambiguous_aliases: BTreeSet<String>,
    ambiguous_uses: BTreeSet<(String, String)>,
    /// The structs and enums a function's body declares, by their paths
    /// through the function's (`try_statx::STATX_STATE`): kept apart from
    /// `structs`, which names are looked up in by their last segment.
    pub(crate) locals: Vec<CoreStruct>,
    uses: BTreeMap<(String, String), String>,
    /// Each free function's generic parameters, types and constants in the
    /// order its signature declares them, by its path from core's root.
    pub(crate) generics: BTreeMap<String, Vec<String>>,
    /// The intrinsics core declares without a body of their own, by path.
    pub(crate) intrinsics: std::collections::BTreeSet<String>,
    /// The traits core declares, by path: a field's trait object names one.
    pub(crate) traits: std::collections::BTreeSet<String>,
    /// The unions core declares (`MaybeUninit`), by path: a path a `use`
    /// names one by resolves to it, though no record is made of it here.
    unions: std::collections::BTreeSet<String>,
    /// Each type alias core declares, by path: the module it is written
    /// in, its generic parameters in order and the type it names.
    aliases: BTreeMap<String, (String, Vec<String>, String)>,
    /// The generic parameters in scope in each method of an impl, its
    /// impl's and its own, by the method's path from core's root through
    /// its type's name (several impls of one type's methods of one name
    /// together).
    pub(crate) methods: BTreeMap<String, std::collections::BTreeSet<String>>,
    /// The type of each const parameter in scope in a function or of a
    /// struct, by its path, as [`CoreDecls::parameters`] finds them.
    consts: BTreeMap<String, BTreeMap<String, String>>,
    /// Each associated type an impl of a trait sets, by the type it is for
    /// (as written), the trait's name and the associated type's: the
    /// module the impl is written in and the type it sets.
    assoc: BTreeMap<(String, String, String), (String, String)>,
    /// Each constant item's type and expression, as written, by its path
    /// from core's root: rustc dumps the MIR of only some (`pub` ones), so
    /// a use of another reads its value from the source.
    pub(crate) items: BTreeMap<String, (String, String)>,
    /// Each type parameter a function's generics bound by `Fn` or `FnOnce`,
    /// by the function's path as [`CoreDecls::parameters`] takes it: the
    /// bound as a type, `impl FnOnce(A) -> R`.
    pub(crate) fn_bounds: BTreeMap<String, BTreeMap<String, String>>,
    /// Each struct's or enum's type parameters' defaults, in order, by its
    /// name (`ControlFlow`: `[None, Some("()")]`): MIR prints a type
    /// without the trailing arguments its defaults give. A name two
    /// declarations give other defaults has none.
    pub(crate) defaults: BTreeMap<String, Option<Vec<Option<String>>>>,
    /// Each trait's type parameters, in order, by its path: a call of its
    /// default method, `<X as Trait<A>>::m`, binds them.
    pub(crate) trait_params: BTreeMap<String, Vec<String>>,
}

impl CoreDecls {
    fn record_trait(&mut self, path: String, item: &syn::ItemTrait) {
        self.traits.insert(path.clone());
        self.trait_params
            .insert(path.clone(), generic_names(&item.generics));
        let conditional = |attrs: &[syn::Attribute]| {
            attrs
                .iter()
                .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
        };
        if !item.generics.params.is_empty() || conditional(&item.attrs) {
            return;
        }
        for member in &item.items {
            let syn::TraitItem::Fn(method) = member else {
                continue;
            };
            if !method.sig.generics.params.is_empty() || conditional(&method.attrs) {
                continue;
            }
            let is_self = |ty: &syn::Type| matches!(ty, syn::Type::Path(p) if p.qself.is_none() && p.path.is_ident("Self"));
            let returns_self =
                matches!(&method.sig.output, syn::ReturnType::Type(_, ty) if is_self(ty));
            let inputs = method
                .sig
                .inputs
                .iter()
                .enumerate()
                .filter_map(|(index, arg)| {
                    let ty =
                        syn::parse_str::<syn::Type>(&super::identity::signature_input(arg)).ok()?;
                    let prefix = match &ty {
                        syn::Type::Reference(r) if is_self(&r.elem) => {
                            if r.mutability.is_some() {
                                "&mut "
                            } else {
                                "&"
                            }
                        }
                        t if is_self(t) => "",
                        _ => return None,
                    };
                    Some((index, prefix.to_string()))
                })
                .collect::<BTreeMap<_, _>>();
            if returns_self || !inputs.is_empty() {
                self.self_slots.insert(
                    format!("{path}::{}", method.sig.ident),
                    SelfSlots {
                        returns_self,
                        inputs,
                    },
                );
            }
        }
    }

    pub(crate) fn dispatch_reference(
        &self,
        module: &str,
        callee: &str,
    ) -> Option<(String, String, String)> {
        let (method, owner, reference) = super::identity::parts(callee)?;
        use quote::ToTokens;
        let reference = syn::parse_str::<syn::TypePath>(&reference).ok()?;
        if reference.qself.is_some()
            || reference
                .path
                .segments
                .iter()
                .rev()
                .skip(1)
                .any(|s| !matches!(s.arguments, syn::PathArguments::None))
        {
            return None;
        }
        let head = reference
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::");
        let head = self.compiler_type_in(module, &head);
        let arguments = reference.path.segments.last()?.arguments.to_token_stream();
        self.traits
            .contains(&head)
            .then(|| (method, owner, format!("core::{head}{arguments}")))
    }

    /// Normalize compiler-library type names through their declared reexports.
    pub(crate) fn compiler_type(&self, text: &str) -> String {
        self.compiler_type_in("", text)
    }

    /// Compiler-owned names retain the module that declares their body.
    pub(crate) fn compiler_type_in(&self, module: &str, text: &str) -> String {
        let instances = Instances {
            decls: self,
            strict: true,
            reserved: BTreeSet::new(),
            by: BTreeMap::new(),
            done: BTreeMap::new(),
            explicit: BTreeSet::new(),
        };
        instances.rooted(module, text, 0)
    }

    /// Each name a `use` brings into a module, by (module, name), with the
    /// path from the crate's root it names.
    pub(crate) fn uses(&self) -> impl Iterator<Item = (&str, &str, &str)> {
        self.uses
            .iter()
            .map(|((m, n), t)| (m.as_str(), n.as_str(), t.as_str()))
    }

    /// The type core's source gives the const parameter `name` in scope in
    /// the function at `path`: its own, its impl's or its type's.
    pub(crate) fn const_type(&self, path: &str, name: &str) -> Option<String> {
        let parent = path.rsplit_once("::").map(|(t, _)| t);
        [Some(path), parent]
            .into_iter()
            .flatten()
            .find_map(|p| self.consts.get(p)?.get(name).cloned())
    }

    /// The generic parameters in scope in the function at `path` from
    /// core's root: a free function's own, or a method's, its impl's and
    /// those of the type it is a method of.
    pub(crate) fn parameters(&self, path: &str) -> std::collections::BTreeSet<String> {
        let mut out: std::collections::BTreeSet<String> = self
            .generics
            .get(path)
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        out.extend(self.methods.get(path).into_iter().flatten().cloned());
        if let Some((ty, _)) = path.rsplit_once("::") {
            for st in self.structs.iter().filter(|s| s.path == ty) {
                out.extend(st.params.iter().cloned());
            }
        }
        out
    }
}

/// Each name a `use` tree binds in `module`, with the path from core's root
/// it names: `crate::`, `core::`, `self::` and `super::` as Rust reads
/// them, and any other path relative to the module.
fn use_names(
    module: &[String],
    prefix: &[String],
    tree: &syn::UseTree,
    out: &mut Vec<(String, String)>,
) {
    let with = |s: String| {
        let mut p = prefix.to_vec();
        p.push(s);
        p
    };
    let use_target = |module: &[String], path: &[String]| -> Vec<String> {
        let mut at: Vec<String> = module.to_vec();
        let mut rest = path;
        match rest.first().map(String::as_str) {
            Some("crate" | "core") => {
                at.clear();
                rest = &rest[1..];
            }
            Some("self") => rest = &rest[1..],
            _ => {}
        }
        while rest.first().map(String::as_str) == Some("super") {
            at.pop();
            rest = &rest[1..];
        }
        at.extend(rest.iter().cloned());
        at
    };
    match tree {
        syn::UseTree::Path(p) => use_names(module, &with(p.ident.to_string()), &p.tree, out),
        syn::UseTree::Name(n) if n.ident == "self" => {
            if let Some(last) = prefix.last() {
                out.push((last.clone(), use_target(module, prefix).join("::")));
            }
        }
        syn::UseTree::Name(n) => out.push((
            n.ident.to_string(),
            use_target(module, &with(n.ident.to_string())).join("::"),
        )),
        syn::UseTree::Rename(r) => out.push((
            r.rename.to_string(),
            use_target(module, &with(r.ident.to_string())).join("::"),
        )),
        syn::UseTree::Group(g) => {
            for t in &g.items {
                use_names(module, prefix, t, out);
            }
        }
        syn::UseTree::Glob(_) => {}
    }
}

/// The const parameters of each impl the dumped path `path` names by its
/// span (`<impl at file:l:c: l:c>`), with their types, read from the impl's
/// header in its source.
fn impl_const_types(root: &Path, path: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut rest = path;
    while let Some(at) = rest.find("<impl at ") {
        let after = &rest[at + "<impl at ".len()..];
        let Some(end) = after.find('>') else {
            break;
        };
        let header = super::impl_header(root, &after[..end]);
        if let Some(im) = header.and_then(|h| {
            syn::parse_str::<syn::ItemImpl>(&format!("{} {{}}", without_constness(&h))).ok()
        }) {
            out.extend(const_types(&im.generics));
        }
        rest = &after[end + 1..];
    }
    out
}

/// An impl's header with what syn does not read left out: the `const`
/// of a const trait impl (`impl<T, const N: usize> const TryFrom<&[T]>
/// for [T; N]`) and its where clause, whose bounds may be `[const]`. Its
/// generics, which are what is read of it, stay as written.
fn without_constness(header: &str) -> String {
    let head = header.split(" where ").next().unwrap_or(header).trim_end();
    let Some(rest) = head.trim_start().strip_prefix("impl") else {
        return head.to_string();
    };
    // The generics' closing `>`, at depth zero.
    let mut depth = 0usize;
    let mut cut = 0;
    if rest.starts_with('<') {
        let chars: Vec<char> = rest.chars().collect();
        for (i, c) in chars.iter().enumerate() {
            match c {
                '<' => depth += 1,
                '>' if i > 0 && chars[i - 1] != '-' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        cut = chars[..=i].iter().map(|c| c.len_utf8()).sum();
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    let (generics, after) = rest.split_at(cut);
    let after = after.trim_start();
    let after = after.strip_prefix("const ").unwrap_or(after);
    format!("impl{generics} {after}")
}

/// An impl's type as its source writes it, without spaces: `[T]`.
fn self_type_text(ty: &syn::Type) -> String {
    quote::quote!(#ty).to_string().replace(' ', "")
}

/// The dumped path `path` with each impl it names by its span written as
/// the impl's type, as [`self_type_text`] writes it: `slice::[T]::as_array`.
fn written_impls(root: &Path, path: &str) -> Option<String> {
    let mut out = String::new();
    let mut rest = path;
    while let Some(at) = rest.find("<impl at ") {
        out.push_str(&rest[..at]);
        let after = &rest[at + "<impl at ".len()..];
        let end = after.find('>')?;
        let header = super::impl_header(root, &after[..end])?;
        let im = syn::parse_str::<syn::ItemImpl>(&format!("{header} {{}}")).ok()?;
        out.push_str(&self_type_text(&im.self_ty));
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Some(out)
}

/// A signature's const parameters, each with its type as written.
fn const_types(g: &syn::Generics) -> BTreeMap<String, String> {
    g.const_params()
        .map(|c| {
            let ty = &c.ty;
            (
                c.ident.to_string(),
                quote::quote!(#ty).to_string().replace(' ', ""),
            )
        })
        .collect()
}

/// A function's generic parameters in the order MIR prints its type
/// arguments: those its signature declares, then one for each argument
/// written `impl Trait`, which rustc adds after them.
fn signature_generic_names(sig: &syn::Signature) -> Vec<String> {
    let mut out = generic_names(&sig.generics);
    for input in &sig.inputs {
        if let syn::FnArg::Typed(t) = input {
            let ty = &t.ty;
            let text = quote::quote!(#ty).to_string();
            if let Some(at) = text.find("impl ") {
                out.push(
                    text[at..]
                        .trim_end_matches([')', ']', '>', ' '])
                        .to_string(),
                );
            }
        }
    }
    out
}

/// A signature's generic parameters, types and constants, in order.
/// The type parameters a declaration's generics bound `?Sized`, in its
/// parameter list or its where clause.
fn maybe_sized(g: &syn::Generics) -> Vec<String> {
    let relaxed = |bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>| {
        bounds
            .iter()
            .any(|b| matches!(b, syn::TypeParamBound::Trait(t) if t.maybe.is_some()))
    };
    let mut out: Vec<String> = g
        .type_params()
        .filter(|t| relaxed(&t.bounds))
        .map(|t| t.ident.to_string())
        .collect();
    for p in g.where_clause.iter().flat_map(|w| w.predicates.iter()) {
        if let syn::WherePredicate::Type(t) = p {
            if let syn::Type::Path(tp) = &t.bounded_ty {
                if let (Some(id), true) = (tp.path.get_ident(), relaxed(&t.bounds)) {
                    if !out.contains(&id.to_string()) {
                        out.push(id.to_string());
                    }
                }
            }
        }
    }
    out
}

fn generic_names(g: &syn::Generics) -> Vec<String> {
    g.params
        .iter()
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => Some(t.ident.to_string()),
            syn::GenericParam::Const(c) => Some(c.ident.to_string()),
            syn::GenericParam::Lifetime(_) => None,
        })
        .collect()
}

/// The defaults a declaration's type parameters are given, by parameter,
/// each as `text` prints a type.
fn generic_defaults(
    g: &syn::Generics,
    text: &dyn Fn(&syn::Type) -> String,
) -> BTreeMap<String, String> {
    g.params
        .iter()
        .filter_map(|p| match p {
            syn::GenericParam::Type(t) => t
                .default
                .as_ref()
                .map(|(_, d)| (t.ident.to_string(), text(d))),
            _ => None,
        })
        .collect()
}

/// Every struct and enum of unit variants of core's source under `root` (the
/// directory holding `library/core/src`), and every module's `use` names: a
/// file's module is its path there.
pub(crate) fn core_decls(root: &Path) -> CoreDecls {
    library_decls(root, &["core"])
}

/// What the sources of the library crates `krates` declare, each item by
/// its path in its own crate (`option::Option`, `path::State`): a crate's
/// bodies print its own items by those paths and another crate's by the
/// same path under that crate's name (`core::option::Option`), which a
/// path's suffix finds ([`crate::embed::same_item`]).
pub(crate) fn library_decls(root: &Path, krates: &[&str]) -> CoreDecls {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
        let Ok(entries) = crate::embed::dir_paths(dir) else {
            return;
        };
        for p in entries {
            if p.is_dir() {
                walk(&p, files);
            } else if p.extension().is_some_and(|x| x == "rs") {
                files.push(p);
            }
        }
    }
    fn items(module: &[String], list: &[syn::Item], out: &mut CoreDecls) {
        // The representations the `#[repr(..)]` attributes of an item name:
        // each name at the list's top level (`repr(C, align(8))`), `align`'s
        // argument not being one.
        let reprs = |attrs: &[syn::Attribute]| {
            let mut out = Vec::new();
            for a in attrs {
                if let syn::Meta::List(l) = &a.meta {
                    if l.path.is_ident("repr") {
                        for tree in l.tokens.clone() {
                            if let proc_macro2::TokenTree::Ident(i) = tree {
                                out.push(i.to_string());
                            }
                        }
                    }
                }
            }
            out
        };
        let at = |name: String| {
            let mut path = module.to_vec();
            path.push(name);
            path.join("::")
        };
        // A type as MIR prints it: a path's segments joined without spaces,
        // a pattern type as `(T) is P`.
        let text = |ty: &syn::Type| {
            let t = quote::quote!(#ty)
                .to_string()
                .replace(" :: ", "::")
                .replace(" < ", "<")
                .replace(" >", ">")
                .replace("& ", "&")
                .replace(" ,", ",")
                .replace(" ;", ";");
            match t
                .strip_prefix("pattern_type ! (")
                .and_then(|r| r.strip_suffix(')'))
            {
                Some(inner) => match inner.split_once(" is ") {
                    Some((base, pat)) => format!("({base}) is {}", pat.replace(' ', "")),
                    None => t,
                },
                None => t,
            }
        };
        // Each type parameter bounded by `Fn`, `FnMut` or `FnOnce` of the
        // generics in scope, and the bound, `impl FnOnce(A) -> R`: the
        // parameter is a function, its one method the function itself. A
        // `FnMut` one is bound to `impl Fn(A) -> R`, the functions among
        // its types (every `Fn` is a `FnMut`, whose `call_mut` changes no
        // environment), which its row's instance states.
        let fn_bounds = |scopes: &[&syn::Generics]| -> BTreeMap<String, String> {
            let mut found = BTreeMap::new();
            let mut bound = |p: String, b: &syn::TypeParamBound| {
                let syn::TypeParamBound::Trait(tb) = b else {
                    return;
                };
                let Some(last) = tb.path.segments.last() else {
                    return;
                };
                let name = last.ident.to_string();
                let syn::PathArguments::Parenthesized(args) = &last.arguments else {
                    return;
                };
                let name = match name.as_str() {
                    "Fn" | "FnMut" => "Fn",
                    "FnOnce" => "FnOnce",
                    _ => return,
                };
                let inputs: Vec<String> = args.inputs.iter().map(|a| text(&a.ty)).collect();
                let output = match &args.output {
                    syn::ReturnType::Default => "()".to_string(),
                    syn::ReturnType::Type(_, t) => text(t),
                };
                found.insert(p, format!("impl {name}({}) -> {output}", inputs.join(", ")));
            };
            for g in scopes {
                for param in &g.params {
                    if let syn::GenericParam::Type(t) = param {
                        for b in &t.bounds {
                            bound(t.ident.to_string(), b);
                        }
                    }
                }
                for pred in g.where_clause.iter().flat_map(|w| &w.predicates) {
                    if let syn::WherePredicate::Type(pt) = pred {
                        let p = text(&pt.bounded_ty);
                        for b in &pt.bounds {
                            bound(p.clone(), b);
                        }
                    }
                }
            }
            found
        };
        for item in list {
            if let syn::Item::Enum(e) = item {
                if e.variants.iter().any(|v| {
                    v.attrs
                        .iter()
                        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                        || v.fields.iter().any(|f| {
                            f.attrs
                                .iter()
                                .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                        })
                }) {
                    out.conditional.insert(at(e.ident.to_string()));
                }
            }
            match item {
                syn::Item::Const(c) => {
                    let e = &c.expr;
                    out.items.insert(
                        at(c.ident.to_string()),
                        (text(&c.ty), quote::quote!(#e).to_string()),
                    );
                }
                syn::Item::Struct(st) => {
                    if st.fields.iter().any(|f| {
                        f.attrs
                            .iter()
                            .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
                    }) {
                        out.conditional.insert(at(st.ident.to_string()));
                    }
                    let ds: Vec<Option<String>> = st
                        .generics
                        .type_params()
                        .map(|t| t.default.as_ref().map(|(_, d)| text(d)))
                        .collect();
                    if ds.iter().any(Option::is_some) {
                        let entry = out.defaults.entry(st.ident.to_string());
                        let was = entry.or_insert_with(|| Some(ds.clone()));
                        if was.as_ref() != Some(&ds) {
                            *was = None;
                        }
                    }
                    let params = generic_names(&st.generics);
                    out.consts
                        .entry(at(st.ident.to_string()))
                        .or_default()
                        .extend(const_types(&st.generics));
                    let fields = st
                        .fields
                        .iter()
                        .map(|f| (f.ident.as_ref().map(ToString::to_string), text(&f.ty)))
                        .collect();
                    out.structs.push(CoreStruct {
                        path: at(st.ident.to_string()),
                        params,
                        defaults: generic_defaults(&st.generics, &text),
                        fields,
                        variants: None,
                        data: None,
                        explicit: false,
                        values: None,
                        repr: reprs(&st.attrs),
                        unsized_params: maybe_sized(&st.generics),
                    });
                }
                syn::Item::Enum(e)
                    if e.generics.params.is_empty()
                        && e.variants.iter().all(|v| v.fields.is_empty()) =>
                {
                    out.structs.push(CoreStruct {
                        path: at(e.ident.to_string()),
                        params: Vec::new(),
                        defaults: BTreeMap::new(),
                        fields: Vec::new(),
                        variants: Some(e.variants.iter().map(|v| v.ident.to_string()).collect()),
                        data: None,
                        explicit: e.variants.iter().any(|v| v.discriminant.is_some()),
                        // Each variant's discriminant, as Rust assigns them:
                        // the literal it sets, or one past the previous.
                        values: {
                            let mut next = Some(0i128);
                            let mut out = Vec::new();
                            for v in &e.variants {
                                let set = v.discriminant.as_ref().map(|(_, x)| {
                                    let text = quote::quote!(#x).to_string().replace(' ', "");
                                    let (neg, digits) = match text.strip_prefix('-') {
                                        Some(d) => (true, d.to_string()),
                                        None => (false, text),
                                    };
                                    let digits = digits.replace('_', "");
                                    // `1 << k`, as an enum of powers sets.
                                    let shifted = digits.split_once("<<").and_then(|(a, b)| {
                                        let (a, b) =
                                            (a.parse::<i128>().ok()?, b.parse::<u32>().ok()?);
                                        a.checked_shl(b).filter(|v| v >> b == a)
                                    });
                                    let n = if shifted.is_some() {
                                        shifted
                                    } else if let Some(h) = digits.strip_prefix("0x") {
                                        i128::from_str_radix(h, 16).ok()
                                    } else if let Some(b) = digits.strip_prefix("0b") {
                                        i128::from_str_radix(b, 2).ok()
                                    } else if let Some(o) = digits.strip_prefix("0o") {
                                        i128::from_str_radix(o, 8).ok()
                                    } else {
                                        digits.parse::<i128>().ok()
                                    };
                                    n.map(|n| if neg { -n } else { n })
                                });
                                let value = match set {
                                    Some(n) => n,
                                    None => next,
                                };
                                out.push(value);
                                next = value.and_then(|n| n.checked_add(1));
                            }
                            out.into_iter()
                                .map(|v| {
                                    v.and_then(|n| {
                                        i64::try_from(n)
                                            .ok()
                                            .or_else(|| u64::try_from(n).ok().map(u64::cast_signed))
                                    })
                                })
                                .collect::<Option<Vec<i64>>>()
                        },
                        repr: reprs(&e.attrs),
                        unsized_params: Vec::new(),
                    });
                }
                syn::Item::Trait(t) => {
                    out.record_trait(at(t.ident.to_string()), t);
                }
                syn::Item::Union(u) => {
                    out.unions.insert(at(u.ident.to_string()));
                }
                syn::Item::Type(t) => {
                    let key = at(t.ident.to_string());
                    let value = (module.join("::"), generic_names(&t.generics), text(&t.ty));
                    if out.aliases.get(&key).is_some_and(|old| old != &value) {
                        out.ambiguous_aliases.insert(key.clone());
                    }
                    out.aliases.insert(key, value);
                }
                // An enum whose variants hold data, over its parameters.
                syn::Item::Enum(e) => {
                    let ds: Vec<Option<String>> = e
                        .generics
                        .type_params()
                        .map(|t| t.default.as_ref().map(|(_, d)| text(d)))
                        .collect();
                    if ds.iter().any(Option::is_some) {
                        let entry = out.defaults.entry(e.ident.to_string());
                        let was = entry.or_insert_with(|| Some(ds.clone()));
                        if was.as_ref() != Some(&ds) {
                            *was = None;
                        }
                    }
                    let data = e
                        .variants
                        .iter()
                        .map(|v| {
                            let fields = v
                                .fields
                                .iter()
                                .map(|f| (f.ident.as_ref().map(ToString::to_string), text(&f.ty)))
                                .collect();
                            (v.ident.to_string(), fields)
                        })
                        .collect();
                    out.structs.push(CoreStruct {
                        path: at(e.ident.to_string()),
                        params: generic_names(&e.generics),
                        defaults: generic_defaults(&e.generics, &text),
                        fields: Vec::new(),
                        variants: None,
                        data: Some(data),
                        explicit: e.variants.iter().any(|v| v.discriminant.is_some()),
                        values: None,
                        repr: reprs(&e.attrs),
                        unsized_params: maybe_sized(&e.generics),
                    });
                }
                // An impl: its methods' generic parameters, and the
                // associated types an impl of a trait sets.
                syn::Item::Impl(im) => {
                    let ty = match &*im.self_ty {
                        syn::Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
                        _ => None,
                    };
                    // A method's const parameters, by its impl's type as
                    // written where no path names it (`[T]::as_array`).
                    let written = self_type_text(&im.self_ty);
                    for it in &im.items {
                        if let syn::ImplItem::Fn(f) = it {
                            let consts = out
                                .consts
                                .entry(at(format!(
                                    "{}::{}",
                                    ty.as_deref().unwrap_or(&written),
                                    f.sig.ident
                                )))
                                .or_default();
                            consts.extend(const_types(&im.generics));
                            consts.extend(const_types(&f.sig.generics));
                        }
                        if let (syn::ImplItem::Fn(f), Some(ty)) = (it, &ty) {
                            let path = at(format!("{ty}::{}", f.sig.ident));
                            // An inherent impl's method, by the impl's type:
                            // its own generic parameters, which a call's
                            // turbofish binds.
                            if im.trait_.is_none() {
                                out.generics
                                    .entry(path.clone())
                                    .or_insert_with(|| signature_generic_names(&f.sig));
                            }
                            let fns = fn_bounds(&[&im.generics, &f.sig.generics]);
                            if !fns.is_empty() {
                                out.fn_bounds.entry(path.clone()).or_default().extend(fns);
                            }
                            out.methods.entry(path).or_default().extend(
                                generic_names(&im.generics)
                                    .into_iter()
                                    .chain(generic_names(&f.sig.generics)),
                            );
                        }
                    }
                    let Some((tr, _)) = &im.trait_ else {
                        continue;
                    };
                    let Some(tname) = tr.segments.last().map(|s| s.ident.to_string()) else {
                        continue;
                    };
                    for it in &im.items {
                        if let syn::ImplItem::Type(t) = it {
                            out.assoc.insert(
                                (text(&im.self_ty), tname.clone(), t.ident.to_string()),
                                (module.join("::"), text(&t.ty)),
                            );
                        }
                    }
                }
                syn::Item::Fn(f) => {
                    // The types its body declares, under its path.
                    let inner: Vec<syn::Item> = f
                        .block
                        .stmts
                        .iter()
                        .filter_map(|st| match st {
                            syn::Stmt::Item(i) => Some(i.clone()),
                            _ => None,
                        })
                        .collect();
                    if !inner.is_empty() {
                        let mut local = CoreDecls::default();
                        let mut path = module.to_vec();
                        path.push(f.sig.ident.to_string());
                        items(&path, &inner, &mut local);
                        out.locals.extend(local.structs);
                        out.locals.extend(local.locals);
                    }
                    out.consts
                        .entry(at(f.sig.ident.to_string()))
                        .or_default()
                        .extend(const_types(&f.sig.generics));
                    let fns = fn_bounds(&[&f.sig.generics]);
                    if !fns.is_empty() {
                        out.fn_bounds.insert(at(f.sig.ident.to_string()), fns);
                    }
                    out.generics
                        .insert(at(f.sig.ident.to_string()), signature_generic_names(&f.sig));
                }
                // A function without a body, as core declares an intrinsic.
                syn::Item::Verbatim(tokens) => {
                    if let Ok(f) = syn::parse2::<syn::ForeignItemFn>(tokens.clone()) {
                        let path = at(f.sig.ident.to_string());
                        if f.attrs.iter().any(|a| a.path().is_ident("rustc_intrinsic")) {
                            out.intrinsics.insert(path.clone());
                        }
                        out.consts
                            .entry(path.clone())
                            .or_default()
                            .extend(const_types(&f.sig.generics));
                        out.generics.insert(path, signature_generic_names(&f.sig));
                    }
                    // A `const trait`, which syn reads as tokens: the trait
                    // with `const` left out.
                    let ts: Vec<proc_macro2::TokenTree> = tokens.clone().into_iter().collect();
                    let word = |t: &proc_macro2::TokenTree, s: &str| matches!(t, proc_macro2::TokenTree::Ident(i) if i == s);
                    let at_const = ts
                        .windows(2)
                        .position(|w| word(&w[0], "const") && word(&w[1], "trait"));
                    if let Some(c) = at_const {
                        let rest: proc_macro2::TokenStream = ts
                            .iter()
                            .enumerate()
                            .filter(|(i, _)| *i != c)
                            .map(|(_, t)| t.clone())
                            .collect();
                        if let Ok(t) = syn::parse2::<syn::ItemTrait>(rest) {
                            out.record_trait(at(t.ident.to_string()), &t);
                        }
                    }
                }
                syn::Item::Use(u) => {
                    let mut names = Vec::new();
                    use_names(module, &[], &u.tree, &mut names);
                    for (name, target) in names {
                        let key = (module.join("::"), name);
                        if out.uses.get(&key).is_some_and(|old| old != &target) {
                            out.ambiguous_uses.insert(key.clone());
                        }
                        out.uses.insert(key, target);
                    }
                }
                syn::Item::Mod(m) => {
                    if let Some((_, inner)) = &m.content {
                        let mut path = module.to_vec();
                        path.push(m.ident.to_string());
                        items(&path, inner, out);
                    }
                }
                _ => {}
            }
        }
    }
    let mut files = Vec::new();
    for krate in krates {
        let src = root.join("library").join(krate).join("src");
        let mut found = Vec::new();
        walk(&src, &mut found);
        found.sort();
        files.extend(found.into_iter().map(|f| (src.clone(), f)));
    }
    let mut out = CoreDecls::default();
    // Every file first, for the macros each declares; each file's items
    // are then read with its invocations of them expanded.
    let mut read: Vec<(Vec<String>, Vec<syn::Item>)> = Vec::new();
    let mut macros = crate::expand::Macros::default();
    for (src, file) in files {
        let Ok(text) = crate::embed::read_text(&file) else {
            continue;
        };
        let Ok(parsed) = syn::parse_file(&text).or_else(|_| {
            let tokens: proc_macro2::TokenStream = text.parse()?;
            syn::parse2::<syn::File>(without_const_traits(tokens))
        }) else {
            continue;
        };
        macros.collect(&parsed.items);
        let rel = file.strip_prefix(&src).unwrap_or(&file).with_extension("");
        let mut module: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        if matches!(module.last().map(String::as_str), Some("mod" | "lib")) {
            module.pop();
        }
        read.push((module, parsed.items));
    }
    let reread = |tokens: proc_macro2::TokenStream| {
        syn::parse2::<syn::File>(tokens.clone())
            .or_else(|_| syn::parse2::<syn::File>(without_const_traits(tokens)))
            .ok()
            .map(|f| f.items)
    };
    for (module, parsed) in read {
        items(&module, &macros.expand(parsed, &reread), &mut out);
    }
    out
}

/// `tokens` without the const-trait syntax core is written in and syn does
/// not read: the `const` of `impl const Trait` and `impl<..> const Trait`,
/// and the `const`, `[const]` and `~const` of a bound. What is left declares the
/// same items.
/// Source-only evidence for non-specializable blanket constant defaults.
/// The trait and impl must be unconditional siblings in the same source scope.
#[cfg(test)]
pub(super) fn unconditional_constant_defaults(root: &Path) -> BTreeSet<String> {
    fn conditional(attrs: &[syn::Attribute]) -> bool {
        attrs
            .iter()
            .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
    }
    fn visit(module: &str, items: &[syn::Item], out: &mut BTreeSet<String>) {
        let local: BTreeSet<String> = items
            .iter()
            .filter_map(|item| match item {
                syn::Item::Trait(t)
                    if !conditional(&t.attrs)
                        && t.generics.params.is_empty()
                        && t.items.iter().any(
                            |i| matches!(i,syn::TraitItem::Const(c) if c.default.is_some()),
                        ) =>
                {
                    Some(t.ident.to_string())
                }
                _ => None,
            })
            .collect();
        for item in items {
            match item {
                syn::Item::Impl(im)
                    if !conditional(&im.attrs)
                        && im.modifiers.defaultness.is_none()
                        && im.modifiers.polarity.is_none()
                        && im.generics.where_clause.is_none()
                        && !im
                            .items
                            .iter()
                            .any(|i| matches!(i, syn::ImplItem::Const(_))) =>
                {
                    let [syn::GenericParam::Type(param)] =
                        im.generics.params.iter().collect::<Vec<_>>().as_slice()
                    else {
                        continue;
                    };
                    if !param.bounds.is_empty() || param.default.is_some() {
                        continue;
                    }
                    let syn::Type::Path(owner) = &*im.self_ty else {
                        continue;
                    };
                    if owner.qself.is_some() || !owner.path.is_ident(&param.ident) {
                        continue;
                    }
                    let Some((tr, _)) = &im.trait_ else { continue };
                    let Some(name) = tr.get_ident().map(ToString::to_string) else {
                        continue;
                    };
                    if local.contains(&name) {
                        out.insert(if module.is_empty() {
                            name
                        } else {
                            format!("{module}::{name}")
                        });
                    }
                }
                syn::Item::Mod(m) if !conditional(&m.attrs) => {
                    if let Some((_, items)) = &m.content {
                        let path = if module.is_empty() {
                            m.ident.to_string()
                        } else {
                            format!("{module}::{}", m.ident)
                        };
                        visit(&path, items, out);
                    }
                }
                _ => {}
            }
        }
    }
    let src = root.join("library/core/src");
    let mut pending = vec![src.clone()];
    let mut out = BTreeSet::new();
    while let Some(dir) = pending.pop() {
        for file in crate::embed::dir_paths(&dir).unwrap() {
            if file.is_dir() {
                pending.push(file);
                continue;
            }
            if file.extension().is_none_or(|s| s != "rs") {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            let parsed = syn::parse_file(&text).or_else(|_| {
                let tokens: proc_macro2::TokenStream = text.parse()?;
                syn::parse2::<syn::File>(without_const_traits(tokens))
            });
            let Ok(parsed) = parsed else { continue };
            if conditional(&parsed.attrs) {
                continue;
            }
            let relative = file.strip_prefix(&src).unwrap().with_extension("");
            let mut parts: Vec<_> = relative
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            if matches!(parts.last().map(String::as_str), Some("mod" | "lib")) {
                parts.pop();
            }
            visit(&parts.join("::"), &parsed.items, &mut out);
        }
    }
    out
}

fn without_const_traits(tokens: proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    use proc_macro2::{Group, TokenTree};
    let is = |t: &TokenTree, s: &str| matches!(t, TokenTree::Ident(i) if i == s);
    let punct = |t: &TokenTree, c: char| matches!(t, TokenTree::Punct(p) if p.as_char() == c);
    let mut out: Vec<TokenTree> = Vec::new();
    // Within an impl's generics, the depth of their angle brackets.
    let mut generics: Option<usize> = None;
    let mut after_impl = false;
    let mut iter = tokens.into_iter().peekable();
    while let Some(t) = iter.next() {
        if after_impl && is(&t, "const") {
            after_impl = false;
            continue;
        }
        // A bound `T: const Trait` or `A + const Trait`.
        if is(&t, "const") && out.last().is_some_and(|l| punct(l, ':') || punct(l, '+')) {
            continue;
        }
        if punct(&t, '~') && iter.peek().is_some_and(|n| is(n, "const")) {
            iter.next();
            continue;
        }
        if let TokenTree::Group(g) = &t {
            let inner: Vec<TokenTree> = g.stream().into_iter().collect();
            if g.delimiter() == proc_macro2::Delimiter::Bracket
                && inner.len() == 1
                && is(&inner[0], "const")
            {
                continue;
            }
            let mut ng = Group::new(g.delimiter(), without_const_traits(g.stream()));
            ng.set_span(g.span());
            out.push(TokenTree::Group(ng));
            after_impl = false;
            continue;
        }
        // The `>` of `->` closes no bracket.
        let arrow = out.last().is_some_and(|l| punct(l, '-'));
        match generics {
            _ if arrow => {}
            Some(d) if punct(&t, '<') => generics = Some(d + 1),
            Some(1) if punct(&t, '>') => {
                generics = None;
                after_impl = true;
                out.push(t);
                continue;
            }
            Some(d) if punct(&t, '>') => generics = Some(d - 1),
            _ => {}
        }
        if generics.is_none() {
            after_impl = is(&t, "impl");
            if after_impl && iter.peek().is_some_and(|n| punct(n, '<')) {
                out.push(t);
                out.push(iter.next().expect("peeked"));
                generics = Some(1);
                after_impl = false;
                continue;
            }
        }
        out.push(t);
    }
    out.into_iter().collect()
}

/// The types a type as MIR prints it is built of, itself first: the
/// referents of its references, the elements of its arrays and slices, the
/// fields of its tuples and the arguments of its paths.
fn components(text: &str, out: &mut Vec<String>) {
    let mut t = text.trim();
    while let Some(r) = t
        .strip_prefix('&')
        .or_else(|| t.strip_prefix("*const "))
        .or_else(|| t.strip_prefix("*mut "))
    {
        t = r.trim_start();
        if let Some(r) = t.strip_prefix('\'') {
            t = r.split_once(' ').map_or("", |(_, r)| r);
        }
        t = t.strip_prefix("mut ").unwrap_or(t).trim_start();
    }
    if let Some(inner) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        components(parse::split_top(inner, ';')[0], out);
        return;
    }
    if let Some(inner) = t.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
        for p in parse::split_top(inner, ',') {
            components(p, out);
        }
        return;
    }
    if t.is_empty() {
        return;
    }
    out.push(t.to_string());
    if let Some(open) = t.find('<') {
        for a in parse::split_top(t[open + 1..].strip_suffix('>').unwrap_or(""), ',') {
            components(a, out);
        }
    }
}

/// Core's declared types in a body's scope, instantiated as its bodies
/// mention them.
struct Instances<'a> {
    decls: &'a CoreDecls,
    strict: bool,
    reserved: BTreeSet<String>,
    /// Each declared path, where one declaration (or one enum declared once
    /// for each configuration) has it.
    by: BTreeMap<String, CoreStruct>,
    /// Each instance's lifted name, or `None` where it does not lift, by its
    /// path from core's root and arguments.
    done: BTreeMap<String, Option<String>>,
    explicit: std::collections::BTreeSet<String>,
}

impl Instances<'_> {
    /// The declared path `path` names from core's root, through the `use`
    /// names that re-export it.
    fn canonical(&self, path: &str, depth: usize) -> Option<String> {
        if self.strict && self.decls.ambiguous_aliases.contains(path) {
            return None;
        }
        if self.by.contains_key(path)
            || self.decls.structs.iter().any(|schema| schema.path == path)
            || self.decls.traits.contains(path)
            || self.decls.unions.contains(path)
            || self.decls.aliases.contains_key(path)
        {
            return Some(path.to_string());
        }
        let (module, name) = path.rsplit_once("::").unwrap_or(("", path));
        let target = self
            .decls
            .uses
            .get(&(module.to_string(), name.to_string()))
            .filter(|_| {
                !self.strict
                    || !self
                        .decls
                        .ambiguous_uses
                        .contains(&(module.to_string(), name.to_string()))
            })?;
        (depth < 16 && target != path).then(|| self.canonical(target, depth + 1))?
    }

    /// The declared path `path`, written in `module`, names: through the
    /// module's `use` name for its first segment, else from the module or
    /// from core's root.
    fn resolve(&self, module: &str, path: &str) -> Option<String> {
        // `crate::`, `self::` and `super::` as Rust reads them.
        let mut at: Vec<&str> = module.split("::").filter(|s| !s.is_empty()).collect();
        let mut rest_path = path;
        let mut relative = false;
        loop {
            if let Some(r) = rest_path.strip_prefix("crate::") {
                at.clear();
                rest_path = r;
            } else if let Some(r) = rest_path.strip_prefix("self::") {
                rest_path = r;
            } else if let Some(r) = rest_path.strip_prefix("super::") {
                at.pop();
                rest_path = r;
            } else {
                break;
            }
            relative = true;
        }
        if relative {
            return self.resolve(&at.join("::"), rest_path);
        }
        let (head, rest) = path
            .split_once("::")
            .map_or((path, None), |(h, r)| (h, Some(r)));
        if let Some(t) = self
            .decls
            .uses
            .get(&(module.to_string(), head.to_string()))
            .filter(|_| {
                !self.strict
                    || !self
                        .decls
                        .ambiguous_uses
                        .contains(&(module.to_string(), head.to_string()))
            })
        {
            let full = rest.map_or_else(|| t.clone(), |r| format!("{t}::{r}"));
            return self.canonical(&full, 0);
        }
        let local = if module.is_empty() {
            path.to_string()
        } else {
            format!("{module}::{path}")
        };
        self.canonical(&local, 0)
            .or_else(|| self.canonical(path, 0))
    }

    /// The declared path a path as MIR prints it names: from core's root,
    /// or the one declared path it ends.
    fn printed(&self, path: &str) -> Option<String> {
        if let Some(p) = self.canonical(path, 0) {
            return Some(p);
        }
        let tail = format!("::{path}");
        let mut ends = self.by.keys().filter(|p| p.ends_with(&tail));
        match (ends.next(), ends.next()) {
            (Some(p), None) => Some(p.clone()),
            _ => None,
        }
    }

    /// `text`, a type written in `module`, with each path that names a
    /// declared type written from core's root, and each type alias written
    /// as the type it names at its arguments (`depth` aliases deep).
    fn rooted(&self, module: &str, text: &str, depth: usize) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if (c.is_ascii_alphabetic() || c == '_') && !(i > 0 && chars[i - 1] == '\'') {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric()
                        || chars[i] == '_'
                        || (chars[i] == ':'
                            && chars.get(i + 1) == Some(&':')
                            && chars
                                .get(i + 2)
                                .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_')))
                {
                    i += if chars[i] == ':' { 2 } else { 1 };
                }
                let word: String = chars[start..i].iter().collect();
                let word = if self.strict {
                    word.strip_prefix("std::")
                        .or_else(|| word.strip_prefix("core::"))
                        .unwrap_or(&word)
                        .to_string()
                } else {
                    word
                };
                let path = self.resolve(module, &word).unwrap_or(word);
                let Some((at, params, target)) =
                    self.decls.aliases.get(&path).filter(|_| depth < 16)
                else {
                    out.push_str(&path);
                    continue;
                };
                // The alias's arguments, each written from core's root.
                let mut args = Vec::new();
                if chars.get(i) == Some(&'<') {
                    let mut level = 0usize;
                    let open = i;
                    while i < chars.len() {
                        match chars[i] {
                            '<' => level += 1,
                            '>' if chars[i - 1] != '-' => {
                                level -= 1;
                                if level == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        i += 1;
                    }
                    let inner: String = chars[open + 1..i.min(chars.len())].iter().collect();
                    i += 1;
                    args = parse::split_top(&inner, ',')
                        .into_iter()
                        .map(str::trim)
                        .filter(|a| !a.is_empty() && !a.starts_with('\''))
                        .map(|a| self.rooted(module, a, depth + 1))
                        .collect();
                }
                if args.len() != params.len() {
                    out.push_str(&path);
                    continue;
                }
                let binds: BTreeMap<String, String> = params.iter().cloned().zip(args).collect();
                let named = super::stdlib::substitute(target, &binds);
                out.push_str(&self.rooted(at, &named, depth + 1));
            } else {
                out.push(c);
                i += 1;
            }
        }
        out
    }

    /// The lifted name of the declared type `path` at `args`, each of its
    /// fields' types lifted first.
    fn instance(&mut self, path: &str, args: &[&str], types: &mut Types) -> Option<String> {
        let key = self.rooted("", &format!("{path}<{}>", args.join(",")), 0);
        if let Some(n) = self.done.get(&key) {
            return n.clone();
        }
        self.done.insert(key.clone(), None);
        // A type the std table models (a lang item core builds of raw
        // pointers, as `fmt::Arguments`) is the table's.
        if super::stdlib::model_type(&format!("core::{path}"), &[]).is_some() {
            return None;
        }
        let st = self.by.get(path)?.clone();
        if self.strict
            && (st.variants.is_some()
                || st.data.is_some()
                || args.iter().any(|arg| {
                    super::lower::ty(arg, types).is_err()
                        || super::lower::ty(arg, types).is_ok_and(|t| !t.parameters().is_empty())
                }))
        {
            return None;
        }
        // An enum the scope lifts as its own, of the same variants, keeps
        // its lift.
        let own = types.resolve(st.name());
        if types
            .enums
            .get(&own)
            .is_some_and(|vs| Some(vs) == st.variants.as_ref())
        {
            self.done.insert(key, Some(own.clone()));
            return Some(own);
        }
        let mut parts: Vec<&str> = vec!["core"];
        parts.extend(path.split("::"));
        if st.variants.is_some() {
            let name = crate::lex::pascal(&parts);
            if st.explicit {
                self.explicit.insert(name.clone());
            }
            types
                .enums
                .insert(name.clone(), st.variants.clone().unwrap_or_default());
            types.aliases.insert(path.to_string(), name.clone());
            self.done.insert(key, Some(name.clone()));
            return Some(name);
        }
        if st.params.len() != args.len() {
            return None;
        }
        let module = path.rsplit_once("::").map_or("", |(m, _)| m);
        let binds: BTreeMap<String, String> = st
            .params
            .iter()
            .cloned()
            .zip(args.iter().map(|a| (*a).to_string()))
            .collect();
        // A field's type at the instance's arguments, from core's root: an
        // associated type of an argument (`T::NonZeroInner`) is the type
        // the one impl that sets it for that argument sets, read in the
        // impl's module.
        let field = |cx: &mut Self, t: &str, types: &mut Types| -> Option<lift::Ty> {
            // `T::Assoc`, which substitution leaves as a path, with `T`
            // bound first.
            let t = match t.split_once("::") {
                Some((p, assoc)) if binds.contains_key(p) && !assoc.contains("::") => {
                    format!("{}::{assoc}", binds[p])
                }
                _ => super::stdlib::substitute(t, &binds),
            };
            let projected = t
                .strip_prefix('<')
                .and_then(|r| r.split_once(" as "))
                .and_then(|(base, rest)| {
                    Some((base.to_string(), rest.rsplit_once(">::")?.1.to_string()))
                })
                .or_else(|| {
                    t.rsplit_once("::")
                        .map(|(b, a)| (b.to_string(), a.to_string()))
                });
            let set: Vec<String> = projected
                .map(|(base, assoc)| {
                    cx.decls
                        .assoc
                        .iter()
                        // A generic associated type is set by its name:
                        // `P::Searcher<'a>` is the impl's `type Searcher<'a>`.
                        .filter(|((ty, _, a), _)| {
                            *ty == base && a.as_str() == assoc.split('<').next().unwrap_or(&assoc)
                        })
                        .map(|(_, (m, to))| cx.rooted(m, to, 0))
                        .collect()
                })
                .unwrap_or_default();
            let t = match set.as_slice() {
                [one] => one.clone(),
                _ => cx.rooted(module, &t, 0),
            };
            cx.mention(&t, types);
            super::lower::ty(&t, types).ok()
        };
        parts.extend(args.iter().copied());
        let mut name = crate::lex::pascal(&parts);
        if self.strict && !args.is_empty() {
            let actual: Vec<_> = args
                .iter()
                .map(|arg| super::lower::ty(arg, types).ok())
                .collect::<Option<_>>()?;
            name.push_str(&crate::project::sha(
                format!("library-record/1\0{path}\0{actual:?}").as_bytes(),
            ));
        }
        if self.strict && self.reserved.contains(&name) {
            return None;
        }
        let text = if args.is_empty() {
            path.to_string()
        } else {
            format!("{path}<{}>", args.join(", "))
        };
        // An enum the lift has its own type for, `Option` or `Result`,
        // keeps that type.
        if st.data.is_some() && super::lower::ty(&text, types).is_ok() {
            return None;
        }
        if let Some(data) = &st.data {
            let mut variants = Vec::new();
            for (v, fs) in data {
                let mut lifted = Vec::new();
                for (f, t) in fs {
                    lifted.push((f.clone(), field(self, t, types)?));
                }
                variants.push((v.clone(), lifted));
            }
            if st.explicit {
                self.explicit.insert(name.clone());
            }
            types.datas.insert(name.clone(), variants);
            types.aliases.insert(text, name.clone());
            self.done.insert(key, Some(name.clone()));
            return Some(name);
        }
        let mut fields = Vec::new();
        let mut lent = Vec::new();
        for (i, (fname, t)) in st.fields.iter().enumerate() {
            let ft = field(self, t, types)?;
            if super::lower::mut_target(t).is_some() {
                lent.push((
                    i,
                    self.rooted(module, &super::stdlib::substitute(t, &binds), 0),
                ));
            }
            fields.push((
                fname
                    .as_deref()
                    .map_or_else(|| format!("item{i}"), lift::local_name),
                ft,
            ));
        }
        if self.strict && fields.iter().any(|(_, t)| !t.parameters().is_empty()) {
            return None;
        }
        if self.strict && fields.is_empty() {
            types.enums.insert(name.clone(), vec!["mk".into()]);
        }
        // A struct of one pattern-typed field holds the values its pattern
        // admits.
        if let [(_, raw)] = st.fields.as_slice() {
            if let Some((base, pat)) = raw.strip_prefix('(').and_then(|r| r.split_once(") is ")) {
                types
                    .valid
                    .insert(name.clone(), (base.to_string(), pat.to_string()));
            }
        }
        types.structs.insert(name.clone(), fields);
        if !lent.is_empty() {
            types.borrowing.insert(name.clone(), lent);
        }
        types.aliases.insert(text, name.clone());
        self.done.insert(key, Some(name.clone()));
        Some(name)
    }

    /// Each declared type `text` (as MIR prints it) is built of, lifted and
    /// named as it is printed.
    fn mention(&mut self, text: &str, types: &mut Types) {
        let mut parts = Vec::new();
        components(text, &mut parts);
        // Arguments before the types they are arguments of.
        for c in parts.into_iter().rev() {
            // Its path and its type arguments, lifetimes left out.
            let (path, args) = match c.find('<') {
                Some(open) => (
                    c[..open].trim_end_matches("::"),
                    parse::split_top(c[open + 1..].strip_suffix('>').unwrap_or(""), ',')
                        .into_iter()
                        .map(str::trim)
                        .filter(|a| !a.is_empty() && !a.starts_with('\''))
                        .collect(),
                ),
                None => (c.as_str(), Vec::new()),
            };
            let Some(declared) = self.printed(path) else {
                continue;
            };
            let canonical = self.rooted("", &c, 0);
            let existing = types
                .aliases
                .get(&canonical)
                .filter(|name| {
                    types.native_views.get(*name) == Some(&lift::Ty::Named((*name).clone()))
                })
                .cloned();
            if let Some(n) = existing.or_else(|| self.instance(&declared, &args, types)) {
                types
                    .aliases
                    .entry(super::lower::without_lifetimes(&c))
                    .or_insert_with(|| n.clone());
                types.aliases.entry(c.clone()).or_insert_with(|| n.clone());
                types.aliases.entry(canonical).or_insert(n);
            }
        }
    }
}

/// Each instance of a core struct the bodies' (and closures') locals mention, as MIR prints
/// it, added to core's scope: a struct whose fields lift is a record of
/// those fields at the instance's arguments, named by its path and
/// arguments, each field's type read in the struct's module through its
/// `use` names. An enum of unit variants core declares once for each
/// configuration (as it does by pointer width) is one enum of all its
/// declarations' variants; a path two other declarations have names
/// neither. The enums whose variants set their own discriminants are
/// returned: a switch on one is residue.
fn instantiate_structs(
    types: &mut Types,
    link: &super::link::CoreLink,
    bodies: &[(IrBody, String, String)],
    closures: &BTreeMap<String, IrBody>,
) -> std::collections::BTreeSet<String> {
    let decls = &link.decls;
    let mut groups: BTreeMap<&str, Vec<&CoreStruct>> = BTreeMap::new();
    for s in &decls.structs {
        groups.entry(s.path.as_str()).or_default().push(s);
    }
    let mut by = BTreeMap::new();
    for (path, group) in groups {
        let one = match group.as_slice() {
            [one] => (*one).clone(),
            all if all.iter().all(|s| s.variants.is_some()) => {
                let mut vs: Vec<String> = Vec::new();
                for v in all.iter().flat_map(|s| s.variants.iter().flatten()) {
                    if !vs.contains(v) {
                        vs.push(v.clone());
                    }
                }
                CoreStruct {
                    variants: Some(vs),
                    explicit: all.iter().any(|s| s.explicit),
                    ..all[0].clone()
                }
            }
            _ => continue,
        };
        by.insert(path.to_string(), one);
    }
    let mut cx = Instances {
        decls,
        strict: false,
        reserved: BTreeSet::new(),
        by,
        done: BTreeMap::new(),
        explicit: std::collections::BTreeSet::new(),
    };
    let mut mentioned: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for (body, _, _) in bodies {
        mentioned.extend(body.locals.iter().map(String::as_str));
    }
    for body in closures.values() {
        mentioned.extend(body.locals.iter().map(String::as_str));
    }
    // And those of every body of core's, which a call into another
    // module's body lowers with.
    mentioned.extend(link.locals.iter().map(String::as_str));
    // The types the std table's models build values of.
    mentioned.extend(
        super::stdlib::table()
            .instantiate
            .iter()
            .map(String::as_str),
    );
    for text in mentioned {
        cx.mention(text, types);
    }
    // Each associated type an impl sets to a struct of core's, under the
    // projection that names it, `<X as Trait>::Assoc` (see
    // `lower::ty`): an instance's locals name `<char as
    // str::pattern::Pattern>::Searcher<'_>`, `CharSearcher`.
    for ((x, tr, a), (m, to)) in decls.assoc.clone() {
        let target = cx.rooted(&m, &to, 0);
        cx.mention(&target, types);
        if let Some(n) = types.aliases.get(&target).cloned() {
            types
                .aliases
                .entry(format!("<{x} as {tr}>::{a}"))
                .or_insert(n);
        }
    }
    cx.explicit
}

/// The type parameters of a dumped body, each bound to [`CANONICAL`]: the
/// bare capitalized names its locals' types mention (rustc prints those
/// types by their paths, so a bare name is a parameter), `Self`, and those
/// of its signature's types that `declared` holds (the signature prints a
/// type by its bare name too). A const parameter is bound to `#`: a bare
/// name in an array's length, or one a type mentions that the body also
/// reads as a value, `const N` (a constant item is never a type's bare
/// name).
pub(crate) fn canonical_bindings(
    text: &str,
    declared: &dyn Fn(&str) -> bool,
    const_type: &dyn Fn(&str) -> Option<String>,
) -> BTreeMap<String, String> {
    // Each bare name in the types, with whether one mention is a length.
    let mut names: BTreeMap<String, bool> = BTreeMap::new();
    for (signature, ty) in signature_and_local_types(text) {
        let chars: Vec<char> = ty.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_alphabetic() || c == '_' || c == '\'' {
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let before: String = chars[..start].iter().collect();
                let after: String = chars[i..].iter().collect();
                let segment = before.ends_with("::") || after.starts_with("::");
                let named = before.ends_with(" as ")
                    || before.ends_with("dyn ")
                    || before.ends_with("impl ")
                    || after.starts_with('<')
                    || after.starts_with('(')
                    || after.starts_with(" =")
                    || after.starts_with('=');
                let bare = word.starts_with(|c: char| c.is_ascii_uppercase());
                if bare && !segment && !named && (!signature || declared(&word)) {
                    let length = before.trim_end().ends_with(';');
                    *names.entry(word).or_default() |= length;
                }
            } else {
                i += 1;
            }
        }
    }
    // The names the body reads as values: `const N`, not `*const T`.
    let mut values = std::collections::BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find("const ") {
        let pointer = rest[..at].ends_with('*');
        let after = &rest[at + "const ".len()..];
        let word: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let path = after[word.len()..].starts_with([':', '<', '(']);
        if !pointer && !path && !word.is_empty() {
            values.insert(word);
        }
        rest = after;
    }
    names
        .into_iter()
        .map(|(word, length)| {
            let bound = if length || values.contains(&word) {
                const_marker(&word, const_type(&word).as_deref())
            } else {
                CANONICAL.to_string()
            };
            (word, bound)
        })
        .collect()
}

/// `line` with each associated type of a type parameter, `<I as
/// Iterator>::Item` (which rustc leaves unnormalized only where the
/// body's bounds do not fix it), written as the parameter itself: within
/// the body it is a type of its own about which only its bounds say
/// anything, as the parameter is, so the census instantiates it at the
/// parameter's binding too. Nested projections fold from the inside.
fn opaque_projections(line: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = line.to_string();
    'again: loop {
        let mut from = 0;
        while let Some(at) = out[from..].find('<').map(|i| i + from) {
            from = at + 1;
            let rest = &out[at + 1..];
            let word: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !params.contains_key(&word) || !rest[word.len()..].starts_with(" as ") {
                continue;
            }
            // The `>` closing this `<`, then `::Name`.
            let mut depth = 0i64;
            let mut close = None;
            let mut prev = ' ';
            for (i, c) in out[at..].char_indices() {
                match c {
                    '<' => depth += 1,
                    '>' if prev != '-' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(at + i);
                            break;
                        }
                    }
                    _ => {}
                }
                prev = c;
            }
            let Some(close) = close else {
                continue;
            };
            let Some(after) = out[close + 1..].strip_prefix("::") else {
                continue;
            };
            let name: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            // An associated type, `Item`: not a method, `next(..)`, nor
            // a constant, `MAX`.
            let ty = name.starts_with(|c: char| c.is_ascii_uppercase())
                && name.chars().any(|c| c.is_ascii_lowercase());
            let next = after[name.len()..].chars().next();
            if !ty || matches!(next, Some('(' | ':')) {
                continue;
            }
            // A pointee's `Metadata` is fixed by core for every type (the
            // unit for a sized one, a slice's length), never opaque: the
            // lowering reads it (see `lower::ty`).
            if name == "Metadata" && out[at..close].ends_with("Pointee") {
                continue;
            }
            let end = close + 1 + "::".len() + name.len();
            out.replace_range(at..end, &word);
            continue 'again;
        }
        return out;
    }
}

/// The census's binding of the const parameter `name` of type `ty`:
/// `#usize_N`, which no body takes as a type and a lowered body reads as
/// a parameter of that type (`#_N` where the source gives no type).
pub(crate) fn const_marker(name: &str, ty: Option<&str>) -> String {
    format!("#{}_{name}", ty.unwrap_or(""))
}

/// The const parameter a marker [`const_marker`] wrote stands for: its
/// type, where known, and its name.
pub(crate) fn const_of_marker(marker: &str) -> Option<(Option<&str>, &str)> {
    let (ty, name) = marker.strip_prefix('#')?.split_once('_')?;
    Some(((!ty.is_empty()).then_some(ty), name))
}

/// The texts of a dumped body's types, each with whether its `fn` line
/// writes it: its parameters' and its return type's, and each local's.
fn signature_and_local_types(text: &str) -> Vec<(bool, &str)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("let ") {
            if let Some((_, ty)) = rest.split_once(": ") {
                out.push((false, ty.trim_end_matches(';')));
            }
            continue;
        }
        if !line.starts_with("fn ") {
            continue;
        }
        let line = line.trim_end_matches('{').trim_end();
        let (head, ret) = line.rsplit_once(" -> ").unwrap_or((line, ""));
        if !ret.is_empty() {
            out.push((true, ret));
        }
        let Some(open) = head.find("(_") else {
            continue;
        };
        let Some(params) = head[open + 1..].strip_suffix(')') else {
            continue;
        };
        for p in parse::split_top(params, ',') {
            if let Some((_, ty)) = p.split_once(": ") {
                out.push((true, ty.trim()));
            }
        }
    }
    out
}

/// Write each shard's rows to `<module>.toml` in the register `dir`, then
/// the summary over every module file the register holds.
pub fn write_core_register(dir: &Path, shards: &[CoreShard]) -> Result<(), UorustError> {
    write_register(&Scope::core(super::spec::TOOLCHAIN), dir, shards)
}

/// Write each shard's rows to `<module>.toml` in the register `dir` of the
/// crate `scope` names, then the summary over every module file it holds.
pub fn write_register(scope: &Scope, dir: &Path, shards: &[CoreShard]) -> Result<(), UorustError> {
    let io = |p: &Path, e: std::io::Error| UorustError::Tool(format!("{}: {e}", p.display()));
    std::fs::create_dir_all(dir).map_err(|e| io(dir, e))?;
    for s in shards {
        let mut rows = String::new();
        for r in &s.rows {
            let _ = writeln!(
                rows,
                "[[fn]]\npath = {}\nkappa = \"{}\"",
                toml_quote(&r.path),
                r.kappa
            );
            if !r.at.is_empty() {
                let _ = writeln!(rows, "at = {}", toml_quote(&r.at));
            }
            if let Some(e) = &r.embedded {
                let _ = writeln!(rows, "embedded = \"{e}\"");
            }
            if !r.blocked.is_empty() {
                let quoted: Vec<String> = r.blocked.iter().map(|b| toml_quote(b)).collect();
                let _ = writeln!(rows, "blocked = [{}]", quoted.join(", "));
            }
            match (&r.digest, &r.cause) {
                (Some(d), _) => {
                    let _ = writeln!(rows, "status = \"translated\"\ndigest = \"{d}\"");
                }
                (None, cause) => {
                    let cause = cause.clone().unwrap_or_default();
                    let _ = writeln!(rows, "status = \"residue\"\ncause = {}", toml_quote(&cause));
                }
            }
            rows.push('\n');
        }
        let file = dir.join(format!("{}.toml", s.module));
        std::fs::write(&file, rows).map_err(|e| io(&file, e))?;
    }
    summarize_register(scope, dir)
}

/// The register's `frontier.toml`: per module the bodies, the translated and
/// the residue, and the causes the residue stops at, most bodies first,
/// from the module files the register holds.
pub fn summarize_core_register(dir: &Path) -> Result<(), UorustError> {
    summarize_register(&Scope::core(super::spec::TOOLCHAIN), dir)
}

/// The paths of the rows of the register `dir` that the embedding did not
/// stamp: the bodies the rows record whose κ no row embeds.
pub fn unembedded(dir: &Path) -> Result<Vec<String>, UorustError> {
    let mut embedded = BTreeSet::new();
    let mut rows = Vec::new();
    for file in crate::embed::dir_paths(dir)? {
        let module = file
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if file.extension().is_none_or(|x| x != "toml")
            || module == "frontier"
            || module == crate::queue::RETRACTED
        {
            continue;
        }
        let doc: toml::Table = crate::embed::read_text(&file)?
            .parse()
            .map_err(|e| UorustError::Tool(format!("{}: {e}", file.display())))?;
        for row in doc
            .get("fn")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            let field = |k: &str| row.get(k).and_then(toml::Value::as_str).unwrap_or("");
            if field("embedded").is_empty() {
                rows.push((field("kappa").to_string(), field("path").to_string()));
            } else {
                embedded.insert(field("kappa").to_string());
            }
        }
    }
    Ok(rows
        .into_iter()
        .filter(|(k, _)| !embedded.contains(k))
        .map(|(_, p)| p)
        .collect())
}

/// The `frontier.toml` of the register `dir` of the crate `scope` names.
pub fn summarize_register(scope: &Scope, dir: &Path) -> Result<(), UorustError> {
    let (krate, source, command) = (&scope.krate, &scope.source, &scope.command);
    let toolchain = super::spec::TOOLCHAIN;
    let io = |p: &Path, e: std::io::Error| UorustError::Tool(format!("{}: {e}", p.display()));
    let files: Vec<PathBuf> = crate::embed::dir_paths(dir)?
        .into_iter()
        .filter(|p| {
            p.extension().is_some_and(|x| x == "toml")
                && p.file_stem()
                    .is_some_and(|n| n != "frontier" && n != crate::queue::RETRACTED)
        })
        .collect();
    let mut modules = String::new();
    let mut causes: BTreeMap<String, usize> = BTreeMap::new();
    let (mut all, mut done) = (0, 0);
    // The embedding's census, by κ: a body is one definition however many
    // rows (a macro's impls of one text, a module another's shard also
    // reaches) record it, so each κ counts once, blocked by the union of
    // the constructs its rows name.
    let mut census: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    // Every body the rows record, by κ, embedded or not: the embedding's
    // whole, which a register the embedding stamped embeds all of.
    let mut kappas: BTreeSet<String> = BTreeSet::new();
    // The differential check's, by κ: the theorems verified of each body
    // it ran.
    let mut checked: BTreeMap<String, i64> = BTreeMap::new();
    // The bridge's, by κ: proved, or pending at the shape that stopped it.
    let mut bridge: BTreeMap<String, Option<String>> = BTreeMap::new();
    for file in files {
        let text = crate::embed::read_text(&file)?;
        let doc: toml::Table = text
            .parse()
            .map_err(|e| UorustError::Tool(format!("{}: {e}", file.display())))?;
        let rows = doc
            .get("fn")
            .and_then(toml::Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut translated = 0;
        for row in &rows {
            let field = |k: &str| row.get(k).and_then(toml::Value::as_str).unwrap_or("");
            kappas.insert(field("kappa").to_string());
            if let Some(n) = row.get("differential").and_then(toml::Value::as_integer) {
                checked.insert(field("kappa").to_string(), n);
            }
            if !field("embedded").is_empty() {
                let blocked = census.entry(field("kappa").to_string()).or_default();
                for b in row
                    .get("blocked")
                    .and_then(toml::Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(toml::Value::as_str)
                {
                    blocked.insert(b.to_string());
                }
            }
            match field("bridged") {
                "proved" => {
                    bridge.insert(field("kappa").to_string(), None);
                }
                "pending" => {
                    bridge
                        .entry(field("kappa").to_string())
                        .or_insert_with(|| Some(field("pending").to_string()));
                }
                _ => {}
            }
            if field("status") == "translated" {
                translated += 1;
            } else {
                *causes.entry(cause_category(field("cause"))).or_default() += 1;
            }
        }
        all += rows.len();
        done += translated;
        let module = file
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        // A module TOML takes as a bare key as it is; any other (a crate's
        // `core#1`) quoted.
        let bare = module
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        let module = if bare {
            module.to_string()
        } else {
            toml_quote(module)
        };
        let _ = writeln!(
            modules,
            "[module.{module}]\nbodies = {}\ntranslated = {translated}\nresidue = {}\n",
            rows.len(),
            rows.len() - translated
        );
    }
    let mut summary = format!(
        "# The {krate} register (written by `{command}`; do not edit): every body of\n\
         # {krate}'s MIR at {source}, translated by the MIR path with each\n\
         # type parameter bound to `{CANONICAL}`, by module. A translated body lowers\n\
         # to LexLean; the residue stops at the causes listed last. Rows, by κ, are\n\
         # in each module's own file, and none recorded translated may regress.\n\n\
         toolchain = \"{toolchain}\"\ninstantiation = \"{CANONICAL}\"\n\
         bodies = {all}\ntranslated = {done}\nresidue = {}\n\n{modules}",
        all - done
    );
    // The embedding's count and its queue: every construct the evaluator
    // does not define, by the bodies it blocks.
    let embedded = census.len();
    if embedded > 0 {
        let evaluable = census.values().filter(|b| b.is_empty()).count();
        let mut blocking: BTreeMap<&str, usize> = BTreeMap::new();
        for b in census.values().flatten() {
            *blocking.entry(b.as_str()).or_default() += 1;
        }
        let _ = writeln!(
            summary,
            "[embedding]\nbodies = {}\nembedded = {embedded}\nevaluable = {evaluable}\nblocked = {}\n",
            kappas.len(),
            embedded - evaluable
        );
        let mut queue: Vec<(&str, usize)> = blocking.into_iter().collect();
        queue.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        for (construct, count) in queue {
            let _ = writeln!(
                summary,
                "[[construct]]\nconstruct = {}\nbodies = {count}\n",
                toml_quote(construct)
            );
        }
    }
    // The differential check's count: the bodies whose embedding rustc's
    // build of the crate agrees with, and the theorems that say so.
    if !checked.is_empty() {
        let _ = writeln!(
            summary,
            "[differential]\nbodies = {}\ntheorems = {}\n",
            checked.len(),
            checked.values().sum::<i64>()
        );
    }
    // The bridge's count and its queue: the shapes that stop a translated
    // body's theorem, by the bodies each stops.
    if !bridge.is_empty() {
        let bridged = bridge.values().filter(|p| p.is_none()).count();
        let _ = writeln!(
            summary,
            "[bridge]\nbridged = {bridged}\npending = {}\n",
            bridge.len() - bridged
        );
        let mut shapes: BTreeMap<&str, usize> = BTreeMap::new();
        for p in bridge.values().flatten() {
            *shapes.entry(p.as_str()).or_default() += 1;
        }
        let mut queue: Vec<(&str, usize)> = shapes.into_iter().collect();
        queue.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        for (shape, count) in queue {
            let _ = writeln!(
                summary,
                "[[pending]]\nshape = {}\nbodies = {count}\n",
                toml_quote(shape)
            );
        }
    }
    let mut ranked: Vec<(String, usize)> = causes.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (cause, count) in ranked {
        let _ = writeln!(
            summary,
            "[[cause]]\ncause = {}\nbodies = {count}\n",
            toml_quote(&cause)
        );
    }
    let file = dir.join("frontier.toml");
    std::fs::write(&file, summary.trim_end().to_string() + "\n").map_err(|e| io(&file, e))
}

/// The bodies a register at `dir` records as translated that `shards` now
/// leave as residue, by κ: the register is monotone but for a body its
/// `retracted.toml` lists by κ and path.
pub fn core_regressions(dir: &Path, shards: &[CoreShard]) -> Vec<String> {
    let mut out = Vec::new();
    let retracted = match crate::queue::retractions(dir) {
        Ok(r) => r,
        Err(e) => return vec![e.to_string()],
    };
    for s in shards {
        let file = dir.join(format!("{}.toml", s.module));
        let Ok(text) = crate::embed::read_text(&file) else {
            continue;
        };
        let Ok(doc) = text.parse::<toml::Table>() else {
            continue;
        };
        let now: BTreeMap<&str, &CoreRow> = s.rows.iter().map(|r| (r.kappa.as_str(), r)).collect();
        for row in doc
            .get("fn")
            .and_then(toml::Value::as_array)
            .into_iter()
            .flatten()
        {
            let field = |k: &str| row.get(k).and_then(toml::Value::as_str).unwrap_or("");
            if field("status") != "translated" {
                continue;
            }
            if let Some(r) = now.get(field("kappa")) {
                let listed = retracted
                    .iter()
                    .any(|x| x.kappa == r.kappa && x.path == field("path"));
                if r.digest.is_none() && !listed {
                    out.push(format!(
                        "{}: {}",
                        r.path,
                        r.cause.clone().unwrap_or_default()
                    ));
                }
            }
        }
    }
    out
}

/// A cause's kind with the head of its detail: up to its first clause, a
/// path without its generic arguments.
pub fn cause_category(cause: &str) -> String {
    let (kind, detail) = cause.split_once(": ").unwrap_or((cause, ""));
    // Generic arguments dropped: `Option::<u32>::map` is `Option::map`.
    let mut plain = String::new();
    let mut depth = 0usize;
    for c in detail.chars() {
        match c {
            '<' if plain.ends_with("::") => depth += 1,
            '<' if depth > 0 => depth += 1,
            '>' if depth > 0 => {
                depth -= 1;
                if depth == 0 && plain.ends_with("::") {
                    plain.truncate(plain.len() - 2);
                }
            }
            _ if depth > 0 => {}
            c => plain.push(c),
        }
    }
    let head: String = plain
        .split(['(', ','])
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("")
        .to_string();
    if head.is_empty() {
        kind.to_string()
    } else {
        format!("{kind}: {head}")
    }
}

fn toml_quote(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every module key a register's summary writes, from any module name
    /// a crate's paths give (`core#1`, rustc's name for a module apart from
    /// the crate core), is the module's name again to Python's tomllib, as
    /// the self model's generators read it.
    #[test]
    fn every_module_key_round_trips_through_tomllib() {
        let dir = std::env::temp_dir().join(format!("uorust-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let names = [
            "crate",
            "core#1",
            "raw_table",
            "a-b",
            "{impl#0}",
            "x y",
            "quote\"d",
            "back\\slash",
            "ünï",
        ];
        for name in names {
            let row = "[[fn]]\npath = \"p\"\nkappa = \"k\"\nstatus = \"residue\"\ncause = \"c\"\n";
            std::fs::write(dir.join(format!("{name}.toml")), row).unwrap();
        }
        summarize_register(&Scope::registry("keys", "0.0.0"), &dir).unwrap();
        let read = std::process::Command::new("python3")
            .args([
                "-I",
                "-c",
                "import json, sys, tomllib; print(json.dumps(sorted(tomllib.load(open(sys.argv[1], 'rb'))['module'])))",
            ])
            .arg(dir.join("frontier.toml"))
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            read.status.success(),
            "{}",
            String::from_utf8_lossy(&read.stderr)
        );
        let keys: Vec<String> = serde_json::from_slice(&read.stdout).unwrap();
        let mut want: Vec<String> = names.iter().map(|n| n.to_string()).collect();
        want.sort();
        assert_eq!(keys, want);
    }

    /// The summary counts the embedding by κ: two modules' rows of one κ
    /// (the num shard and the f32 shard reaching one body) and two rows of
    /// one κ in a module (a macro's impls of one text) are one body, blocked
    /// by the union of the constructs its rows name; its `bodies` are every
    /// κ the rows record, a row the embedding did not stamp among them.
    #[test]
    fn the_embeddings_summary_counts_each_kappa_once() {
        let dir = std::env::temp_dir().join(format!("uorust-census-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let row = |path: &str, kappa: &str, blocked: &[&str]| {
            let quoted: Vec<String> = blocked.iter().map(|b| toml_quote(b)).collect();
            let blocked = if blocked.is_empty() {
                String::new()
            } else {
                format!("blocked = [{}]\n", quoted.join(", "))
            };
            format!(
                "[[fn]]\npath = \"{path}\"\nkappa = \"{kappa}\"\nembedded = \"e\"\n{blocked}status = \"residue\"\ncause = \"c\"\n\n"
            )
        };
        let num = [
            row("core::num::a", "a", &["intrinsic fabs"]),
            row("core::num::b", "b", &[]),
            row("core::num::c#1", "c", &[]),
            row("core::num::c#2", "c", &[]),
        ]
        .concat();
        let f32 = [
            row(
                "core::f32::a",
                "a",
                &["intrinsic fabs", "CastKind::IntToFloat"],
            ),
            row("core::f32::d", "d", &["CastKind::IntToFloat"]),
            // A row the embedding did not stamp: a body of the whole that
            // is not embedded.
            "[[fn]]\npath = \"core::f32::e\"\nkappa = \"e\"\nstatus = \"residue\"\ncause = \"c\"\n\n"
                .to_string(),
        ]
        .concat();
        std::fs::write(dir.join("num.toml"), num).unwrap();
        std::fs::write(dir.join("f32.toml"), f32).unwrap();
        summarize_core_register(&dir).unwrap();
        let doc: toml::Table = std::fs::read_to_string(dir.join("frontier.toml"))
            .unwrap()
            .parse()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let embedding = doc["embedding"].as_table().unwrap();
        assert_eq!(embedding["bodies"].as_integer(), Some(5));
        assert_eq!(embedding["embedded"].as_integer(), Some(4));
        assert_eq!(embedding["evaluable"].as_integer(), Some(2));
        assert_eq!(embedding["blocked"].as_integer(), Some(2));
        let queue: BTreeMap<&str, i64> = doc["construct"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    c["construct"].as_str().unwrap(),
                    c["bodies"].as_integer().unwrap(),
                )
            })
            .collect();
        assert_eq!(queue["intrinsic fabs"], 1);
        assert_eq!(queue["CastKind::IntToFloat"], 2);
    }

    #[test]
    fn a_bodys_type_parameters_are_its_bare_names() {
        let text = "fn f(_1: Option<T>, _2: F) -> Option<U> {\n    let mut _0: option::Option<U>;\n    let _4: T;\n    let mut _5: F;\n    let _6: &<T as ops::Deref>::Target;\n    let _7: [T; N];\n}\n";
        let p = canonical_bindings(text, &|_| false, &|_| None);
        // The signature's own names, and a const parameter the body reads.
        let header = "fn g(_1: V, _2: *const W, _3: &Layout) -> IntoIter<V, M> {\n    let mut _0: IntoIter<V, M>;\n    _3 = Lt(copy _2, const M);\n    _4 = const MAX;\n}\n";
        let q = canonical_bindings(header, &|w| ["V", "W", "M"].contains(&w), &|w| {
            (w == "M").then(|| "usize".to_string())
        });
        assert!(!q.contains_key("Layout"));
        assert_eq!(q.get("V").map(String::as_str), Some(CANONICAL));
        assert_eq!(q.get("W").map(String::as_str), Some(CANONICAL));
        assert_eq!(q.get("M").map(String::as_str), Some("#usize_M"));
        assert!(!q.contains_key("MAX") && !q.contains_key("IntoIter"));
        assert_eq!(p.get("T").map(String::as_str), Some(CANONICAL));
        assert_eq!(p.get("U").map(String::as_str), Some(CANONICAL));
        assert_eq!(p.get("F").map(String::as_str), Some(CANONICAL));
        assert_eq!(p.get("N").map(String::as_str), Some("#_N"));
        assert!(!p.contains_key("Deref") && !p.contains_key("Target"));
    }

    #[test]
    fn a_const_trait_impls_const_parameters_have_their_types() {
        let header = "impl<T, U, const N: usize> const PartialEq<[U; N]> for &mut [T] where T: [const] PartialEq<U>, ";
        let im: syn::ItemImpl =
            syn::parse_str(&format!("{} {{}}", without_constness(header))).unwrap();
        assert_eq!(
            const_types(&im.generics).get("N").map(String::as_str),
            Some("usize")
        );
    }

    #[test]
    fn a_parameters_associated_types_are_the_parameter() {
        let p: BTreeMap<String, String> = [("I".to_string(), CANONICAL.to_string())].into();
        assert_eq!(
            opaque_projections("let _3: Option<<I as iter::Iterator>::Item>;", &p),
            "let _3: Option<I>;"
        );
        assert_eq!(
            opaque_projections(
                "let _4: <<I as Try>::Residual as Residual<u8>>::TryType;",
                &p
            ),
            "let _4: I;"
        );
        // A method or a constant of the parameter's trait stays.
        let call = "_5 = <I as Iterator>::next(move _6) -> [return: bb1, unwind continue];";
        assert_eq!(opaque_projections(call, &p), call);
        assert_eq!(
            opaque_projections("_7 = const <I as Bits>::MAX;", &p),
            "_7 = const <I as Bits>::MAX;"
        );
        // Another type's associated type stays.
        let other = "let _8: <u8 as Iterator>::Item;";
        assert_eq!(opaque_projections(other, &p), other);
    }

    #[test]
    fn allocations_are_numbered_by_first_mention() {
        assert_eq!(
            numbered_allocations("a = alloc812; b = alloc77; c = alloc812; reallocate"),
            "a = alloc#0; b = alloc#1; c = alloc#0; reallocate"
        );
        assert_eq!(
            numbered_allocations("x = const <static(DefId(0:54051 ~ core[59f9]::m::OFFSETS))>;"),
            "x = const <static(DefId(core::m::OFFSETS))>;"
        );
    }

    #[test]
    fn causes_rank_by_kind_and_head() {
        assert_eq!(cause_category("mir::Ty: &mut u32"), "mir::Ty: &mut u32");
        assert_eq!(
            cause_category("mir::TerminatorKind::Call: Option::<u32>::map(x)"),
            "mir::TerminatorKind::Call: Option::map"
        );
    }
}

type AssociatedDeclaration = ((String, String, String), (String, String));

/// Source snapshot uses ordered sequences for composite-key declaration maps.
#[derive(serde::Serialize, serde::Deserialize)]
struct DeclarationSnapshot {
    structs: Vec<CoreStruct>,
    conditional: BTreeSet<String>,
    ambiguous_aliases: BTreeSet<String>,
    ambiguous_uses: BTreeSet<(String, String)>,
    locals: Vec<CoreStruct>,
    uses: Vec<((String, String), String)>,
    generics: BTreeMap<String, Vec<String>>,
    intrinsics: std::collections::BTreeSet<String>,
    traits: std::collections::BTreeSet<String>,
    unions: std::collections::BTreeSet<String>,
    aliases: BTreeMap<String, (String, Vec<String>, String)>,
    methods: BTreeMap<String, std::collections::BTreeSet<String>>,
    consts: BTreeMap<String, BTreeMap<String, String>>,
    assoc: Vec<AssociatedDeclaration>,
    items: BTreeMap<String, (String, String)>,
    fn_bounds: BTreeMap<String, BTreeMap<String, String>>,
    defaults: BTreeMap<String, Option<Vec<Option<String>>>>,
    trait_params: BTreeMap<String, Vec<String>>,
}
impl From<CoreDecls> for DeclarationSnapshot {
    fn from(value: CoreDecls) -> Self {
        Self {
            structs: value.structs,
            conditional: value.conditional,
            ambiguous_aliases: value.ambiguous_aliases,
            ambiguous_uses: value.ambiguous_uses,
            locals: value.locals,
            uses: value.uses.into_iter().collect(),
            generics: value.generics,
            intrinsics: value.intrinsics,
            traits: value.traits,
            unions: value.unions,
            aliases: value.aliases,
            methods: value.methods,
            consts: value.consts,
            assoc: value.assoc.into_iter().collect(),
            items: value.items,
            fn_bounds: value.fn_bounds,
            defaults: value.defaults,
            trait_params: value.trait_params,
        }
    }
}
impl From<DeclarationSnapshot> for CoreDecls {
    fn from(value: DeclarationSnapshot) -> Self {
        Self {
            self_slots: BTreeMap::new(),
            structs: value.structs,
            conditional: value.conditional,
            ambiguous_aliases: value.ambiguous_aliases,
            ambiguous_uses: value.ambiguous_uses,
            locals: value.locals,
            uses: value.uses.into_iter().collect(),
            generics: value.generics,
            intrinsics: value.intrinsics,
            traits: value.traits,
            unions: value.unions,
            aliases: value.aliases,
            methods: value.methods,
            consts: value.consts,
            assoc: value.assoc.into_iter().collect(),
            items: value.items,
            fn_bounds: value.fn_bounds,
            defaults: value.defaults,
            trait_params: value.trait_params,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct StandardDeclarations {
    spec: String,
    toolchain: String,
    source_sha256: String,
    declarations_sha256: String,
    declarations: CoreDecls,
    self_slots: BTreeMap<String, SelfSlots>,
    self_slots_sha256: String,
}

#[cfg(test)]
mod standard_source_tests {
    use super::*;

    #[test]
    fn core_declarations_reproduce_pinned_source_ue_103() {
        let destination = Path::new(env!("CARGO_MANIFEST_DIR")).join("mir/std-declarations.json");
        let registry: toml::Value = toml::from_str(include_str!("../../mir/std.toml")).unwrap();
        let pin = registry["rust_src_xz_sha256"].as_str().unwrap();
        if let Some(root) = std::env::var_os("UORUST_CORE_SOURCE_ROOT") {
            let archive = std::env::var_os("UORUST_CORE_SOURCE_ARCHIVE")
                .expect("source archive required for provenance");
            assert_eq!(crate::project::sha(&std::fs::read(&archive).unwrap()), pin);
            let checked=std::process::Command::new("python3").args(["-c",r#"
import pathlib,sys,tarfile,hashlib
root=pathlib.Path(sys.argv[1]); checked=0; expected=set()
with tarfile.open(sys.argv[2], 'r:xz') as archive:
 for entry in archive:
  marker='/library/core/src/'
  if entry.isfile() and marker in entry.name:
   relative=entry.name.split(marker,1)[1]
   expected.add(relative)
   actual=root/'library/core/src'/relative
   assert actual.is_file(),relative
   assert hashlib.sha256(actual.read_bytes()).digest()==hashlib.sha256(archive.extractfile(entry).read()).digest(),relative
   checked+=1
assert checked>100
actual={str(p.relative_to(root/'library/core/src')) for p in (root/'library/core/src').rglob('*.rs') if p.is_file()}
assert actual=={p for p in expected if p.endswith('.rs')}, 'unregistered or missing Rust source'
"#]).arg(&root).arg(&archive).status().unwrap();
            assert!(
                checked.success(),
                "Rust source differs from its exact pinned archive"
            );
            let declarations = core_decls(Path::new(&root));
            assert!(declarations.structs.len() > 100);
            let declarations_sha256 =
                crate::project::sha(&serde_json::to_vec(&declarations).unwrap());
            let source = StandardDeclarations {
                spec: "uorust/compiler-library-declarations/1".into(),
                toolchain: super::super::spec::TOOLCHAIN.into(),
                source_sha256: pin.into(),
                declarations_sha256,
                self_slots_sha256: crate::project::sha(
                    &serde_json::to_vec(&declarations.self_slots).unwrap(),
                ),
                self_slots: declarations.self_slots.clone(),
                declarations,
            };
            let bytes = serde_json::to_vec_pretty(&source).unwrap();
            if std::env::var_os("UORUST_WRITE_SPEC").is_some() {
                std::fs::write(&destination, &bytes).unwrap();
            }
            assert_eq!(std::fs::read(&destination).unwrap(), bytes);
        }
        let source: StandardDeclarations =
            serde_json::from_slice(&std::fs::read(destination).unwrap()).unwrap();
        assert_eq!(source.spec, "uorust/compiler-library-declarations/1");
        assert_eq!(source.toolchain, super::super::spec::TOOLCHAIN);
        assert_eq!(source.source_sha256, pin);
        assert_eq!(
            source.declarations_sha256,
            crate::project::sha(&serde_json::to_vec(&source.declarations).unwrap())
        );
        assert!(source.declarations.structs.len() > 100);
    }
}

fn standard_declarations() -> &'static CoreDecls {
    static SOURCE: std::sync::OnceLock<CoreDecls> = std::sync::OnceLock::new();
    SOURCE.get_or_init(|| {
        let source: StandardDeclarations =
            serde_json::from_str(include_str!("../../mir/std-declarations.json"))
                .expect("generated compiler library declarations");
        let registry: toml::Value =
            toml::from_str(include_str!("../../mir/std.toml")).expect("pinned registry");
        assert_eq!(source.spec, "uorust/compiler-library-declarations/1");
        assert_eq!(source.toolchain, super::spec::TOOLCHAIN);
        assert_eq!(
            source.source_sha256,
            registry["rust_src_xz_sha256"].as_str().expect("source pin")
        );
        assert_eq!(
            source.declarations_sha256,
            crate::project::sha(
                &serde_json::to_vec(&source.declarations).expect("declaration identity")
            )
        );
        assert_eq!(
            source.self_slots_sha256,
            crate::project::sha(
                &serde_json::to_vec(&source.self_slots).expect("trait Self positions")
            )
        );
        CoreDecls {
            self_slots: source.self_slots,
            ..source.declarations
        }
    })
}

/// Identify an implementor through the exact method signature in the pinned source.
pub(crate) fn standard_self_slots(trait_path: &str, method: &str) -> Option<&'static SelfSlots> {
    standard_declarations()
        .self_slots
        .get(&format!("{trait_path}::{method}"))
}

/// Import exact closed record schemas; operation semantics remain in the
/// existing source/native translators and standard models.
pub(crate) fn import_standard_schemas(
    types: &mut Types,
    requested: &[String],
    reserved: &BTreeSet<String>,
) {
    import_declaration_schemas(types, requested, reserved, standard_declarations());
}

/// Close schemas introduced by a body from the verified compiler-owned graph.
/// Consumer paths remain qualified; only this explicit owner scope admits the
/// canonical library paths that imported MIR uses without its crate prefix.
pub(crate) fn import_compiler_schemas(
    types: &mut Types,
    requested: &[String],
    reserved: &BTreeSet<String>,
    source: &CoreDecls,
) {
    let mut roots = BTreeSet::new();
    for text in requested {
        let mut parts = Vec::new();
        components(&source.compiler_type(text), &mut parts);
        for component in parts {
            if super::lower::native_type(&component, types).is_ok() {
                continue;
            }
            let path = component
                .split('<')
                .next()
                .unwrap_or(&component)
                .trim_end_matches("::");
            if source.structs.iter().any(|schema| schema.path == path) {
                roots.insert(format!("core::{component}"));
            }
        }
    }
    if !roots.is_empty() {
        import_declaration_schemas(
            types,
            &roots.into_iter().collect::<Vec<_>>(),
            reserved,
            source,
        );
    }
}

/// A local compiler scope borrows its caller until an authoritative type binding
/// is needed. Substituted caller types retain their original namespace.
pub(crate) fn compiler_body_module(source: &CoreDecls, path: &str) -> String {
    let mut parts = parse::split_path(path);
    parts.pop();
    if parts.last().is_some_and(|part| part.starts_with("<impl")) {
        parts.pop();
    } else {
        let owner = parts.join("::");
        if source.traits.contains(&owner)
            || source.structs.iter().any(|schema| schema.path == owner)
        {
            parts.pop();
        }
    }
    parts.join("::")
}

/// Carry the caller's admitted ABI across the same normalization used for
/// linkage. These bindings belong to one query, never the shared graph.
/// Original query spellings restore type identities only at consumer dispatch.
/// Their native body and proof identities keep the canonical library spelling.
pub(crate) struct CallerTypes {
    originals: BTreeMap<String, Option<syn::Type>>,
}

impl CallerTypes {
    pub(crate) fn new<'a>(
        source: &CoreDecls,
        requested: impl IntoIterator<Item = &'a str>,
    ) -> Self {
        use quote::ToTokens;
        let mut originals = BTreeMap::<String, Option<syn::Type>>::new();
        for text in requested {
            let mut reached = Vec::new();
            components(text, &mut reached);
            for component in reached {
                let (Ok(canonical), Ok(original)) = (
                    syn::parse_str::<syn::Type>(&source.compiler_type(&component)),
                    syn::parse_str::<syn::Type>(&component),
                ) else {
                    continue;
                };
                originals
                    .entry(canonical.to_token_stream().to_string())
                    .and_modify(|entry| {
                        if entry.as_ref().is_some_and(|prior| {
                            prior.to_token_stream().to_string()
                                != original.to_token_stream().to_string()
                        }) {
                            *entry = None;
                        }
                    })
                    .or_insert(Some(original));
            }
        }
        Self { originals }
    }

    pub(crate) fn contains_owner(&self, text: &str) -> bool {
        use quote::ToTokens;
        let mut parts = Vec::new();
        components(text, &mut parts);
        parts
            .first()
            .and_then(|p| syn::parse_str::<syn::Type>(p).ok())
            .and_then(|p| self.originals.get(&p.to_token_stream().to_string()))
            .is_some_and(Option::is_some)
    }

    pub(crate) fn restore(&self, text: &str) -> Option<String> {
        use quote::ToTokens;
        use syn::visit_mut::VisitMut;
        struct Restore<'a>(&'a CallerTypes);
        impl VisitMut for Restore<'_> {
            fn visit_type_mut(&mut self, ty: &mut syn::Type) {
                if let Some(Some(original)) =
                    self.0.originals.get(&ty.to_token_stream().to_string())
                {
                    *ty = original.clone();
                } else {
                    syn::visit_mut::visit_type_mut(self, ty);
                }
            }
        }
        let mut ty = syn::parse_str::<syn::Type>(text).ok()?;
        Restore(self).visit_type_mut(&mut ty);
        Some(ty.to_token_stream().to_string())
    }
}

pub(crate) fn compiler_caller_scope<'a>(
    types: &'a Types,
    source: &CoreDecls,
    requested: impl IntoIterator<Item = &'a str>,
) -> Result<std::borrow::Cow<'a, Types>, lift::Residue> {
    let mut scope = std::borrow::Cow::Borrowed(types);
    for text in requested {
        let mut reached = Vec::new();
        components(text, &mut reached);
        for component in reached.into_iter().rev() {
            let canonical = source.compiler_type(&component);
            if canonical == component {
                continue;
            }
            let Ok(reading) = lower::ty(&component, types) else {
                continue;
            };
            match lower::ty(&canonical, &scope) {
                Ok(existing) if existing != reading => {
                    return Err(lift::Residue::Mir(format!(
                        "Ty: compiler caller binding conflicts for {canonical}"
                    )));
                }
                Ok(_) => {}
                Err(_) => {
                    scope.to_mut().generic.insert(canonical, reading);
                }
            }
        }
    }
    Ok(scope)
}

pub(crate) fn compiler_body_scope<'a>(
    types: &'a Types,
    requested: &[String],
    reserved: &BTreeSet<String>,
    source: &CoreDecls,
    path: &str,
    bound: &[(String, String)],
) -> std::borrow::Cow<'a, Types> {
    let module = compiler_body_module(source, path);
    let mut protected = BTreeSet::new();
    for (_, value) in bound {
        let mut components_of_value = Vec::new();
        components(value, &mut components_of_value);
        protected.extend(components_of_value);
    }
    let mut scope = std::borrow::Cow::Borrowed(types);
    for text in requested {
        let mut reached = Vec::new();
        components(text, &mut reached);
        for component in reached.into_iter().rev() {
            if protected.contains(&component) {
                continue;
            }
            let at = component.find('<').unwrap_or(component.len());
            let head = source.compiler_type_in(&module, &component[..at]);
            if !source.structs.iter().any(|schema| schema.path == head)
                && !source.unions.contains(&head)
            {
                continue;
            }
            // Only the declaring owner is rebound. Generic arguments have
            // already been instantiated and keep their caller identities.
            let canonical = format!("{head}{}", &component[at..]);
            let qualified = format!("core::{canonical}");
            let read = |types: &Types| {
                super::lower::native_type(&qualified, types)
                    .or_else(|_| super::lower::native_type(&canonical, types))
            };
            let reading = read(&scope).or_else(|_| {
                import_compiler_schemas(
                    scope.to_mut(),
                    std::slice::from_ref(&canonical),
                    reserved,
                    source,
                );
                read(&scope)
            });
            if let Ok(reading) = reading {
                if super::lower::native_type(&component, &scope).ok().as_ref() != Some(&reading) {
                    scope.to_mut().generic.insert(component, reading);
                }
            }
        }
    }
    scope
}

fn import_declaration_schemas(
    types: &mut Types,
    requested: &[String],
    reserved: &BTreeSet<String>,
    source: &CoreDecls,
) {
    let mut declarations = source.clone();
    declarations
        .uses
        .retain(|key, _| !source.ambiguous_uses.contains(key));
    declarations
        .aliases
        .retain(|name, _| !source.ambiguous_aliases.contains(name));
    let mut groups: BTreeMap<String, Vec<CoreStruct>> = BTreeMap::new();
    for schema in &source.structs {
        groups
            .entry(schema.path.clone())
            .or_default()
            .push(schema.clone());
    }
    let by = groups
        .into_iter()
        .filter_map(|(name, mut declarations)| {
            (declarations.len() == 1 && !source.conditional.contains(&name))
                .then(|| (name, declarations.remove(0)))
        })
        .collect();
    let mut instances = Instances {
        decls: &declarations,
        strict: true,
        reserved: reserved.clone(),
        by,
        done: BTreeMap::new(),
        explicit: BTreeSet::new(),
    };
    let original = types.clone();
    let mut imported = types.clone();
    imported.core = true;
    let old_names: BTreeSet<_> = types
        .structs
        .keys()
        .chain(types.enums.keys())
        .chain(types.datas.keys())
        .cloned()
        .collect();
    let mut roots = requested.to_vec();
    roots.extend(
        super::stdlib::table()
            .instantiate
            .iter()
            .map(|name| format!("core::{name}")),
    );
    for text in roots {
        let mut parts = Vec::new();
        components(&text, &mut parts);
        for component in parts.into_iter().rev() {
            // A source-only carrier is not evidence that the native IR can
            // construct the value. Retain native models, but let the exact
            // declaration graph bind records the native ABI declines.
            if super::lower::native_type(&component, &original).is_ok() {
                continue;
            }
            let Some(local) = component
                .strip_prefix("core::")
                .or_else(|| component.strip_prefix("std::"))
            else {
                continue;
            };
            instances.mention(local, &mut imported);
            let key = super::lower::without_lifetimes(local);
            let name = imported
                .aliases
                .get(local)
                .or_else(|| imported.aliases.get(&key))
                .cloned();
            if let Some(name) =
                name.filter(|name| !old_names.contains(name) && imported.structs.contains_key(name))
            {
                imported.aliases.insert(component.clone(), name.clone());
                imported
                    .aliases
                    .insert(super::lower::without_lifetimes(&component), name.clone());
                imported
                    .native_views
                    .insert(name.clone(), lift::Ty::Named(name));
            }
        }
    }
    // Reached dependencies may be named from core's own module scope.
    for name in imported
        .structs
        .keys()
        .filter(|name| !old_names.contains(*name))
    {
        imported
            .native_views
            .insert(name.clone(), lift::Ty::Named(name.clone()));
    }
    imported.core = original.core;
    *types = imported;
}

#[cfg(test)]
mod standard_interface_tests {
    use super::*;
    use crate::lift::Ty;

    #[test]
    fn consumer_dispatch_spellings_keep_library_and_caller_owners_separate_ue_119() {
        use quote::ToTokens;
        let source = standard_declarations();
        let spellings = CallerTypes::new(source, ["std::string::String", "Token"]);
        assert!(spellings.contains_owner("string::String"));
        assert!(spellings.contains_owner("Token"));
        assert!(!spellings.contains_owner("foreign::Token"));
        let restored = spellings
            .restore("core::convert::From<string::String>")
            .unwrap();
        assert_eq!(
            restored,
            syn::parse_str::<syn::Type>("core::convert::From<std::string::String>")
                .unwrap()
                .to_token_stream()
                .to_string()
        );
        let (method, owner, reference) = source
            .dispatch_reference("convert", "<Token as From>::from")
            .unwrap();
        assert_eq!(
            (method.as_str(), owner.as_str(), reference.as_str()),
            ("from", "Token", "core::convert::From")
        );
        assert!(source
            .dispatch_reference("convert", "<Token as foreign::From>::from")
            .is_none());
        let conflicted = CallerTypes::new(source, ["std::ops::Range<u8>", "core::ops::Range<u8>"]);
        assert!(!conflicted.contains_owner(&source.compiler_type("std::ops::Range<u8>")));
    }

    #[test]
    fn compiler_records_keep_canonical_dependency_identities_ue_111() {
        let source = standard_declarations();
        let consumer = "std::iter::Rev<std::ops::Range<u32>>";
        let canonical = source.compiler_type(consumer);
        assert_eq!(
            canonical,
            "iter::adapters::rev::Rev<ops::range::Range<u32>>"
        );
        let mut types = Types::default();
        import_standard_schemas(&mut types, &[consumer.into()], &BTreeSet::new());
        let external = super::super::lower::ty(consumer, &types);
        let internal = super::super::lower::ty(&canonical, &types);
        assert!(
            external.is_ok() && internal.is_ok(),
            "consumer/canonical schema mismatch: {external:?} / {internal:?}"
        );
        let admitted = external.unwrap();
        assert_eq!(admitted, internal.unwrap());
        let bare = "Rev<ops::range::Range<u32>>";
        let scoped = compiler_body_scope(
            &types,
            &[bare.into()],
            &BTreeSet::new(),
            source,
            "iter::adapters::rev::<impl at rev.rs:1:1: 2:1>::new",
            &[],
        );
        assert_eq!(super::super::lower::ty(bare, &scoped), Ok(admitted));
        assert!(
            super::super::lower::ty(bare, &types).is_err(),
            "caller scope changed"
        );
        let primitive = Types::default();
        assert!(matches!(
            compiler_body_scope(
                &primitive,
                &["u32".into(), "bool".into()],
                &BTreeSet::new(),
                source,
                "intrinsics::example",
                &[]
            ),
            std::borrow::Cow::Borrowed(_)
        ));
        let mut caller = Types::default();
        caller.generic.insert(bare.into(), Ty::Bool);
        let protected = [("T".into(), bare.into())];
        let kept = compiler_body_scope(
            &caller,
            &[bare.into()],
            &BTreeSet::new(),
            source,
            "iter::adapters::rev::<impl at rev.rs:1:1: 2:1>::new",
            &protected,
        );
        assert_eq!(super::super::lower::ty(bare, &kept), Ok(Ty::Bool));
        let mut dependency = Types::default();
        import_compiler_schemas(
            &mut dependency,
            std::slice::from_ref(&canonical),
            &BTreeSet::new(),
            source,
        );
        assert!(
            super::super::lower::ty(&canonical, &dependency).is_ok(),
            "imported body dependency missing"
        );
        for input in [
            "consumer::iter::Rev<std::ops::Range<u32>>",
            "iter::adapters::rev::Rev<T>",
        ] {
            let mut refused = Types::default();
            import_compiler_schemas(&mut refused, &[input.into()], &BTreeSet::new(), source);
            assert!(
                super::super::lower::ty(input, &refused).is_err(),
                "unowned or open schema admitted: {input}"
            );
        }
        for mode in 0..3 {
            let mut changed = source.clone();
            match mode {
                0 => {
                    changed
                        .conditional
                        .insert("iter::adapters::rev::Rev".into());
                }
                1 => {
                    let schema = changed
                        .structs
                        .iter()
                        .find(|s| s.path == "iter::adapters::rev::Rev")
                        .unwrap()
                        .clone();
                    changed.structs.push(schema);
                }
                _ => {
                    changed.ambiguous_uses.insert(("iter".into(), "Rev".into()));
                }
            }
            let mut refused = Types::default();
            import_compiler_schemas(&mut refused, &[consumer.into()], &BTreeSet::new(), &changed);
            assert!(
                super::super::lower::ty(consumer, &refused).is_err(),
                "ambiguous compiler schema admitted: {mode}"
            );
        }
    }

    #[test]
    fn native_record_schemas_precede_source_fallbacks_ue_110() {
        let mut types = Types::default();
        let inputs = ["std::ops::Range<u32>", "std::ops::Range<usize>"];
        for input in inputs {
            assert!(matches!(
                super::super::lower::ty(input, &types).unwrap(),
                Ty::Tuple(_)
            ));
        }
        let native = [
            "std::option::Option<u32>",
            "std::vec::Vec<u32>",
            "std::string::String",
        ];
        let prior: Vec<_> = native
            .iter()
            .map(|input| super::super::lower::ty(input, &types).unwrap())
            .collect();
        let requested = inputs
            .iter()
            .chain(native.iter())
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        import_standard_schemas(&mut types, &requested, &BTreeSet::new());
        for (input, item) in inputs.into_iter().zip([Ty::Nat(Some(32)), Ty::Nat(None)]) {
            let Ty::Named(name) = super::super::lower::ty(input, &types).unwrap() else {
                panic!("source fallback suppressed native record schema: {input}")
            };
            assert_eq!(
                types.structs[&name],
                vec![("start".into(), item.clone()), ("endValue".into(), item)]
            );
        }
        for (input, reading) in native.into_iter().zip(prior) {
            assert_eq!(super::super::lower::ty(input, &types).unwrap(), reading);
        }
        assert!(!types.core);
        let source = standard_declarations();
        let range = source
            .structs
            .iter()
            .find(|s| s.path == "ops::range::Range")
            .unwrap();
        for mode in 0..3 {
            let mut changed = source.clone();
            match mode {
                0 => {
                    changed.conditional.insert(range.path.clone());
                }
                1 => changed.structs.push(range.clone()),
                _ => {
                    changed
                        .ambiguous_uses
                        .insert(("ops".into(), "Range".into()));
                }
            }
            let mut refused = Types::default();
            import_declaration_schemas(&mut refused, &requested, &BTreeSet::new(), &changed);
            for input in inputs {
                assert!(
                    matches!(
                        super::super::lower::ty(input, &refused).unwrap(),
                        Ty::Tuple(_)
                    ),
                    "ambiguous schema overrode the source carrier: {mode}"
                );
            }
        }
        let mut foreign = Types::default();
        import_standard_schemas(
            &mut foreign,
            &["workspace::ops::Range<u32>".into()],
            &BTreeSet::new(),
        );
        assert!(super::super::lower::ty("workspace::ops::Range<u32>", &foreign).is_err());
    }

    #[test]
    fn library_schema_import_keeps_closed_owned_interfaces_ue_103() {
        let request = vec!["std::ops::Range<i32>".into()];
        let mut types = Types::default();
        import_standard_schemas(&mut types, &request, &BTreeSet::new());
        let Ty::Named(name) = super::super::lower::ty(&request[0], &types).unwrap() else {
            panic!("range schema missing")
        };
        assert_eq!(
            types.structs[&name],
            vec![
                ("start".into(), Ty::Signed(Some(32))),
                ("endValue".into(), Ty::Signed(Some(32)))
            ]
        );
        let Ty::Named(error) = super::super::lower::ty("core::fmt::Error", &types).unwrap() else {
            panic!("unit schema missing")
        };
        assert_eq!(
            crate::lift::struct_value(&error, &[], &types),
            format!("(ctor {error}.mk)")
        );
        assert!(!types.core);
        let mut collision = Types::default();
        collision.structs.insert(name.clone(), Vec::new());
        import_standard_schemas(&mut collision, &request, &[name].into());
        assert!(super::super::lower::ty(&request[0], &collision).is_err());
        let mut generic = Types::default();
        generic.generic.insert("T".into(), Ty::Param("t".into()));
        import_standard_schemas(
            &mut generic,
            &[
                "core::ops::Range<T>".into(),
                "workspace::ops::Range<i32>".into(),
            ],
            &BTreeSet::new(),
        );
        assert!(super::super::lower::ty("core::ops::Range<T>", &generic).is_err());
        assert!(super::super::lower::ty("workspace::ops::Range<i32>", &generic).is_err());
        let source = standard_declarations();
        let range = source
            .structs
            .iter()
            .find(|s| s.path == "ops::range::Range")
            .unwrap()
            .clone();
        for mode in 0..3 {
            let mut source = source.clone();
            match mode {
                0 => {
                    source.conditional.insert(range.path.clone());
                }
                1 => source.structs.push(range.clone()),
                _ => {
                    source.ambiguous_uses.insert(("ops".into(), "Range".into()));
                }
            }
            let mut refused = Types::default();
            import_declaration_schemas(&mut refused, &request, &BTreeSet::new(), &source);
            assert!(
                super::super::lower::ty(&request[0], &refused).is_err(),
                "schema ambiguity mode {mode}"
            );
        }
    }
}
