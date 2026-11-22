//! MIR as the translator reads it: the bodies rustc dumps before
//! `ElaborateBoxDerefs` (drops elaborated, a `Box` still dereferenced as a
//! place), parsed from rustc's own printing into one small IR whose every
//! kind is a kind of [`super::spec`].
//!
//! The parser never guesses: a line it cannot read is kept as the kind it
//! starts with and the text, and the lowering turns it into a residue that
//! names the kind.

use super::spec;

/// A local, `_n`.
pub(crate) type IrLocal = usize;
/// A basic block, `bbn`.
pub(crate) type IrBlockId = usize;

/// One function body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IrBody {
    /// The path rustc prints in the header, `module::<impl at ...>::name`.
    pub(crate) path: String,
    /// The number of parameters: locals `_1` to `_n`.
    pub(crate) arity: usize,
    /// Each local's type, as rustc prints it; `_0` is the return place.
    pub(crate) locals: Vec<String>,
    /// The source name of a local, where debug info gives one.
    pub(crate) names: Vec<Option<String>>,
    /// A closure's captures, by their index in its environment `_1`: the
    /// source name and the type of the field that holds it, as debug info
    /// gives them.
    pub(crate) upvars: Vec<Option<(String, String)>>,
    pub(crate) blocks: Vec<IrBlock>,
    /// Where the source declares the body's return place, as a dump under
    /// `-Zmir-include-spans` prints it: the signature's return type.
    pub(crate) span: Option<IrSpan>,
}

/// A place in a source file, as rustc prints a span's start: the file's
/// path, its 1-based line and its 1-based column, in characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct IrSpan {
    pub(crate) file: String,
    pub(crate) line: u32,
    pub(crate) column: u32,
}

/// A basic block: statements, then its terminator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IrBlock {
    pub(crate) statements: Vec<IrStatement>,
    pub(crate) terminator: IrTerminator,
    /// Where the source writes the terminator, as a dump under
    /// `-Zmir-include-spans` prints it: a call's call site.
    pub(crate) span: Option<IrSpan>,
}

/// A statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrStatement {
    Assign(IrPlace, IrRvalue),
    /// A statement with no effect on values: storage markers, fake reads,
    /// place mentions, type ascriptions, coverage counters, `nop`.
    Marker(spec::MirStatementKind),
    /// `assume(c)`: a fact the compiler may rely on.
    Assume(IrOperand),
    /// Any other statement: its kind and text.
    Other(spec::MirStatementKind, String),
}

/// A place: a local and the steps from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct IrPlace {
    pub(crate) local: IrLocal,
    pub(crate) projection: Vec<IrProjection>,
}

/// A step of a place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrProjection {
    Deref,
    /// A field by index, with the field's type.
    Field(usize, String),
    /// An index by a local.
    Index(IrLocal),
    /// `[n of m]`, or `[-n of m]` from the end: an index by a constant,
    /// which a slice pattern reads after checking the length.
    ConstantIndex(u64, bool),
    /// The place as one variant of its enum.
    Downcast(String),
    /// Any other step: its kind and text.
    Other(spec::MirProjectionElem, String),
}

/// An operand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrOperand {
    Copy(IrPlace),
    Move(IrPlace),
    Constant(IrConstant),
    /// A runtime check, which is a constant of the build.
    Check(spec::MirRuntimeChecks),
}

/// A constant operand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrConstant {
    /// An integer literal and its type suffix (`u8`, `usize`, `i32`, ...).
    Int(i128, String),
    Bool(bool),
    /// A string literal, unescaped.
    Str(String),
    Char(char),
    Unit,
    /// A path: a function item, or a constant of a unit variant or a unit
    /// struct.
    Path(String),
    /// Any other constant: its text.
    Other(String),
}

/// What an aggregate builds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrAggregate {
    Tuple,
    Array,
    /// A struct, or a variant of an enum: the type's path, its generic
    /// arguments as printed, and the variant.
    Adt(String, Option<String>),
    /// A closure, by its type as printed (`{closure@file:l:c: l:c}`); its
    /// operands are its captures, named.
    Closure(String),
    /// A coroutine in its unresumed state, by its type as printed
    /// (`{coroutine@file:l:c: l:c (#0)}`); its operands are its upvars,
    /// named.
    Coroutine(String),
}

