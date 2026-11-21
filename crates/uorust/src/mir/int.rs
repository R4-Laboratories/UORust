//! Integers in the MIR path: every width and signedness by one rule.
//!
//! An integer is `Nat` whatever its type, because LexLean converts no `Nat`
//! to a signed family (`checked_convert` and `to_int` take only the
//! fixed-width families, see `upstream.toml`), so a cast between an
//! unsigned and a signed type closes only where both are `Nat`. An unsigned
//! value is held as itself. A signed value is held as its two's-complement
//! bit pattern, so the bits of an `iN` are the bits of the `uN` that Rust
//! itself reinterprets it as.
//!
//! An integer type is (bits, signed), and everything else comes from that
//! pair: the bits come from the type's name (see `lower::ty`), or for a
//! pointer-sized type from the declared targets' pointer widths, and `MIN`,
//! `MAX` and `BITS` come from the bits and the signedness. Every
//! `IntToInt` cast between any two widths is one rule, wrap or
//! sign-extend, parameterized by (from bits, from signed, to bits, to
//! signed).

use crate::lift::Ty;

/// An integer type at the declared targets' pointer widths (narrowest
/// first, as [`super::lower::Cx`] holds them).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Int {
    pub(crate) signed: bool,
    /// The width a value is held at: a pointer-sized signed value is the
    /// bit pattern at the widest declared width.
    pub(crate) held: u32,
    /// The width, where every declared target agrees on it.
    pub(crate) width: Option<u32>,
    /// The width the range every target agrees on is checked at: the
    /// narrowest.
    pub(crate) check: u32,
}

impl Int {
    /// The integer type of a MIR-path `Ty`.
    pub(crate) fn of(t: &Ty, widths: &[(u32, Vec<String>)]) -> Option<Self> {
        let narrow = widths.first().map_or(64, |(w, _)| *w);
        let wide = widths.last().map_or(narrow, |(w, _)| *w);
        let (bits, signed) = match t {
            Ty::Nat(b) => (*b, false),
            Ty::Signed(b) => (*b, true),
            // A `char` as `as` reads it: its scalar value, a `u32`.
            Ty::Scalar => (Some(32), false),
            _ => return None,
        };
        Some(match bits {
            Some(b) => Self {
                signed,
                held: b,
                width: Some(b),
                check: b,
            },
            None => Self {
                signed,
                held: wide,
                width: (narrow == wide).then_some(wide),
                check: narrow,
            },
        })
    }
}

/// The primitive an inherent owner printed by rustc names. Compiler-owned
/// namespaces cannot be rebound by a workspace alias or similarly named module.
pub(super) fn primitive_owner(owner: &str) -> Option<&str> {
    let owner = owner
        .strip_prefix("core::")
        .or_else(|| owner.strip_prefix("std::"))
        .unwrap_or(owner);
    let (namespace, implementation) = owner.split_once("::")?;
    let primitive = implementation.strip_prefix("<impl ")?.strip_suffix('>')?;
    ((namespace == "num" || namespace == primitive)
        && (crate::lift::PRIMITIVE_TYPES.contains(&primitive)
            || matches!(primitive, "f16" | "f128")))
    .then_some(primitive)
}

/// Primitive unary methods on their exact compiler-resolved integer type.
/// The optional guard describes the `Some` case of a checked result.
pub(crate) fn unary_method(
    path: &str,
    value: &str,
    from: &Ty,
    result: &Ty,
    widths: &[(u32, Vec<String>)],
) -> Option<(String, Option<String>)> {
    let (owner, method) = path.rsplit_once("::")?;
    let owner = primitive_owner(owner)?;
    let primitive = match from {
        Ty::Signed(Some(bits)) => format!("i{bits}"),
        Ty::Signed(None) => "isize".into(),
        Ty::Nat(Some(bits)) => format!("u{bits}"),
        Ty::Nat(None) => "usize".into(),
        _ => return None,
    };
    if owner != primitive {
        return None;
    }
    let int = Int::of(from, widths)?;
    let bits = int.width?;
    let (modulus, sign) = (pow2(bits), pow2(bits - 1));
    let negated =
        format!("(prim remainder (prim subtract {modulus} {value} : Nat) {modulus} 0 : Nat)");
    match method {
        "checked_neg" if *result == Ty::Option(Box::new(from.clone())) => {
            let guard = if int.signed {format!("(not ({value} =? {sign}))")} else {format!("({value} =? 0)")};
            Some((negated,Some(guard)))
        }
        "wrapping_neg" if result == from => Some((negated,None)),
        "unsigned_abs" if int.signed && *result == match from {Ty::Signed(width)=>Ty::Nat(*width),_=>return None} => {
            Some((format!("(if ({sign} <=? {value}) then {negated} else {value})"),None))
        }
        "signum" if int.signed && result == from => Some((format!("(if ({value} =? 0) then 0 else (if ({sign} <=? {value}) then (prim subtract {modulus} 1 : Nat) else 1))"),None)),
        _ => None,
    }
}

