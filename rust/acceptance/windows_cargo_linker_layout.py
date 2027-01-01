"""Project generated Cargo OUT_DIR layout without exporting paths or names."""
from contextlib import ExitStack
import json
import ntpath
import os
from pathlib import Path

from windows_cargo_linker_messages import MAX, unique
from windows_signed_cargo_identity import hold_directory_chain

CARDINALITY = {'zero', 'one', 'multiple', 'unavailable'}
LAYOUTS = {'build-full', 'build-short', 'build-other', 'target-full', 'target-short',
           'target-other', 'outside-owned', 'unavailable'}


def cardinality(value):
    return 'zero' if value == 0 else 'one' if value == 1 else 'multiple'


def location(path, build, target, triple):
    if not path.is_absolute() or '..' in path.parts: return 'outside-owned'
    for label, root in (('build', build), ('target', target)):
        try: parts = path.relative_to(root).parts
        except ValueError: continue
        folded = tuple(part.casefold() for part in parts)
        def matches(values):
            return (len(values) == 4 and values[0:2] == ('release', 'build')
                    and values[2].startswith('native_archive_observation-') and values[3] == 'out')
        if len(folded) == 5 and folded[0] == triple.casefold() and matches(folded[1:]): return label + '-full'
        if matches(folded): return label + '-short'
        return label + '-other'
    return 'outside-owned'


def project(raw, fixture, build, target, triple):
    result = dict(rows='unavailable', package='unavailable', links='unavailable', layout='unavailable',
                  libExpected='unavailable', libOther='unavailable', pathExact='unavailable',
                  pathNormalized='unavailable', pathOther='unavailable',
                  lib='unavailable', archive='unavailable', objectO='unavailable', objectObj='unavailable')
    if type(raw) is not bytes or len(raw) > MAX: return result, None
    try:
        rows = []
        for line in raw.splitlines():
            row = json.loads(line, object_pairs_hook=unique)
            if type(row) is not dict: raise ValueError('layout unavailable')
            package = row.get('package_id')
            if (row.get('reason') == 'build-script-executed' and type(package) is str
                    and package.endswith('#native_archive_observation@0.0.0')):
                rows.append(row)
        result['rows'] = cardinality(len(rows))
        if len(rows) != 1: return result, None
        row = rows[0]
        exact_id = 'path+' + fixture.as_uri() + '#native_archive_observation@0.0.0'
        result['package'] = 'matched' if row['package_id'] == exact_id else 'mismatch'
        raw_path = row.get('out_dir')
        if type(raw_path) is not str or not raw_path: return result, None
        libraries, paths = row.get('linked_libs'), row.get('linked_paths')
        if (type(libraries) is list and len(libraries) <= 64
                and all(type(value) is str and len(value) <= 4096 for value in libraries)):
            found = sum(value == 'static=generated_probe' for value in libraries)
            result['libExpected'] = cardinality(found)
            result['libOther'] = cardinality(len(libraries) - found)
        if (type(paths) is list and len(paths) <= 64
                and all(type(value) is str and len(value) <= 4096 for value in paths)):
            exact = normalized = 0
            expected = 'native=' + raw_path
            expected_path = ntpath.normcase(ntpath.normpath(raw_path))
            for value in paths:
                if value == expected:
                    exact += 1
                elif value.startswith('native=') and ntpath.normcase(ntpath.normpath(value[7:])) == expected_path:
                    normalized += 1
            result['pathExact'] = cardinality(exact)
            result['pathNormalized'] = cardinality(normalized)
            result['pathOther'] = cardinality(len(paths) - exact - normalized)
        links = libraries == ['static=generated_probe'] and paths == ['native=' + raw_path]
        result['links'] = 'matched' if links else 'mismatch'
        if result['package'] != 'matched': return result, None
        path = Path(raw_path)
        result['layout'] = location(path, build, target, triple)
        if result['layout'] in {'outside-owned', 'unavailable'}: return result, None
        with ExitStack() as stack:
            _, chain = hold_directory_chain(stack, path)
            entries = []
            with os.scandir(path) as directory:
                for entry in directory:
                    entries.append(entry.name.casefold())
                    if len(entries) > 512: raise ValueError('layout unavailable')
            result['lib'] = cardinality(sum(name == 'generated_probe.lib' for name in entries))
            result['archive'] = cardinality(sum(name == 'libgenerated_probe.a' for name in entries))
            result['objectO'] = cardinality(sum(name.endswith('.o') for name in entries))
            result['objectObj'] = cardinality(sum(name.endswith('.obj') for name in entries))
            for item in chain: item.verify()
        return result, os.path.normcase(os.path.normpath(raw_path))
    except (OSError, ValueError, TypeError, KeyError):
        return dict(rows='unavailable', package='unavailable', links='unavailable', layout='unavailable',
                    libExpected='unavailable', libOther='unavailable', pathExact='unavailable',
                    pathNormalized='unavailable', pathOther='unavailable',
                    lib='unavailable', archive='unavailable', objectO='unavailable', objectObj='unavailable'), None


def paired(check, build, fixture, build_root, target_root, triple):
    first, first_path = project(check, fixture, build_root, target_root, triple)
    second, second_path = project(build, fixture, build_root, target_root, triple)
    same = 'unavailable' if first_path is None or second_path is None else 'yes' if first_path == second_path else 'no'
    return dict(check=first, build=second, sameDirectory=same)


def bound_output(check, build, fixture, build_root):
    """Resolve only the generated package's identical, explicitly linked OUT_DIR."""
    outputs = []
    expected_id = 'path+' + fixture.as_uri() + '#native_archive_observation@0.0.0'
    for raw in (check, build):
        if type(raw) is not bytes or len(raw) > MAX: raise ValueError('generated output unavailable')
        rows = []
        for line in raw.splitlines():
            row = json.loads(line, object_pairs_hook=unique)
            if type(row) is not dict: raise ValueError('generated output unavailable')
            package = row.get('package_id')
            if (row.get('reason') == 'build-script-executed' and type(package) is str
                    and package.endswith('#native_archive_observation@0.0.0')):
                rows.append(row)
        if len(rows) != 1 or rows[0]['package_id'] != expected_id: raise ValueError('generated output unavailable')
        row = rows[0]; raw_path = row.get('out_dir'); paths = row.get('linked_paths')
        if (type(raw_path) is not str or not raw_path or len(raw_path) > 4096
                or row.get('linked_libs') != ['static=generated_probe'] or type(paths) is not list
                or len(paths) > 64 or not all(type(p) is str and p.startswith('native=') and 7 < len(p) <= 4096 for p in paths)
                or paths.count('native=' + raw_path) != 1):
            raise ValueError('generated output unavailable')
        normalized = ntpath.normcase(ntpath.normpath(raw_path))
        if sum(ntpath.normcase(ntpath.normpath(p[7:])) == normalized for p in paths) != 1:
            raise ValueError('generated output unavailable')
        output = Path(raw_path)
        if not output.is_absolute() or '..' in output.parts or output.name.casefold() != 'out':
            raise ValueError('generated output unavailable')
        try: relative = output.relative_to(build_root)
        except ValueError: raise ValueError('generated output unavailable') from None
        if not relative.parts: raise ValueError('generated output unavailable')
        outputs.append(output)
    if outputs[0] != outputs[1]: raise ValueError('generated output unavailable')
    return outputs[0]