/// The right side of an assignment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrRvalue {
    Use(IrOperand),
    Ref(spec::MirBorrowKind, IrPlace),
    CopyForDeref(IrPlace),
    Binary(spec::MirBinOp, IrOperand, IrOperand),
    Unary(spec::MirUnOp, IrOperand),
    Discriminant(IrPlace),
    /// An aggregate and its operands; a struct aggregate's operands are
    /// named by field.
    Aggregate(IrAggregate, Vec<(Option<String>, IrOperand)>),
    Cast(spec::MirCastKind, IrOperand, String),
    /// `&raw const p` (`false`) or `&raw mut p` (`true`): a place's address.
    RawPtr(bool, IrPlace),
    /// `&raw const (fake) p`: a pointer made only for its metadata
    /// (rustc's `RawPtrKind::FakeForPtrMetadata`), never dereferenced.
    MetadataPtr(IrPlace),
    /// Any other rvalue: its kind and text.
    Other(spec::MirRvalue, String),
}

/// A terminator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IrTerminator {
    Goto(IrBlockId),
    /// `switchInt`: the operand, the value of each arm, and `otherwise`.
    Switch(IrOperand, Vec<(i128, IrBlockId)>, IrBlockId),
    Return,
    Unreachable,
    /// A drop: the value's destructor runs, then control goes on.
    Drop(IrBlockId),
    /// A call: where the result goes, the callee as printed, the arguments,
    /// and where control returns (none for a call that does not return).
    Call {
        destination: IrPlace,
        callee: String,
        args: Vec<IrOperand>,
        target: Option<IrBlockId>,
    },
    /// An assert: the condition, the value it must have, what it checks,
    /// and the block after it.
    Assert {
        condition: IrOperand,
        expected: bool,
        kind: spec::MirAssertKind,
        target: IrBlockId,
    },
    /// `falseEdge` and `falseUnwind`: control goes to the real edge.
    False(spec::MirTerminatorKind, IrBlockId),
    /// Any other terminator: its kind and text.
    Other(spec::MirTerminatorKind, String),
}

impl IrTerminator {
    /// The blocks control may go to next, on the paths that do not unwind.
    pub(crate) fn successors(&self) -> Vec<IrBlockId> {
        match self {
            Self::Goto(b) | Self::Drop(b) | Self::False(_, b) => vec![*b],
            Self::Switch(_, arms, otherwise) => {
                let mut out: Vec<IrBlockId> = arms.iter().map(|(_, b)| *b).collect();
                out.push(*otherwise);
                out
            }
            Self::Call { target, .. } => target.iter().copied().collect(),
            Self::Assert { target, .. } => vec![*target],
            Self::Return | Self::Unreachable | Self::Other(..) => Vec::new(),
        }
    }
}

#[cfg(test)]
pub(crate) mod ir_tests {
    use super::*;
    use crate::mir::spec::{
        MirAggregateKind, MirAssertKind, MirBinOp, MirBorrowKind, MirCastKind,
        MirNonDivergingIntrinsic, MirOperand, MirProjectionElem, MirRuntimeChecks, MirRvalue,
        MirStatementKind, MirTerminatorKind, MirUnOp,
    };

    // Kinds the parser reads no further than their kind (TEST-03): rustc
    // 1.97.1's dumps of a scratch crate `kinds` (`#![feature(explicit_tail_calls)]`
    // and these functions), made as the dumps in `mir::lower`'s tests are:
    //
    //   RUSTC_BOOTSTRAP=1 rustc --edition 2021 --crate-type lib --crate-name kinds
    //     -Ztrim-diagnostic-paths=no -Zdump-mir=ElaborateBoxDerefs
    //     -Coverflow-checks=on -Cdebug-assertions=off --emit=mir
    //     -Zdump-mir-dir=<dir> <file>

    /// `kinds`' `pub fn zeros() -> [u8; 4] { [0; 4] }`: an array repeat.
    pub(crate) const ZEROS: &str = "// MIR for `zeros` before ElaborateBoxDerefs

fn zeros() -> [u8; 4] {
    let mut _0: [u8; 4];

    bb0: {
        _0 = [const 0_u8; 4];
        return;
    }
}
";

