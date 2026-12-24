# SPDX-License-Identifier: MPL-2.0
"""Offline tests for candidate staging and immutable compatibility admission."""
import copy
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import types
import unittest
from unittest.mock import patch

import candidate
import check_frozen
import check_inventory


MANIFEST = '[package]\nname = "runyte"\nversion = "0.2.4"\n\n[dependencies]\nother = "0.2.4"\n'
LOCK = 'version = 4\n\n[[package]]\nname = "other"\nversion = "0.2.4"\n\n[[package]]\nname = "runyte"\nversion = "0.2.4"\ndependencies = ["other"]\n'


class HostVersionTests(unittest.TestCase):
    def test_legacy_and_edition_version_output(self):
        for suffix in ('', ' (terminal edition)', ' (desktop edition)'):
            result = types.SimpleNamespace(stdout='runyte 0.4.0' + suffix + '\n')
            with self.subTest(suffix=suffix), patch.object(check_frozen.subprocess, 'run', return_value=result):
                self.assertEqual(check_frozen.host_version(Path('/unused/editor')), '0.4.0')
        for text in ('another 0.4.0', 'runyte 0.4.0 (unknown edition)', 'runyte 0.4.0 extra'):
            with self.subTest(text=text), patch.object(check_frozen.subprocess, 'run', return_value=types.SimpleNamespace(stdout=text)):
                with self.assertRaises(ValueError):
                    check_frozen.host_version(Path('/unused/editor'))


class CandidateTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='runyte-candidate-test-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.source = self.root / 'source'
        self.source.mkdir()
        (self.source / 'Cargo.toml').write_text(MANIFEST)
        (self.source / 'Cargo.lock').write_text(LOCK)
        (self.source / '.gitignore').write_text('target/\n.runyte/\nignored\n')
        subprocess.run(['git', 'init', '-q', str(self.source)], check=True)
        subprocess.run(['git', '-C', str(self.source), 'add', '.'], check=True)
        self.calls = []

    def cargo(self, command, **kwargs):
        if command[0] == 'git':
            return subprocess.run(command, **kwargs)
        self.calls.append(command)
        self.assertEqual(command, ['cargo', 'check', '--lib'])
        staged = kwargs['cwd']
        old = candidate.package_version((self.source / 'Cargo.toml').read_text())
        new = candidate.package_version((staged / 'Cargo.toml').read_text())
        (staged / 'Cargo.lock').write_text(candidate.replace_lock_version((self.source / 'Cargo.lock').read_text(), old, new))
        return types.SimpleNamespace(returncode=0)

    def test_bootstrap_copies_untracked_source_and_preserves_checkout_and_modes(self):
        (self.source / 'new.rs').write_text('new source')
        executable = self.source / 'fixture'
        executable.write_text('checked-in stand-in fixture')
        executable.chmod(0o755)
        (self.source / 'fixture-link').symlink_to('fixture')
        for name in ('target', '.runyte', '__pycache__'):
            (self.source / name).mkdir()
            (self.source / name / 'private').write_text('not source')
        (self.source / 'ignored').write_text('not source')
        result = candidate.prepare(self.source, self.root / 'candidate', self.cargo)
        staged = Path(result['source'])
        self.assertEqual(result['host_version'], '0.3.0')
        self.assertEqual(result['mode'], 'bootstrap-candidate')
        self.assertEqual((staged / 'new.rs').read_text(), 'new source')
        self.assertTrue((staged / 'fixture-link').is_symlink())
        self.assertEqual((staged / 'fixture').stat().st_mode & 0o777, 0o755)
        for name in ('.git', 'target', '.runyte', '__pycache__', 'ignored'):
            self.assertFalse((staged / name).exists(), name)
        self.assertEqual((self.source / 'Cargo.toml').read_text(), MANIFEST)
        self.assertEqual((self.source / 'Cargo.lock').read_text(), LOCK)
        self.assertEqual(len(self.calls), 1)

    def test_stable_and_prerelease_builds_use_the_exact_source_without_rewriting(self):
        for version in ('0.3.0', '0.3.1', '0.4.0', '1.0.0', '0.3.0-rc.1'):
            manifest = candidate.replace_package_version(MANIFEST, version)
            (self.source / 'Cargo.toml').write_text(manifest)
            result = candidate.prepare(self.source, self.root / 'unused', self.cargo)
            self.assertEqual(result['source'], str(self.source.resolve()))
            self.assertEqual(result['host_version'], version)
            self.assertEqual(result['mode'], 'exact')
            self.assertFalse((self.root / 'unused').exists())
            self.assertEqual((self.source / 'Cargo.toml').read_text(), manifest)
        self.assertEqual(self.calls, [])

    def test_next_minor_candidate_stages_only_until_the_release_bump(self):
        manifest = candidate.replace_package_version(MANIFEST, '0.4.5')
        lock = candidate.replace_lock_version(LOCK, '0.2.4', '0.4.5')
        (self.source / 'Cargo.toml').write_text(manifest)
        (self.source / 'Cargo.lock').write_text(lock)
        result = candidate.prepare(self.source, self.root / 'candidate', self.cargo, '0.5.0')
        self.assertEqual(result['host_version'], '0.5.0')
        self.assertEqual(result['mode'], 'bootstrap-candidate')
        self.assertEqual(candidate.package_version((Path(result['source']) / 'Cargo.toml').read_text()), '0.5.0')
        self.assertEqual((self.source / 'Cargo.toml').read_text(), manifest)
        self.assertEqual((self.source / 'Cargo.lock').read_text(), lock)
        (self.source / 'Cargo.toml').write_text(candidate.replace_package_version(manifest, '0.5.0'))
        exact = candidate.prepare(self.source, self.root / 'unused', self.cargo, '0.5.0')
        self.assertEqual(exact['mode'], 'exact')
        self.assertEqual(exact['source'], str(self.source.resolve()))
        self.assertFalse((self.root / 'unused').exists())

    def test_candidate_version_must_be_final_and_complete(self):
        for version in ('0.4', '0.4.0-rc.1', '0.4.0+build', 'not-a-version'):
            with self.subTest(version=version), self.assertRaises(ValueError):
                candidate.prepare(self.source, self.root / 'candidate', self.cargo, version)

    def test_dependency_drift_fails_and_removes_only_the_owned_staging_directory(self):
        def drift(command, **kwargs):
            result = self.cargo(command, **kwargs)
            if command[0] == 'cargo':
                path = kwargs['cwd'] / 'Cargo.lock'
                path.write_text(path.read_text().replace('name = "other"', 'name = "changed"'))
            return result
        destination = self.root / 'candidate'
        with self.assertRaisesRegex(ValueError, 'changed dependencies'):
            candidate.prepare(self.source, destination, drift)
        self.assertFalse(destination.exists())
        self.assertEqual((self.source / 'Cargo.lock').read_text(), LOCK)

    def test_destination_inside_source_and_escaping_symlinks_are_refused(self):
        with self.assertRaises(ValueError):
            candidate.prepare(self.source, self.source / 'candidate', self.cargo)
        (self.source / 'escape').symlink_to('../outside')
        with self.assertRaisesRegex(ValueError, 'symlink escapes'):
            candidate.prepare(self.source, self.root / 'candidate', self.cargo)
        self.assertFalse((self.root / 'candidate').exists())

    def test_only_root_package_version_changes_and_outputs_reject_line_breaks(self):
        self.assertIn('other = "0.2.4"', candidate.replace_package_version(MANIFEST, '0.3.0'))
        self.assertIn('name = "other"\nversion = "0.2.4"', candidate.replace_lock_version(LOCK, '0.2.4', '0.3.0'))
        with self.assertRaises(ValueError):
            candidate.write_outputs({'source': 'bad\ninjected=1'}, self.root / 'outputs')
        self.assertFalse((self.root / 'outputs').exists())


class InventoryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='runyte-inventory-test-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.path = self.root / 'inventory.json'
        # Synthetic offline identities belong only to unit fixtures.
        source = hashlib.sha1(b'offline-sdk-fixture').hexdigest()
        plugin = hashlib.sha1(b'offline-plugin-fixture').hexdigest()
        files = {}
        for role, name in (('sdk', 'application.py'), ('schema', 'runyte-1.schema.json'), ('fixtures', 'stable-fixtures.json')):
            data = ('offline ' + role).encode()
            (self.root / name).write_bytes(data)
            files[role] = {'path': name, 'sha256': hashlib.sha256(data).hexdigest()}
        profile = {'id': 'python-v1', 'repository': 'runyte/runyte', 'revision': source,
                   'release': 'unit-candidate', 'protocol': 'runyte-1', 'runyte': '>=0.3.0, <0.4.0', 'features': [], 'files': files}
        external = {**profile, 'id': 'ru-time-v1', 'repository': 'runyte/ru-time', 'revision': plugin,
                    'profile': 'python-v1', 'sdk_revision': source,
                    'files': {role: copy.deepcopy(files[role]) for role in ('sdk', 'schema')},
                    'native_tests': ['test_native.NativeTests.test_behavior']}
        self.inventory = {'version': 1, 'stable_floor': '0.3.0', 'profiles': [profile], 'plugins': [external]}

    def load(self, inventory=None):
        self.path.write_text(json.dumps(inventory if inventory is not None else self.inventory))
        return check_inventory.load_inventory(self.path)

    def test_complete_pins_and_matching_artifacts_are_accepted(self):
        loaded = self.load()
        check_inventory.verify_files(self.root, loaded['profiles'][0]['files'])
        self.assertEqual(loaded['plugins'][0]['sdk_revision'], loaded['profiles'][0]['revision'])

    def test_empty_bootstrap_missing_or_floating_pins_and_wrong_digests_fail(self):
        for mutate in (
            lambda value: value.update(profiles=[]),
            lambda value: value.update(plugins=[]),
            lambda value: value['plugins'][0].update(revision='main'),
            lambda value: value['profiles'][0].update(revision='0' * 40),
            lambda value: value['plugins'][0].pop('sdk_revision'),
            lambda value: value['plugins'][0]['files']['sdk'].update(sha256='a' * 64),
            lambda value: value['plugins'][0].update(native_tests=[]),
            lambda value: value['profiles'][0]['files']['sdk'].update(path='../application.py'),
        ):
            value = copy.deepcopy(self.inventory)
            mutate(value)
            with self.assertRaises(ValueError):
                self.load(value)
        self.load()
        (self.root / 'application.py').write_text('changed SDK')
        with self.assertRaisesRegex(ValueError, 'digest mismatch'):
            check_inventory.verify_files(self.root, self.inventory['profiles'][0]['files'])

    def test_duplicate_fields_and_unsafe_artifacts_are_refused(self):
        self.path.write_text('{"version":1,"version":1}')
        with self.assertRaisesRegex(ValueError, 'Duplicate inventory field'):
            check_inventory.load_inventory(self.path)
        sdk = self.root / 'application.py'
        sdk.unlink()
        sdk.symlink_to(self.root / 'runyte-1.schema.json')
        with self.assertRaisesRegex(ValueError, 'unsafe compatibility artifact'):
            check_inventory.verify_files(self.root, self.inventory['profiles'][0]['files'])

    def test_bad_checkout_identity_or_provenance_cannot_be_used_as_a_baseline(self):
        row = self.inventory['plugins'][0]
        with patch.object(check_inventory, 'git', return_value='wrong'):
            with self.assertRaisesRegex(ValueError, 'immutable revision'):
                check_inventory.verify_checkout(self.root, row)
        (self.root / 'VENDOR.md').write_text('Source: pending implementation')
        with patch.object(check_inventory, 'git', side_effect=[row['revision'], '']):
            with self.assertRaisesRegex(ValueError, 'VENDOR.md'):
                check_inventory.verify_checkout(self.root, row)

    def test_missing_and_skipped_native_tests_are_gate_failures(self):
        class Native(unittest.TestCase):
            @unittest.skip('missing native dependency')
            def test_required(self):
                pass
        case = Native('test_required')
        suite = unittest.TestSuite([case])
        with self.assertRaisesRegex(ValueError, 'missing'):
            check_frozen.require_native_tests(suite, ['test_native.NativeTests.test_absent'])
        check_frozen.require_native_tests(suite, [case.id()])
        result = unittest.TestResult()
        suite.run(result)
        with self.assertRaisesRegex(ValueError, 'skipped'):
            check_frozen.check_test_result(result, [case.id()])
        with self.assertRaises(ValueError):
            check_frozen.check_test_result(unittest.TestResult(), [])


