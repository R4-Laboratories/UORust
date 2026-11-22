"""Check a full UORust trial's native provider choices with the Prism model.

Run inside the pinned SDK. Independent components can share an identical check
after renumbering. The input digest still binds every original name and edge.
"""
import argparse
import hashlib
import json
import re
import shutil
import subprocess
import tempfile
import tomllib
from collections import Counter
from pathlib import Path


def components(rows):
    neighbors = {name: set() for name in rows}
    for name, row in rows.items():
        for needs in row['needs']:
            for dependency in needs:
                if dependency in rows:
                    neighbors[name].add(dependency)
                    neighbors[dependency].add(name)
    unseen = set(rows)
    for name in rows:
        if name not in unseen:
            continue
        unseen.remove(name)
        pending = [name]
        group = []
        while pending:
            current = pending.pop()
            group.append(current)
            for neighbor in neighbors[current]:
                if neighbor in unseen:
                    unseen.remove(neighbor)
                    pending.append(neighbor)
        yield sorted(group)


def question(group, rows):
    names = {name: index for index, name in enumerate(group)}
    needs = []
    choices = []
    for name in group:
        row = rows[name]
        needs.append(tuple(tuple(names.setdefault(dep, len(names)) for dep in provider)
                           for provider in row['needs']))
        choices.append(row['selected'] + 1 if 'selected' in row else 0)
    return tuple(needs), tuple(choices)


def lex_list(items, element):
    # Bound the depth of generated terms independently of the input graph.
    if len(items) > 16:
        mid = len(items) // 2
        return f'(prim append {lex_list(items[:mid], element)} {lex_list(items[mid:], element)} : (List {element}))'
    result = f'(nil {element})'
    for item in reversed(items):
        result = f'(cons {item} {result})'
    return result


def theorem(index, needs, choices):
    nodes = []
    for owner, alternatives in enumerate(needs):
        providers = [lex_list(list(map(str, deps)), 'Nat') for deps in alternatives]
        nodes.append('(record ProviderDomain::Node {identity := ' + str(owner)
                     + ', providers := ' + lex_list(providers, '(List Nat)') + '})')
    graph = lex_list(nodes, 'ProviderDomain::Node')
    expected = lex_list(list(map(str, choices)), 'Nat')
    return (f'theorem{{name: selection{index}, parameters: [], statement: '
            f'((ProviderDomain::accepts {graph} {expected}) = true), proof: decide{{}}, axioms: []}}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('candidates', type=Path)
    parser.add_argument('--receipt', type=Path, required=True)
    args = parser.parse_args()
    data = args.candidates.read_bytes()
    register = tomllib.loads(data.decode())
    if register.get('spec') != 'uorust/mir-candidates/1' or not register.get('provider'):
        raise ValueError('expected a full paired compiler trial carrying its provider graph')
    rows = {}
    for row in register['provider']:
        name = row['name']
        if (not isinstance(name, str) or name in rows or not isinstance(row['needs'], list)
            or any(not isinstance(p, list) or any(not isinstance(d, str) for d in p) for p in row['needs'])
            or ('selected' in row and (type(row['selected']) is not int or not 0 <= row['selected'] < len(row['needs'])))):
            raise ValueError('invalid or ambiguous provider row')
        rows[name] = row
    questions = Counter(question(group, rows) for group in components(rows))
    app = Path(__file__).resolve().parents[2] / 'app'
    model = app / 'src/ProviderDomain.lex.tex'
    with tempfile.TemporaryDirectory(prefix='provider-domain-') as temp:
        project = Path(temp)
        for file in ('lexlean.toml', 'lexlean.lock', 'lean-toolchain', 'lakefile.toml', 'lake-manifest.json'):
            shutil.copyfile(app / file, project / file)
        shutil.copytree(app / 'language', project / 'language')
        # Use the actual application project and its lock, including its entrypoints.
        shutil.copytree(app / 'src', project / 'src')
        source = project / 'src/ProviderAgreement.lex.tex'
        lines = [r'\begin{lexlean}{ProviderAgreement}', r'\useglossary{lexlean.std.nat@1.2.0}',
                 r'\importmodule{ProviderDomain}', r'\title{Natural number addition}', r'\begin{semanticmodule}']
        lines.extend(theorem(i, needs, choices) for i, (needs, choices) in enumerate(questions))
        lines.extend([r'\end{semanticmodule}', r'\end{lexlean}'])
        source.write_text('\n'.join(lines) + '\n')
        result = subprocess.run(['lexlean', 'verify', 'src/ProviderAgreement.lex.tex'], cwd=project,
                                stdout=subprocess.PIPE, text=True, check=True)
        attestation = re.search(r'\battestation ([0-9a-f]{64})\b', result.stdout)
        if attestation is None:
            raise ValueError('SDK returned no verification attestation')
        receipt = dict(spec='uorust/provider-domain-agreement/1',
                       register_sha256=hashlib.sha256(data).hexdigest(),
                       model_sha256=hashlib.sha256(model.read_bytes()).hexdigest(),
                       checks_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
                       attestation=attestation[1], nodes=len(rows),
                       providers=sum(len(row['needs']) for row in rows.values()),
                       native_edges=sum(len(p) for row in rows.values() for p in row['needs']),
                       selected=sum('selected' in row for row in rows.values()),
                       components=questions.total(), distinct_checks=len(questions))
    # A consumer must match the register and model digests before reusing this receipt.
    with tempfile.NamedTemporaryFile(dir=args.receipt.parent, delete=False, mode='w') as output:
        json.dump(receipt, output, indent=2)
        output.write('\n')
    Path(output.name).replace(args.receipt)
    print(json.dumps(receipt))


if __name__ == '__main__':
    main()