    /// `kinds`' `pub fn tail(x: u32) -> u32 { become id(x) }`: an explicit tail call.
    pub(crate) const TAIL: &str = "// MIR for `tail` before ElaborateBoxDerefs

fn tail(_1: u32) -> u32 {
    debug x => _1;
    let mut _0: u32;
    let mut _2: !;
    let mut _3: u32;

    bb0: {
        StorageLive(_2);
        StorageLive(_3);
        _3 = copy _1;
        tailcall id(move _3);
    }
}
";

    /// `kinds`' `pub fn pause() { unsafe { core::arch::asm!(`nop`) } }`: inline assembly.
    pub(crate) const PAUSE: &str = "// MIR for `pause` before ElaborateBoxDerefs

fn pause() -> () {
    let mut _0: ();

    bb0: {
        _0 = const ();
        asm!(\"nop\", options()) -> [return: bb1, unwind unreachable];
    }

    bb1: {
        return;
    }
}
";

    /// The one body of `text`.
    fn body(text: &str) -> IrBody {
        let mut read = super::super::parse::bodies(text);
        assert_eq!(read.len(), 1, "one body");
        read.remove(0)
    }

    #[test]
    fn a_line_the_parser_cannot_read_is_kept_as_its_kind_and_text() {
        assert_eq!(
            body(ZEROS).blocks[0].statements[0],
            IrStatement::Assign(
                IrPlace {
                    local: 0,
                    projection: Vec::new(),
                },
                IrRvalue::Other(spec::MirRvalue::Repeat, "[const 0_u8; 4]".to_string())
            )
        );
        assert_eq!(
            body(TAIL).blocks[0].terminator,
            IrTerminator::Other(
                spec::MirTerminatorKind::TailCall,
                "tailcall id(move _3)".to_string()
            )
        );
        let pause = body(PAUSE);
        assert_eq!(
            pause.blocks[0].terminator,
            IrTerminator::Other(
                spec::MirTerminatorKind::InlineAsm,
                "asm!(\"nop\", options()) -> [return: bb1, unwind unreachable]".to_string()
            )
        );
        // A terminator kept as text goes nowhere the lowering follows.
        assert!(pause.blocks[0].terminator.successors().is_empty());
    }

    #[test]
    fn every_spec_kind_round_trips_through_the_coverage_report() {
        let mut kinds: Vec<&str> = Vec::new();
        kinds.extend(MirStatementKind::ALL.iter().map(|k| k.path()));
        kinds.extend(MirNonDivergingIntrinsic::ALL.iter().map(|k| k.path()));
        kinds.extend(MirTerminatorKind::ALL.iter().map(|k| k.path()));
        kinds.extend(MirRvalue::ALL.iter().map(|k| k.path()));
        kinds.extend(MirOperand::ALL.iter().map(|k| k.path()));
        kinds.extend(MirRuntimeChecks::ALL.iter().map(|k| k.path()));
        kinds.extend(MirProjectionElem::ALL.iter().map(|k| k.path()));
        kinds.extend(MirBorrowKind::ALL.iter().map(|k| k.path()));
        kinds.extend(MirCastKind::ALL.iter().map(|k| k.path()));
        kinds.extend(MirAggregateKind::ALL.iter().map(|k| k.path()));
        kinds.extend(MirBinOp::ALL.iter().map(|k| k.path()));
        kinds.extend(MirUnOp::ALL.iter().map(|k| k.path()));
        kinds.extend(MirAssertKind::ALL.iter().map(|k| k.path()));
        let report = super::super::coverage::report();
        // Each row, `#   <path>: lowered: ..` or `#   <path>: residue: ..`,
        // read back to its kind's path.
        let mut rows: Vec<&str> = Vec::new();
        let mut lowered = 0;
        for line in report.lines().filter_map(|l| l.strip_prefix("#   ")) {
            let (path, how) = line.split_once(": ").expect("a row names its kind");
            assert!(
                how.starts_with("lowered: ") || how.starts_with("residue: "),
                "{line}"
            );
            lowered += usize::from(how.starts_with("lowered: "));
            rows.push(path);
        }
        assert_eq!(rows, kinds);
        let unique: std::collections::BTreeSet<&str> = kinds.iter().copied().collect();
        assert_eq!(unique.len(), kinds.len(), "a kind's path names one kind");
        assert!(
            report.starts_with(&format!(
                "# MIR kinds at toolchain {}: {lowered} of {} lowered;",
                spec::TOOLCHAIN,
                kinds.len()
            )),
            "{report}"
        );
    }
}