class IsolationTests(unittest.TestCase):
    def test_fresh_runner_imports_no_current_sdk_before_external_discovery(self):
        import sys
        script = Path(check_frozen.__file__).resolve()
        subprocess.run([sys.executable, '-I', '-B', '-c',
                        'import runpy, sys; runpy.run_path(sys.argv[1], run_name="runner_import_review"); assert "application" not in sys.modules; assert "vendor.application" not in sys.modules',
                        str(script)], check=True, timeout=10)

    def test_loaded_sdk_must_have_the_pinned_vendor_origin(self):
        import sys
        with tempfile.TemporaryDirectory(prefix='runyte-sdk-origin-') as temporary:
            sdk = Path(temporary) / 'vendor' / 'application.py'
            good = types.SimpleNamespace(__file__=str(sdk))
            bad = types.SimpleNamespace(__file__=str(Path(temporary) / 'current' / 'application.py'))
            with patch.dict(sys.modules, {'application': good, 'vendor.application': good}):
                check_frozen.verify_loaded_sdk(sdk)
            with patch.dict(sys.modules, {'application': bad, 'vendor.application': good}):
                with self.assertRaisesRegex(ValueError, 'pinned vendored SDK'):
                    check_frozen.verify_loaded_sdk(sdk)

    def test_external_suite_is_launched_in_an_isolated_python_process(self):
        import os
        import sys
        previous_schema = os.environ.get('RU_TIME_VALIDATE_SCHEMA')
        with tempfile.TemporaryDirectory(prefix='runyte-process-isolation-') as temporary:
            checkout = Path(temporary)
            row = {'id': 'ru-time-v1', 'revision': 'review-fixture', 'sdk_revision': 'review-fixture',
                   'runyte': '>=0.3.0, <0.4.0', 'files': {'sdk': {'path': 'vendor/application.py'}},
                   'native_tests': ['test_native.NativeTests.test_required']}
            with patch.object(check_inventory, 'verify_checkout'), patch.object(check_frozen, 'host_version', return_value='0.3.0'), patch.object(check_frozen.subprocess, 'run') as execute:
                check_frozen.run_external(checkout, checkout / 'runyte', row, '0.3.0')
            command = execute.call_args.args[0]
            self.assertEqual(command[:3], [sys.executable, '-I', '-B'])
            self.assertEqual(command[4], '--external-suite')
            self.assertEqual(command[7], str(checkout / 'vendor/application.py'))
            self.assertTrue(execute.call_args.kwargs['check'])
            self.assertEqual(execute.call_args.kwargs['env']['RU_TIME_VALIDATE_SCHEMA'], '1')
            self.assertEqual(os.environ.get('RU_TIME_VALIDATE_SCHEMA'), previous_schema)

    def test_retained_ru_time_must_refuse_an_out_of_range_host_before_registration(self):
        for plugin, declared_range, host in (
                ('ru-time-v1', '>=0.3.0, <0.4.0', '0.4.0'),
                ('ru-time-v1', '>=0.3.0, <0.4.0', '0.5.0'),
                ('ru-time-v1-04', '>=0.4.0, <0.5.0', '0.5.0'),
                ('ru-time-v1', '>=0.3.0, <0.4.0', '0.6.0'),
                ('ru-time-v1-04', '>=0.4.0, <0.5.0', '0.6.0'),
                ('ru-time-v1-05', '>=0.4.0, <0.6.0', '0.6.0')):
            with self.subTest(plugin=plugin, host=host):
                self.assert_retained_rejection(plugin, declared_range, host)

    def assert_retained_rejection(self, plugin, declared_range, host):
        with tempfile.TemporaryDirectory(prefix='runyte-rejection-test-') as temporary:
            root = Path(temporary)
            fixture = root / 'fixtures.json'
            fixture.write_text(json.dumps([{'direction': 'host', 'message':
                                            {'type': 'hello', 'host_version': '0.3.0'}}]))
            row = {'id': plugin, 'repository': 'runyte/ru-time',
                   'revision': 'review-fixture', 'runyte': declared_range}
            profile = {'files': {'fixtures': {'path': fixture.name}}}
            refused = subprocess.CompletedProcess([], 1, '', 'host outside ' + declared_range)
            with patch.object(check_inventory, 'verify_checkout'), patch.object(check_frozen, 'host_version', return_value=host), patch.object(check_frozen.subprocess, 'run', return_value=refused) as execute:
                check_frozen.reject_old_ru_time(root, root / 'runyte', row, host, profile, root)
            self.assertEqual(json.loads(execute.call_args.kwargs['input'])['host_version'], host)
            self.assertEqual(execute.call_args.kwargs['env']['PYTHONDONTWRITEBYTECODE'], '1')
            for result in (subprocess.CompletedProcess([], 0, '', ''),
                           subprocess.CompletedProcess([], 1, '{"type":"register"}', refused.stderr),
                           subprocess.CompletedProcess([], 1, '', 'unrelated failure')):
                with self.subTest(result=result), patch.object(check_inventory, 'verify_checkout'), patch.object(check_frozen, 'host_version', return_value=host), patch.object(check_frozen.subprocess, 'run', return_value=result):
                    with self.assertRaisesRegex(ValueError, 'did not reject'):
                        check_frozen.reject_old_ru_time(root, root / 'runyte', row, host, profile, root)


    def test_rejection_only_inventory_cannot_certify_minor_hosts(self):
        import sys
        for host, retained in (
                ('0.5.0', ('ru-time-v1', 'ru-time-v1-04')),
                ('0.6.0', ('ru-time-v1', 'ru-time-v1-04', 'ru-time-v1-05'))):
            inventory = check_inventory.load_inventory()
            inventory['plugins'] = [row for row in inventory['plugins'] if row['id'] in retained]
            for plugin in retained:
                arguments = ['check_frozen.py', '--plugin', plugin, '--checkout', '/unused',
                             '--host-bin', '/unused/runyte', '--host-version', host,
                             '--probe-rejected-version', host]
                with self.subTest(plugin=plugin, host=host), patch.object(sys, 'argv', arguments), \
                        patch.object(check_inventory, 'load_inventory', return_value=inventory), \
                        patch.object(check_frozen, 'check_profiles'), \
                        patch.object(check_frozen, 'reject_old_ru_time') as reject:
                    with self.assertRaisesRegex(ValueError, 'No frozen plugin profile accepts host ' + host):
                        check_frozen.main()
                    reject.assert_not_called()

    def test_future_rejection_probe_requires_successful_native_acceptance(self):
        import sys
        arguments = ['check_frozen.py', '--plugin', 'ru-time-v1-04',
                     '--checkout', '/unused', '--host-bin', '/unused/runyte',
                     '--host-version', '0.4.5', '--probe-rejected-version', '0.5.0']
        for failure in (None, ValueError('native failure')):
            with self.subTest(failure=failure), patch.object(sys, 'argv', arguments), \
                    patch.object(check_frozen, 'check_profiles'), \
                    patch.object(check_frozen, 'run_external', side_effect=failure) as native, \
                    patch.object(check_frozen, 'reject_ru_time_hello') as probe:
                if failure:
                    with self.assertRaisesRegex(ValueError, 'native failure'):
                        check_frozen.main()
                    probe.assert_not_called()
                else:
                    check_frozen.main()
                    probe.assert_called_once()
                    self.assertEqual(probe.call_args.args[2], '0.5.0')
                native.assert_called_once()


class DiagnosticTests(unittest.TestCase):
    def test_incompatible_fixture_is_a_failure_without_logging_its_document(self):
        class Decoder:
            def iter_errors(self, message):
                yield types.SimpleNamespace(validator='enum', instance=message)
        with self.assertRaises(ValueError) as error:
            check_frozen.validate_frame(Decoder(), {'text': 'document-canary' * 1000}, 'python-v1', 'current-host', 4)
        self.assertEqual(str(error.exception), 'python-v1: incompatible current-host fixture 4 (enum)')
        self.assertNotIn('document-canary', str(error.exception))


if __name__ == '__main__':
    unittest.main(verbosity=2)