/// `2^e` in decimal, for any `e`.
pub(crate) fn pow2(e: u32) -> String {
    if e < 128 {
        return (1u128 << e).to_string();
    }
    let mut digits: Vec<u8> = vec![1];
    for _ in 0..e {
        let mut carry = 0;
        for d in &mut digits {
            let v = *d * 2 + carry;
            *d = v % 10;
            carry = v / 10;
        }
        if carry > 0 {
            digits.push(carry);
        }
    }
    digits.iter().rev().map(|d| char::from(b'0' + d)).collect()
}

/// The bit pattern of the literal `n` of the type, when `n` is one of its
/// values on every declared target.
pub(crate) fn literal(n: i128, int: Int) -> Option<String> {
    let m = n.unsigned_abs();
    let c = int.check;
    if !int.signed {
        return (n >= 0 && (c >= 128 || m < (1u128 << c))).then(|| m.to_string());
    }
    let half = 1u128 << (c - 1);
    if (n < 0 && m > half) || (n >= 0 && m >= half) {
        return None;
    }
    Some(match (n < 0, int.held) {
        (false, _) => m.to_string(),
        // `2^held - m`, below `2^128`.
        (true, 128) => (u128::MAX - m + 1).to_string(),
        (true, h) => ((1u128 << h) - m).to_string(),
    })
}

/// `x < y` on values of the type, as a formula of the naturals' order: a
/// signed pattern at or above `2^(w-1)` is negative, below every pattern
/// under it, and two patterns of one sign order as naturals. A literal
/// side's sign is decided here, so no case is left for it.
pub(crate) fn less(x: &str, y: &str, int: Int) -> String {
    let lt = format!("({x} <? {y})");
    if !int.signed {
        return lt;
    }
    let half = 1u128 << (int.held - 1);
    let (xv, yv) = (x.parse::<u128>().ok(), y.parse::<u128>().ok());
    let h = pow2(int.held - 1);
    let (xn, yp) = (format!("({h} <=? {x})"), format!("({y} <? {h})"));
    match (xv.map(|n| n >= half), yv.map(|n| n >= half)) {
        (Some(a), Some(b)) if a == b => (xv < yv).to_string(),
        (Some(a), Some(_)) => a.to_string(),
        (_, Some(false)) => format!("({lt} || {xn})"),
        (_, Some(true)) => format!("({xn} && {lt})"),
        (Some(false), None) => format!("({yp} && {lt})"),
        (Some(true), None) => format!("({yp} || {lt})"),
        (None, None) => format!("((((not {xn}) && {yp}) && {lt}) || ({xn} && ({yp} || {lt})))"),
    }
}

/// The result of Rust's three-way comparison in both its MIR and intrinsic forms.
pub(crate) fn compare(a: &str, b: &str, int: Int) -> String {
    let lt = less(a, b, int);
    let v = crate::order::ordering_value;
    format!(
        "(if {lt} then {} else (if ({a} =? {b}) then {} else {}))",
        v("Less"),
        v("Equal"),
        v("Greater")
    )
}

/// `x as to`, for `x` of the type `from`: wrap, or sign-extend. The value,
/// and the condition under which it is the cast's result on every declared
/// target (`None` when it always is).
///
/// The result is held at the width the target type is held at. A signed
/// source widened has its sign bit copied into every new bit: a negative
/// value gains `2^to - 2^from`. Any other cast keeps the low `to` bits.
/// When the target's width differs between the declared targets, the
/// result is the same on all of them exactly when the value is in the
/// target's range at the narrowest width, and that is the condition.
pub(crate) fn cast(x: &str, from: Int, to: Int, same: bool) -> (String, Option<String>) {
    let (f, t) = (from.held, to.held);
    if same {
        return (x.to_string(), None);
    }
    // `2^a - 2^b`, for `b < a <= 128`.
    let gap = |a: u32, b: u32| (u128::MAX >> (128 - a)) - ((1u128 << b) - 1);
    let value = if from.signed && t > f {
        format!(
            "(if ({x} <? {}) then {x} else ({x} + {}))",
            pow2(f - 1),
            gap(t, f)
        )
    } else if t >= f {
        x.to_string()
    } else {
        format!("(prim remainder {x} {} 0 : Nat)", pow2(t))
    };
    if to.width.is_some() {
        return (value, None);
    }
    // A pointer-sized target whose width differs between targets.
    let n = to.check;
    let holds = match (from.signed, to.signed) {
        // `[0, 2^n)`; a signed value's nonnegative half is below `2^(f-1)`.
        (false, false) => (f > n).then(|| format!("({x} <? {})", pow2(n))),
        (true, false) => Some(format!("({x} <? {})", pow2((f - 1).min(n)))),
        // `[0, 2^(n-1))`.
        (false, true) => (f >= n).then(|| format!("({x} <? {})", pow2(n - 1))),
        // `[-2^(n-1), 2^(n-1))`: the low half, or the top of the pattern.
        (true, true) => {
            (f > n).then(|| format!("(({x} <? {}) || ({} <=? {x}))", pow2(n - 1), gap(f, n - 1)))
        }
    };
    (value, holds)
}

