//! Import compiler-qualified calls through existing Rust type identities.
use crate::names::TypeIdentity;
use quote::ToTokens;
use std::collections::BTreeMap;

/// Read a Rust signature argument, including receivers in their declared form.
pub(crate) fn signature_input(p: &syn::FnArg) -> String {
    match p {
        syn::FnArg::Receiver(receiver) => match &receiver.kind {
            syn::ReceiverKind::Value => "Self".into(),
            syn::ReceiverKind::Reference(_, _, mutable) => if mutable.is_some() {
                "&mut Self"
            } else {
                "&Self"
            }
            .into(),
            syn::ReceiverKind::Typed(_, ty) => ty.to_token_stream().to_string(),
            _ => String::new(),
        },
        syn::FnArg::Typed(p) => p.ty.to_token_stream().to_string(),
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Method {
    owner: TypeIdentity,
    trait_identity: TypeIdentity,
    name: String,
    signature: Option<(Vec<TypeIdentity>, TypeIdentity)>,
}
impl Method {
    pub(crate) fn new(
        owner: &str,
        trait_ref: &str,
        name: &str,
        read: impl Fn(&str) -> Option<TypeIdentity>,
    ) -> Option<Self> {
        Some(Self {
            owner: read(owner)?,
            trait_identity: read(trait_ref)?,
            name: name.to_string(),
            signature: None,
        })
    }

    pub(crate) fn signature(
        mut self,
        inputs: &[String],
        result: &str,
        read: impl Fn(&str) -> Option<TypeIdentity>,
    ) -> Self {
        self.signature = inputs
            .iter()
            .map(|t| read(t))
            .collect::<Option<Vec<_>>>()
            .zip(read(result));
        self
    }
}
pub(crate) type Bindings = BTreeMap<String, BTreeMap<String, super::lower::Callee>>;

pub(crate) fn parts(callee: &str) -> Option<(String, String, String)> {
    let expr = syn::parse_str::<syn::ExprPath>(callee).ok()?;
    let qualified = expr.qself?;
    if qualified.position == 0 || qualified.position + 1 != expr.path.segments.len() {
        return None;
    }
    let mut path = expr.path;
    let name = path.segments.pop()?;
    if !matches!(name.arguments, syn::PathArguments::None) {
        return None;
    }
    Some((
        name.ident.to_string(),
        qualified.ty.to_token_stream().to_string(),
        path.segments
            .iter()
            .map(|s| s.to_token_stream().to_string())
            .collect::<Vec<_>>()
            .join("::"),
    ))
}

pub(crate) fn qualified(path: &str) -> bool {
    path.starts_with('<') && path.contains(" as ")
}

/// Shared definition index; each query still carries its source type scope.
pub(crate) struct Index<'a> {
    methods: BTreeMap<String, Vec<&'a super::lower::Callee>>,
}
impl<'a> Index<'a> {
    pub(crate) fn new(callees: &'a BTreeMap<String, super::lower::Callee>) -> Self {
        let mut methods: BTreeMap<String, Vec<_>> = BTreeMap::new();
        for callee in callees.values() {
            if let Some(method) = &callee.method {
                methods.entry(method.name.clone()).or_default().push(callee);
            }
        }
        Self { methods }
    }
    pub(crate) fn resolve(
        &self,
        callee: &str,
        read: impl Fn(&str) -> Option<TypeIdentity>,
    ) -> Option<&'a super::lower::Callee> {
        let (name, owner, reference) = parts(callee)?;
        let candidates = self.methods.get(&name)?;
        let owner = read(&owner)?;
        let trait_identity = read(&reference)?;
        let mut matching = candidates.iter().copied().filter(|callee| {
            let method = callee.method.as_ref().expect("indexed method");
            method.owner.matches(&owner) && method.trait_identity.matches(&trait_identity)
        });
        let selected = matching.next()?;
        matching.next().is_none().then_some(selected)
    }

    /// MIR can omit trait arguments that its concrete call signature determines.
    /// Source identities, including borrow ownership, supply those distinctions.
    pub(crate) fn resolve_call(
        &self,
        callee: &str,
        inputs: &[Option<String>],
        result: &str,
        read: impl Fn(&str) -> Option<TypeIdentity>,
    ) -> Option<&'a super::lower::Callee> {
        let (name, owner, reference) = parts(callee)?;
        let owner = read(&owner)?;
        let reference = read(&reference)?;
        let inputs = inputs
            .iter()
            .map(|t| read(t.as_deref()?))
            .collect::<Option<Vec<_>>>()?;
        let result = read(result)?;
        let mut matching = self.methods.get(&name)?.iter().copied().filter(|callee| {
            let method = callee.method.as_ref().expect("indexed method");
            let Some((parameters, returned)) = &method.signature else {
                return false;
            };
            method.owner.matches(&owner)
                && (method.trait_identity.matches(&reference)
                    || reference.bare_arguments() && method.trait_identity.same_head(&reference))
                && parameters.len() == inputs.len()
                && parameters.iter().zip(&inputs).all(|(a, b)| a.matches(b))
                && returned.matches(&result)
        });
        let selected = matching.next()?;
        matching.next().is_none().then_some(selected)
    }
}

/// Function identities reached directly or carried as values by compiler IR.
pub(crate) fn references(body: &super::IrBody) -> std::collections::BTreeSet<String> {
    use super::ir::{IrConstant, IrOperand, IrRvalue, IrStatement, IrTerminator};
    fn operand(value: &IrOperand, out: &mut std::collections::BTreeSet<String>) {
        if let IrOperand::Constant(IrConstant::Path(path)) = value {
            out.insert(path.clone());
        }
    }
    let mut out = std::collections::BTreeSet::new();
    for block in &body.blocks {
        for statement in &block.statements {
            if let IrStatement::Assign(_, value) = statement {
                match value {
                    IrRvalue::Use(v) | IrRvalue::Unary(_, v) | IrRvalue::Cast(_, v, _) => {
                        operand(v, &mut out)
                    }
                    IrRvalue::Binary(_, a, b) => {
                        operand(a, &mut out);
                        operand(b, &mut out);
                    }
                    IrRvalue::Aggregate(_, values) => {
                        for (_, v) in values {
                            operand(v, &mut out);
                        }
                    }
                    _ => (),
                }
            }
        }
        match &block.terminator {
            IrTerminator::Call { callee, args, .. } => {
                out.insert(callee.clone());
                for arg in args {
                    operand(arg, &mut out);
                }
            }
            IrTerminator::Switch(v, _, _) | IrTerminator::Assert { condition: v, .. } => {
                operand(v, &mut out)
            }
            _ => (),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn compiler_reference_closures_include_function_values_ue_79() {
        let text="fn caller(_1: u8) -> u8 {\n    let mut _0: u8;\n    let mut _2: fn(u8) -> u8;\n\n    bb0: {\n        _2 = const <Mark as Trait<u8>>::method;\n        _0 = <Mark as Other>::method(copy _1, const <Mark as Third>::function) -> [return: bb1, unwind continue];\n    }\n\n    bb1: {\n        return;\n    }\n}\n";
        let bodies = crate::mir::parse::bodies(text);
        assert_eq!(bodies.len(), 1);
        let refs = super::references(&bodies[0]);
        assert_eq!(
            refs,
            [
                "<Mark as Trait<u8>>::method",
                "<Mark as Other>::method",
                "<Mark as Third>::function"
            ]
            .into_iter()
            .map(str::to_string)
            .collect()
        );
    }
}
