"""OUT_DIR evidence is source-bound, held, bounded and path-free."""
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import windows_cargo_linker_layout as layout


class Layout(unittest.TestCase):
    def test_actual_held_layout_and_source_mismatch(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); fixture = root / 'fixture'; fixture.mkdir()
            build, target = root / 'build', root / 'target'
            out = build / 'native-triple/release/build/native_archive_observation-123/out'
            out.mkdir(parents=True); target.mkdir()
            for name in ('generated_probe.lib', 'libgenerated_probe.a', 'helper.o'):
                (out / name).write_bytes(b'x')
            row = dict(reason='build-script-executed', package_id='path+' + fixture.as_uri() + '#native_archive_observation@0.0.0',
                       out_dir=str(out), linked_libs=['static=generated_probe'], linked_paths=['native=' + str(out)])
            raw = (json.dumps(row) + '\n').encode()
            result = layout.paired(raw, raw, fixture, build, target, 'native-triple')
            self.assertEqual(result['sameDirectory'], 'yes')
            self.assertEqual(result['build']['layout'], 'build-full')
            self.assertEqual((result['build']['lib'], result['build']['archive'], result['build']['objectO'], result['build']['objectObj']),
                             ('one', 'one', 'one', 'zero'))
            self.assertEqual((result['build']['libExpected'], result['build']['libOther'], result['build']['pathExact'],
                              result['build']['pathNormalized'], result['build']['pathOther']), ('one', 'zero', 'one', 'zero', 'zero'))
            self.assertNotIn(str(root), json.dumps(result))
            row['package_id'] = 'path+file:///other#native_archive_observation@0.0.0'
            rejected, _ = layout.project((json.dumps(row)+'\n').encode(), fixture, build, target, 'native-triple')
            self.assertEqual(rejected['package'], 'mismatch')
            self.assertEqual(rejected['layout'], 'unavailable')

    def test_ambiguous_outside_and_short_layout(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); fixture = root / 'fixture'; fixture.mkdir()
            build, target = root / 'build', root / 'target'; build.mkdir(); target.mkdir()
            out = build / 'release/build/native_archive_observation-123/out'; out.mkdir(parents=True)
            row = dict(reason='build-script-executed', package_id='path+' + fixture.as_uri() + '#native_archive_observation@0.0.0',
                       out_dir=str(out), linked_libs=['static=generated_probe'], linked_paths=['native=' + str(out)])
            raw = (json.dumps(row)+'\n').encode()
            self.assertEqual(layout.project(raw, fixture, build, target, 'native-triple')[0]['layout'], 'build-short')
            self.assertEqual(layout.project(raw + raw, fixture, build, target, 'native-triple')[0]['rows'], 'multiple')
            outside = root / 'foreign'; outside.mkdir()
            row.update(out_dir=str(outside), linked_paths=['native=' + str(outside)])
            result, path = layout.project((json.dumps(row)+'\n').encode(), fixture, build, target, 'native-triple')
            self.assertEqual(result['layout'], 'outside-owned'); self.assertIsNone(path)
            self.assertEqual(result['lib'], 'unavailable')

    def test_unheld_or_unbound_path_is_never_scanned(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); fixture = root / 'fixture'; fixture.mkdir()
            build, target = root / 'build', root / 'target'; build.mkdir(); target.mkdir()
            out = build / 'release/build/native_archive_observation-123/out'; out.mkdir(parents=True)
            row = dict(reason='build-script-executed', package_id='path+' + fixture.as_uri() + '#native_archive_observation@0.0.0',
                       out_dir=str(out), linked_libs=['static=generated_probe'], linked_paths=['native=' + str(out)])
            raw = (json.dumps(row)+'\n').encode()
            with patch.object(layout, 'hold_directory_chain', side_effect=ValueError('private')), patch.object(layout.os, 'scandir') as scan:
                result, path = layout.project(raw, fixture, build, target, 'native-triple')
                self.assertEqual(result['layout'], 'unavailable'); self.assertIsNone(path)
                scan.assert_not_called()
            row['linked_paths'] = ['native=other']
            result, path = layout.project((json.dumps(row)+'\n').encode(), fixture, build, target, 'native-triple')
            self.assertEqual(result['links'], 'mismatch'); self.assertIsNotNone(path)
            self.assertEqual((result['pathExact'], result['pathNormalized'], result['pathOther']), ('zero', 'zero', 'one'))
            row['package_id'] = 'path+file:///other#native_archive_observation@0.0.0'
            with patch.object(layout.os, 'scandir') as scan:
                result, path = layout.project((json.dumps(row)+'\n').encode(), fixture, build, target, 'native-triple')
                self.assertEqual(result['package'], 'mismatch'); self.assertIsNone(path)
                scan.assert_not_called()
            duplicate = b'{"reason":"x","reason":"y"}\n'
            self.assertEqual(layout.project(duplicate, fixture, build, target, 'native-triple')[0]['rows'], 'unavailable')

    def test_extra_library_and_normalized_path_are_separate(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); fixture = root / 'fixture'; fixture.mkdir()
            build, target = root / 'build', root / 'target'; build.mkdir(); target.mkdir()
            out = build / 'release/build/native_archive_observation-123/out'; out.mkdir(parents=True)
            raw = str(out)
            normalized = raw.replace('\\', '/') if '\\' in raw else raw.replace('/', '\\')
            self.assertNotEqual(normalized, raw)
            row = dict(reason='build-script-executed', package_id='path+' + fixture.as_uri() + '#native_archive_observation@0.0.0',
                       out_dir=str(out), linked_libs=['static=generated_probe', 'extra'],
                       linked_paths=['native=' + normalized, 'native=elsewhere'])
            result, path = layout.project((json.dumps(row)+'\n').encode(), fixture, build, target, 'native-triple')
            self.assertEqual(result['links'], 'mismatch'); self.assertIsNotNone(path)
            self.assertEqual((result['libExpected'], result['libOther']), ('one', 'one'))
            self.assertEqual((result['pathExact'], result['pathNormalized'], result['pathOther']), ('zero', 'one', 'one'))

    def test_bound_output_requires_unique_same_owned_package_and_link(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp); fixture = root / 'fixture'; fixture.mkdir()
            build = root / 'build'; build.mkdir()
            out = build / 'distinct' / 'nested' / 'out'; out.mkdir(parents=True)
            row = dict(reason='build-script-executed', package_id='path+' + fixture.as_uri() + '#native_archive_observation@0.0.0',
                       out_dir=str(out), linked_libs=['static=generated_probe'],
                       linked_paths=['native=' + str(out), 'native=' + str(root / 'extra')])
            raw = lambda item: (json.dumps(item) + '\n').encode()
            self.assertEqual(layout.bound_output(raw(row), raw(row), fixture, build), out)
            for key, value in (
                ('package_id', 'path+file:///other#native_archive_observation@0.0.0'),
                ('out_dir', str(root / 'outside' / 'out')),
                ('out_dir', str(build / '..' / 'out')),
                ('linked_libs', ['static=other']),
                ('linked_paths', ['native=' + str(root / 'extra')]),
                ('linked_paths', ['native=' + str(out), 'native=' + str(out)]),
                ('linked_paths', ['native=' + str(out), 'private']),
            ):
                changed = dict(row, **{key: value})
                with self.assertRaises(ValueError): layout.bound_output(raw(changed), raw(changed), fixture, build)
            with self.assertRaises(ValueError): layout.bound_output(raw(row) + raw(row), raw(row), fixture, build)
            other = dict(row, out_dir=str(build / 'other' / 'out'), linked_paths=['native=' + str(build / 'other' / 'out')])
            with self.assertRaises(ValueError): layout.bound_output(raw(row), raw(other), fixture, build)


if __name__ == '__main__': unittest.main()