/// An associated constant of a primitive integer's, as [`assoc`] finds it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Assoc {
    /// The value held, and its type.
    Held(String, Ty),
    /// `BITS`, `MAX` or `MIN` of a pointer-sized type, whose value differs
    /// between the declared targets.
    Varies,
}

/// An associated constant of a primitive integer, `BITS`, `MAX` or `MIN`,
/// from the type's (bits, signed); `None` for any other name.
pub(crate) fn assoc(name: &str, t: &Ty, int: Int) -> Option<Assoc> {
    let Some(w) = int.width else {
        return matches!(name, "BITS" | "MAX" | "MIN").then_some(Assoc::Varies);
    };
    // `2^k - 1`, for `1 <= k <= 128`.
    let ones = |k: u32| (u128::MAX >> (128 - k)).to_string();
    let (v, t) = match (name, int.signed) {
        ("BITS", _) => (w.to_string(), Ty::Nat(Some(32))),
        ("MAX", false) => (ones(w), t.clone()),
        ("MAX", true) => (ones(w - 1), t.clone()),
        ("MIN", false) => ("0".into(), t.clone()),
        ("MIN", true) => (pow2(w - 1), t.clone()),
        _ => return None,
    };
    Some(Assoc::Held(v, t))
}

/// A recursive helper on `Nat` that the integer rules call where a bit
/// operation has no closed form in LexLean's primitives: each recurses once,
/// on its first parameter `step`ped down from a nonzero value, which a
/// `linear_arithmetic` theorem shows decreases it.
pub(crate) struct Helper {
    pub(crate) name: &'static str,
    pub(crate) params: &'static [&'static str],
    /// The first parameter at the recursive call.
    pub(crate) step: &'static str,
    pub(crate) body: &'static str,
    /// The other helpers the body calls.
    pub(crate) uses: &'static [&'static str],
}

/// `x / 2`, `x % 2` and `y / 2`, `y % 2` as the bodies write them.
macro_rules! halve {
    ($v:literal) => {
        concat!("(prim quotient ", $v, " 2 0 : Nat)")
    };
}
macro_rules! low {
    ($v:literal) => {
        concat!("(prim remainder ", $v, " 2 0 : Nat)")
    };
}

