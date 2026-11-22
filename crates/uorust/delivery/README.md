# Structural delivery preflight

`guard.py` reads `model/delivery-policy.json`, a complete-registry work plan,
exact source/tool/MIR/SDK/verdict bindings and retained campaign receipts. It
rejects individual function or operation repair queues, partial structural
scope, unbound authority bytes and unchanged failed work. Executable changes
to the manual semantic registry are rejected against the pinned implementation
baseline; test-vector and explanatory-only changes do not count as semantics. Intact verified
receipts are reusable; report and artifact mutations refuse reuse.

The caller must compute bindings from the actual inputs and run the gate before
proof work. After actual SDK acceptance, `record` preserves an immutable report
and the artifact hashes. Completion additionally requires every function, the
complete release gate and source-bound adoption. The guard does not create SDK
proofs or supply missing compiler semantics.

Run `python3 -I crates/uorust/delivery/test_guard.py`. The UE-62 engine regression
executes the same positive and negative cases in the repository acceptance gate.
A CLI caller supplies `--policy`, `--plan`, `--binding`, and `--history`; malformed
plans and failed bindings exit with a typed DG diagnostic before work begins.

This follows the existing certified Prism Factory identity/dependency runtime
and Verdant's model provenance, dependency lightcones and exact-input transition
reuse. The consumer campaign installs this preflight at its entry point; its
workspace instructions also prohibit bypassing it or resuming a manual leaf queue.

For proof-stage reuse, run the actual SDK build and pass its unmodified JSON to
`sdk_receipt`, with the SDK pin digest, verified history and acceptance tree.
The build, source, semantic and module identities must match an original real
verification. The history's original binding must hash to its own key and bind
the same SDK; its report and artifacts must remain intact. A cached proof bundle
must be present. Otherwise run the actual verifier. Always retain the original
receipt provenance and run the actual SDK project check. A successful build is
never itself a proof. New history rows preserve their input binding explicitly.

### Native provider selection (UE-134)

`app/src/ProviderDomain.lex.tex` defines a node as an ordered list of compiler
bodies. Each body requires every native identity it calls. An empty body
dependency list is viable. A missing native identity has no provider. Starting
with all candidate nodes and removing nodes with no viable body gives the
greatest closed set, including self-contained recursive components. After at
most as many strict removal rounds as there are nodes, the first viable body
of each surviving node is determined.

The projector indexes the reverse dependencies. Each provider is invalidated
once, each lost node is propagated once, and each incidence is visited at most
twice. With ordered maps the bound is O((V + P + E) log(2 + V + N)) key
comparisons and O(V + P + E) auxiliary space, for V candidate nodes, N native
identities, P providers and E call incidences. Key comparison cost depends on
symbol length. This bound covers the provider decision after lowering.

A full paired MIR trial records the relation and choices in `mir-candidates.toml`.
Inside the pinned SDK run
`python3 scripts/mir/check-provider-domain.py mir-candidates.toml --receipt agreement.json`.
The checker interns identities within independent components and checks every
component against the same executable Prism model. Changing a selected fallback
to a primary that calls a missing native identity produced LLV7002. The restored
fixture passed. The unindexed implementation visited dependencies 65,792 times
on the 256-edge rejection chain and failed the bounded-work test. The two
`provider_domain` library tests check the indexed implementation against the
work bound and the union of all closed subsets on 6,561 small input graphs.
Body lowering, recursive program termination and SDK proof search have separate
obligations.

### Nominal results of literal module dependencies (UE-135)

A source-bound compiler body in a literal path module can supply a result
whose type is declared alongside the body. UORust reads a nonempty enum of
unconditional, unit variants with implicit discriminants in declaration order.
Its qualified Rust path, target crate and module source digest identify the
model type. The existing enum kernels construct and inspect its values.

The regression uses two modules which both return `State` and declare the
same variants in opposite orders. The original projector stopped at
`mir::Ty: left::State`. The SDK checks the registered wrappers and compares
their two results for each Boolean input with Rust execution. Substituting
a different result is the negative control. Conditional variants, data
variants and explicit discriminants remain outside this import.