/// Every helper: `2^k`, AND, OR and XOR bit by bit from the low bit, the
/// count of one bits, the bit length, the trailing zeros of a nonzero
/// value, and the low `n` bits reversed.
pub(crate) const HELPERS: &[Helper] = &[
    Helper {
        name: "mirPowTwo",
        params: &["k"],
        step: "(prim subtract k 1 : Nat)",
        body: "(if (k =? 0) then 1 else (prim multiply 2 (mirPowTwo (prim subtract k 1 : Nat)) : Nat))",
        uses: &[],
    },
    Helper {
        name: "mirBitAnd",
        params: &["x", "y"],
        step: halve!("x"),
        body: concat!(
            "(if (x =? 0) then 0 else ((prim multiply 2 (mirBitAnd ", halve!("x"), " ", halve!("y"),
            ") : Nat) + (prim multiply ", low!("x"), " ", low!("y"), " : Nat)))"
        ),
        uses: &[],
    },
    Helper {
        name: "mirBitOr",
        params: &["x", "y"],
        step: halve!("x"),
        body: concat!(
            "(if (x =? 0) then y else ((prim multiply 2 (mirBitOr ", halve!("x"), " ", halve!("y"),
            ") : Nat) + (prim subtract (", low!("x"), " + ", low!("y"), ") (prim multiply ",
            low!("x"), " ", low!("y"), " : Nat) : Nat)))"
        ),
        uses: &[],
    },
    Helper {
        name: "mirBitXor",
        params: &["x", "y"],
        step: halve!("x"),
        body: concat!(
            "(if (x =? 0) then y else ((prim multiply 2 (mirBitXor ", halve!("x"), " ", halve!("y"),
            ") : Nat) + (prim remainder (", low!("x"), " + ", low!("y"), ") 2 0 : Nat)))"
        ),
        uses: &[],
    },
    Helper {
        name: "mirCountOnes",
        params: &["x"],
        step: halve!("x"),
        body: concat!(
            "(if (x =? 0) then 0 else (", low!("x"), " + (mirCountOnes ", halve!("x"), ")))"
        ),
        uses: &[],
    },
    Helper {
        name: "mirBitLength",
        params: &["x"],
        step: halve!("x"),
        body: concat!("(if (x =? 0) then 0 else (1 + (mirBitLength ", halve!("x"), ")))"),
        uses: &[],
    },
    Helper {
        name: "mirTrailingZeros",
        params: &["x"],
        step: halve!("x"),
        body: concat!(
            "(if (x =? 0) then 0 else (prim multiply (prim subtract 1 ", low!("x"),
            " : Nat) (1 + (mirTrailingZeros ", halve!("x"), ")) : Nat))"
        ),
        uses: &[],
    },
    Helper {
        name: "mirReverseBits",
        params: &["n", "x"],
        step: "(prim subtract n 1 : Nat)",
        body: concat!(
            "(if (n =? 0) then 0 else ((prim multiply ", low!("x"),
            " (mirPowTwo (prim subtract n 1 : Nat)) : Nat) + (mirReverseBits (prim subtract n 1 : Nat) ",
            halve!("x"), ")))"
        ),
        uses: &["mirPowTwo"],
    },
];

/// The helper of this name.
pub(crate) fn helper(name: &str) -> Option<&'static Helper> {
    HELPERS.iter().find(|h| h.name == name)
}

/// `2^e` for an exponent term: a literal for a literal, else `mirPowTwo`
/// (whose use the caller records).
pub(crate) fn pow2_of(e: &str) -> (String, bool) {
    match e.parse::<u32>() {
        Ok(k) => (pow2(k), false),
        Err(_) => (format!("(mirPowTwo {e})"), true),
    }
}

/// An integer intrinsic of core's, by its name, on values of the integer
/// type `int` (an operation on two of them where it takes two): its value,
/// what must hold for it to be defined (core's precondition, an obligation),
/// the helpers it calls and, for an overflowing one, whether it overflowed.
/// Every one is a rule in (bits, signed); one whose result depends on a
/// width the declared targets differ on is `None`.
pub(crate) struct Applied {
    pub(crate) value: String,
    pub(crate) overflow: Option<String>,
    pub(crate) requires: Vec<String>,
    pub(crate) uses: Vec<&'static str>,
}

/// The order key of a signed pattern, `x + 2^(w-1)` mod `2^w`, and the
/// signed pattern of `MIN` and `MAX`: `2^(w-1)` and `2^(w-1) - 1`.
fn key(x: &str, int: Int) -> String {
    let (m, h) = (pow2(int.held), pow2(int.held - 1));
    format!("(prim remainder ({x} + {h}) {m} 0 : Nat)")
}

/// The rule of the intrinsic `name` at `int`, on the argument terms `a`.
/// (`unchecked_*` and `exact_div` are the MIR operators' own rules, see
/// `lower`, with core's precondition as an obligation.)
pub(crate) fn intrinsic(name: &str, a: &[&str], int: Int) -> Option<Applied> {
    let w = int.width?;
    let (m, h) = (pow2(w), pow2(w - 1));
    let max = if int.signed {
        format!("(prim subtract {h} 1 : Nat)")
    } else {
        format!("(prim subtract {m} 1 : Nat)")
    };
    let wrap = |s: String| format!("(prim remainder {s} {m} 0 : Nat)");
    let plain = |value: String| Applied {
        value,
        overflow: None,
        requires: Vec::new(),
        uses: Vec::new(),
    };
    let add = |x: &str, y: &str| wrap(format!("({x} + {y})"));
    let sub = |x: &str, y: &str| wrap(format!("(prim subtract ({x} + {m}) {y} : Nat)"));
    let mul = |x: &str, y: &str| wrap(format!("(prim multiply {x} {y} : Nat)"));
    let (kx, ky) = match a {
        [x, y, ..] if int.signed => (key(x, int), key(y, int)),
        [x, y, ..] => (x.to_string(), y.to_string()),
        _ => (String::new(), String::new()),
    };
    Some(match (name, a) {
        ("wrapping_add", [x, y]) => plain(add(x, y)),
        ("wrapping_sub", [x, y]) => plain(sub(x, y)),
        ("wrapping_mul", [x, y]) => plain(mul(x, y)),
        // Overflow is the exact result's leaving the range: of the keys,
        // offset by `2^(w-1)`, for a signed value.
        ("add_with_overflow" | "sub_with_overflow" | "mul_with_overflow", [x, y]) => {
            let (value, over) = match (name, int.signed) {
                ("add_with_overflow", false) => (add(x, y), format!("({max} <? ({x} + {y}))")),
                ("sub_with_overflow", false) => (sub(x, y), format!("({x} <? {y})")),
                ("mul_with_overflow", false) => (
                    mul(x, y),
                    format!("({max} <? (prim multiply {x} {y} : Nat))"),
                ),
                ("add_with_overflow", true) => (
                    add(x, y),
                    format!("((({kx} + {ky}) <? {h}) || ((prim subtract {m} 1 : Nat) <? (prim subtract ({kx} + {ky}) {h} : Nat)))"),
                ),
                ("sub_with_overflow", true) => (
                    sub(x, y),
                    format!("((({kx} + {h}) <? {ky}) || (({ky} + {m}) <=? ({kx} + {h})))"),
                ),
                _ => {
                    // The product of the values, `(kx - h)(ky - h)`, is in
                    // range when `kx*ky + h^2` lies within `h` of `h(kx + ky)`.
                    let p = format!("((prim multiply {kx} {ky} : Nat) + {})", pow2(2 * w - 2));
                    let q = format!("(prim multiply {h} ({kx} + {ky}) : Nat)");
                    (mul(x, y), format!("(not (({q} <=? ({p} + {h})) && ({p} <? ({q} + {h}))))"))
                }
            };
            Applied {
                overflow: Some(over),
                ..plain(value)
            }
        }
        ("saturating_add", [x, y]) if !int.signed => plain(format!(
            "(if (({x} + {y}) <=? {max}) then ({x} + {y}) else {max})"
        )),
        ("saturating_sub", [x, y]) if !int.signed => {
            plain(format!("(prim subtract {x} {y} : Nat)"))
        }
        ("saturating_add", [x, y]) => plain(format!(
            "(if (({kx} + {ky}) <? {h}) then {h} else (if (({m} + {h}) <=? ({kx} + {ky})) then {max} else {}))",
            add(x, y)
        )),
        ("saturating_sub", [x, y]) => plain(format!(
            "(if (({kx} + {h}) <? {ky}) then {h} else (if (({ky} + {m}) <=? ({kx} + {h})) then {max} else {}))",
            sub(x, y)
        )),
        // `x` rotated left by `k mod w`: its low bits moved up and its high
        // bits moved down.
        ("rotate_left" | "rotate_right", [x, k]) => {
            let r = match k.parse::<u32>() {
                Ok(k) if name == "rotate_left" => (k % w).to_string(),
                Ok(k) => ((w - k % w) % w).to_string(),
                Err(_) if name == "rotate_left" => format!("(prim remainder {k} {w} 0 : Nat)"),
                Err(_) => format!(
                    "(prim remainder (prim subtract {w} (prim remainder {k} {w} 0 : Nat) : Nat) {w} 0 : Nat)"
                ),
            };
            let back = match r.parse::<u32>() {
                Ok(r) => (w - r).to_string(),
                Err(_) => format!("(prim subtract {w} {r} : Nat)"),
            };
            let (up, u1) = pow2_of(&r);
            let (down, u2) = pow2_of(&back);
            Applied {
                uses: if u1 || u2 { vec!["mirPowTwo"] } else { Vec::new() },
                ..plain(format!(
                    "({} + (prim quotient {x} {down} 0 : Nat))",
                    mul(x, &up)
                ))
            }
        }
        ("ctpop", [x]) => Applied {
            uses: vec!["mirCountOnes"],
            ..plain(format!("(mirCountOnes {x})"))
        },
        ("ctlz" | "ctlz_nonzero", [x]) => Applied {
            uses: vec!["mirBitLength"],
            requires: (name == "ctlz_nonzero").then(|| format!("(({x} =? 0) = false)")).into_iter().collect(),
            ..plain(format!("(prim subtract {w} (mirBitLength {x}) : Nat)"))
        },
        ("cttz", [x]) => Applied {
            uses: vec!["mirTrailingZeros"],
            ..plain(format!("(if ({x} =? 0) then {w} else (mirTrailingZeros {x}))"))
        },
        ("cttz_nonzero", [x]) => Applied {
            uses: vec!["mirTrailingZeros"],
            requires: vec![format!("(({x} =? 0) = false)")],
            ..plain(format!("(mirTrailingZeros {x})"))
        },
        // Byte `i` of `w / 8` moved to byte `w / 8 - 1 - i`.
        ("bswap", [x]) if w % 8 == 0 => {
            let n = w / 8;
            let bytes: Vec<String> = (0..n)
                .map(|i| {
                    let byte = if i == 0 {
                        format!("(prim remainder {x} 256 0 : Nat)")
                    } else {
                        format!("(prim remainder (prim quotient {x} {} 0 : Nat) 256 0 : Nat)", pow2(8 * i))
                    };
                    match n - 1 - i {
                        0 => byte,
                        j => format!("(prim multiply {byte} {} : Nat)", pow2(8 * j)),
                    }
                })
                .collect();
            plain(bytes.into_iter().reduce(|s, b| format!("({s} + {b})"))?)
        }
        ("bitreverse", [x]) => Applied {
            uses: vec!["mirReverseBits"],
            ..plain(format!("(mirReverseBits {w} {x})"))
        },
        // Core's precondition: no bit is set in both.
        ("disjoint_bitor", [x, y]) => Applied {
            uses: vec!["mirBitOr", "mirBitAnd"],
            requires: vec![format!("((mirBitAnd {x} {y}) = 0)")],
            ..plain(format!("(mirBitOr {x} {y})"))
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unary_methods_require_matching_owner_result_and_target_width_ue_58() {
        let widths = [(64, Vec::new())];
        for bits in [8, 16, 32, 64, 128] {
            let input = Ty::Signed(Some(bits));
            let option = Ty::Option(Box::new(input.clone()));
            let path = format!("core::num::<impl i{bits}>::checked_neg");
            assert!(unary_method(&path, "x", &input, &option, &widths).is_some());
            assert!(unary_method(&path, "x", &Ty::Nat(Some(bits)), &option, &widths).is_none());
            assert!(unary_method(&path, "x", &input, &Ty::Bool, &widths).is_none());
            assert!(unary_method(
                &path.replace("core::num", "other::num"),
                "x",
                &input,
                &option,
                &widths
            )
            .is_none());
        }
        let input = Ty::Signed(None);
        assert!(unary_method(
            "core::num::<impl isize>::unsigned_abs",
            "x",
            &input,
            &Ty::Nat(None),
            &[(32, Vec::new()), (64, Vec::new())]
        )
        .is_none());
        assert!(unary_method(
            "core::num::<impl isize>::unsigned_abs",
            "x",
            &input,
            &Ty::Nat(None),
            &widths
        )
        .is_some());
    }

    /// The integer intrinsics whose rule is `intrinsic`'s, by name.
    const INTRINSICS: &[&str] = &[
        "wrapping_add",
        "wrapping_sub",
        "wrapping_mul",
        "add_with_overflow",
        "sub_with_overflow",
        "mul_with_overflow",
        "saturating_add",
        "saturating_sub",
        "rotate_left",
        "rotate_right",
        "ctpop",
        "ctlz",
        "ctlz_nonzero",
        "cttz",
        "cttz_nonzero",
        "bswap",
        "bitreverse",
        "disjoint_bitor",
    ];

    fn one() -> Vec<(u32, Vec<String>)> {
        vec![(64, vec!["x86_64-unknown-linux-gnu".into()])]
    }

    fn many() -> Vec<(u32, Vec<String>)> {
        vec![(16, Vec::new()), (32, Vec::new()), (64, Vec::new())]
    }

    /// Every primitive integer's `Ty`.
    fn every() -> Vec<Ty> {
        let mut out = Vec::new();
        for b in [Some(8), Some(16), Some(32), Some(64), Some(128), None] {
            out.push(Ty::Nat(b));
            out.push(Ty::Signed(b));
        }
        out
    }

    fn get(name: &str, t: &Ty, w: &[(u32, Vec<String>)]) -> String {
        let int = Int::of(t, w).unwrap();
        match assoc(name, t, int) {
            Some(Assoc::Held(v, _)) => v,
            other => panic!("{name}: {other:?}"),
        }
    }

    /// The bounds the rule derives are Rust's own.
    #[test]
    fn bounds_are_rusts() {
        let w = one();
        let max = |t: Ty| get("MAX", &t, &w);
        let min = |t: Ty| get("MIN", &t, &w);
        assert_eq!(max(Ty::Nat(Some(8))), u8::MAX.to_string());
        assert_eq!(max(Ty::Nat(Some(16))), u16::MAX.to_string());
        assert_eq!(max(Ty::Nat(Some(32))), u32::MAX.to_string());
        assert_eq!(max(Ty::Nat(Some(64))), u64::MAX.to_string());
        assert_eq!(max(Ty::Nat(Some(128))), u128::MAX.to_string());
        assert_eq!(max(Ty::Nat(None)), u64::MAX.to_string());
        assert_eq!(max(Ty::Signed(Some(8))), i8::MAX.to_string());
        assert_eq!(max(Ty::Signed(Some(16))), i16::MAX.to_string());
        assert_eq!(max(Ty::Signed(Some(32))), i32::MAX.to_string());
        assert_eq!(max(Ty::Signed(Some(64))), i64::MAX.to_string());
        assert_eq!(max(Ty::Signed(Some(128))), i128::MAX.to_string());
        assert_eq!(max(Ty::Signed(None)), i64::MAX.to_string());
        // MIN is held as its bit pattern: the unsigned reinterpretation.
        assert_eq!(min(Ty::Signed(Some(8))), (i8::MIN as u8).to_string());
        assert_eq!(min(Ty::Signed(Some(16))), (i16::MIN as u16).to_string());
        assert_eq!(min(Ty::Signed(Some(32))), (i32::MIN as u32).to_string());
        assert_eq!(min(Ty::Signed(Some(64))), (i64::MIN as u64).to_string());
        assert_eq!(min(Ty::Signed(Some(128))), (i128::MIN as u128).to_string());
        assert_eq!(min(Ty::Nat(Some(128))), "0");
        assert_eq!(get("BITS", &Ty::Signed(None), &w), "64");
        assert_eq!(get("BITS", &Ty::Nat(Some(128)), &w), u128::BITS.to_string());
        // 2^128 is u128::MAX plus one, in decimal.
        let max = u128::MAX.to_string();
        let p = pow2(128);
        assert_eq!(p.len(), max.len());
        assert_eq!(p[..p.len() - 1], max[..max.len() - 1]);
        assert_eq!(p.as_bytes()[p.len() - 1], max.as_bytes()[max.len() - 1] + 1);
        let isize = Int::of(&Ty::Signed(None), &many()).unwrap();
        assert_eq!(assoc("MAX", &Ty::Signed(None), isize), Some(Assoc::Varies));
        assert!(assoc("count", &Ty::Signed(None), isize).is_none());
    }

    /// Evaluate a lowered cast's term on one value: the term is one of the
    /// three forms [`cast`] writes.
    fn eval(v: &str, x: u128) -> u128 {
        let num = |s: &str| s.parse::<u128>().unwrap();
        if let Some(rest) = v.strip_prefix("(if (x <? ") {
            let (half, rest) = rest.split_once(')').unwrap();
            let add = rest.rsplit_once("(x + ").unwrap().1.trim_end_matches(')');
            if x < num(half) {
                x
            } else {
                x.wrapping_add(num(add))
            }
        } else if let Some(rest) = v.strip_prefix("(prim remainder x ") {
            x % num(rest.split_once(' ').unwrap().0)
        } else {
            assert_eq!(v, "x");
            x
        }
    }

    /// Every cast between two widths agrees with Rust's own `as`, on the
    /// edges of every source type, on one 64-bit target.
    #[test]
    fn casts_are_rusts() {
        let w = one();
        // The bit pattern of the value `v` as the type `t`, by Rust's `as`.
        let pattern = |v: i128, t: &Ty| -> u128 {
            match t {
                Ty::Nat(Some(8)) | Ty::Signed(Some(8)) => v as u8 as u128,
                Ty::Nat(Some(16)) | Ty::Signed(Some(16)) => v as u16 as u128,
                Ty::Nat(Some(32)) | Ty::Signed(Some(32)) => v as u32 as u128,
                Ty::Nat(Some(64)) | Ty::Signed(Some(64)) => v as u64 as u128,
                Ty::Nat(None) | Ty::Signed(None) => v as u64 as u128,
                _ => v as u128,
            }
        };
        // The value a bit pattern of the type `t` stands for.
        let value = |p: u128, t: &Ty| -> i128 {
            match t {
                Ty::Signed(Some(8)) => p as u8 as i8 as i128,
                Ty::Signed(Some(16)) => p as u16 as i16 as i128,
                Ty::Signed(Some(32)) => p as u32 as i32 as i128,
                Ty::Signed(Some(64)) | Ty::Signed(None) => p as u64 as i64 as i128,
                _ => p as i128,
            }
        };
        let samples: [i128; 9] = [0, 1, 127, 128, 255, -1, -128, i64::MIN as i128, i128::MIN];
        for from in every() {
            for to in every() {
                let (fi, ti) = (Int::of(&from, &w).unwrap(), Int::of(&to, &w).unwrap());
                let (v, holds) = cast("x", fi, ti, from == to);
                assert_eq!(holds, None);
                for s in samples {
                    let x = pattern(s, &from);
                    let want = pattern(value(x, &from), &to);
                    assert_eq!(eval(&v, x), want, "{s} as {from:?} as {to:?}");
                }
            }
        }
    }

    /// Signed order on bit patterns is Rust's order on the values.
    #[test]
    fn order_is_rusts() {
        let int = Int::of(&Ty::Signed(Some(8)), &one()).unwrap();
        // -56 < 5.
        assert_eq!(less("200", "5", int), "true");
        assert_eq!(less("5", "200", int), "false");
        assert_eq!(less("x", "0", int), "((x <? 0) || (128 <=? x))");
        assert_eq!(
            less("x", "y", Int::of(&Ty::Nat(Some(8)), &one()).unwrap()),
            "(x <? y)"
        );
    }

    /// A pointer-sized target whose width differs states the range it
    /// agrees on.
    #[test]
    fn varying_targets_state_their_range() {
        let w = many();
        let i = |t: Ty| Int::of(&t, &w).unwrap();
        let holds = |a: Ty, b: Ty| cast("x", i(a), i(b), false).1;
        assert_eq!(holds(Ty::Nat(Some(8)), Ty::Nat(None)), None);
        assert_eq!(
            holds(Ty::Nat(Some(32)), Ty::Nat(None)),
            Some("(x <? 65536)".into())
        );
        assert_eq!(
            holds(Ty::Signed(Some(8)), Ty::Nat(None)),
            Some("(x <? 128)".into())
        );
        assert_eq!(holds(Ty::Signed(Some(16)), Ty::Signed(None)), None);
        assert_eq!(holds(Ty::Nat(None), Ty::Nat(Some(64))), None);
        assert_eq!(literal(-1, i(Ty::Signed(None))), Some(u64::MAX.to_string()));
        assert_eq!(literal(40000, i(Ty::Signed(None))), None);
        assert_eq!(
            literal(-1, i(Ty::Signed(Some(128)))),
            Some(u128::MAX.to_string())
        );
        assert_eq!(literal(256, i(Ty::Nat(Some(8)))), None);
    }

    /// Every helper recurses on its first parameter, which its step
    /// decreases, and calls only helpers the table has.
    #[test]
    fn helpers_are_well_founded_and_closed() {
        for h in HELPERS {
            assert!(
                h.body.contains(&format!("({} {}", h.name, h.step)),
                "{}",
                h.name
            );
            assert!(
                h.body.starts_with(&format!("(if ({} =? 0)", h.params[0])),
                "{}",
                h.name
            );
            for u in h.uses {
                assert!(helper(u).is_some(), "{} uses {u}", h.name);
            }
        }
    }

    /// Every rule is one in (bits, signed): it holds at every width the
    /// declared targets agree on, and at none they differ on.
    #[test]
    fn rules_take_a_fixed_width() {
        for t in every() {
            for w in [one(), many()] {
                let int = Int::of(&t, &w).unwrap();
                for n in INTRINSICS {
                    let a: &[&str] = if n.starts_with("ct") || *n == "bswap" || *n == "bitreverse" {
                        &["x"]
                    } else {
                        &["x", "y"]
                    };
                    let applied = intrinsic(n, a, int);
                    assert_eq!(applied.is_some(), int.width.is_some(), "{n} at {t:?}");
                    if let Some(r) = applied {
                        assert_eq!(r.overflow.is_some(), n.ends_with("_with_overflow"), "{n}");
                    }
                }
            }
        }
    }

    /// A few values the rules give, as LexLean reads the literals they
    /// fold: a byte swap, a rotation by a literal amount.
    #[test]
    fn literal_folds() {
        let u16 = Int::of(&Ty::Nat(Some(16)), &one()).unwrap();
        assert_eq!(
            intrinsic("bswap", &["x"], u16).unwrap().value,
            "((prim multiply (prim remainder x 256 0 : Nat) 256 : Nat) + (prim remainder (prim quotient x 256 0 : Nat) 256 0 : Nat))"
        );
        let r = intrinsic("rotate_left", &["x", "3"], u16).unwrap();
        assert!(r.uses.is_empty());
        assert!(
            r.value.contains("(prim quotient x 8192 0 : Nat)"),
            "{}",
            r.value
        );
    }
}
