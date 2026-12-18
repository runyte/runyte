# SPDX-License-Identifier: MPL-2.0
"""Guard event routing, release identity and merge-gate coverage."""
from pathlib import Path
import unittest

import yaml

ROOT = Path(__file__).resolve().parents[2]


def read(path):
    return yaml.load((ROOT / path).read_text(), Loader=yaml.BaseLoader)


class WorkflowPolicyTests(unittest.TestCase):
    def setUp(self):
        self.ci = read('.github/workflows/ci.yml')
        self.desktop = read('.github/workflows/native-window.yml')
        self.dev = read('.github/workflows/development.yml')

    def test_full_pr_and_exact_main_push_gates(self):
        for workflow in (self.ci, self.desktop):
            self.assertIn('main', workflow['on']['push']['branches'])
            self.assertEqual(set(workflow['on']['pull_request']['branches']),
                             {'main', 'dev', 'exp'})
            for branch in ('dev', 'exp'):
                self.assertNotIn(branch, workflow['on']['push']['branches'])
            self.assertTrue(workflow['on']['schedule'])
            source = workflow['jobs']['source']
            self.assertEqual(source['steps'][0]['with']['ref'],
                             "${{ github.event_name == 'schedule' && 'dev' || github.sha }}")
            self.assertIn('git rev-parse HEAD', source['steps'][-1]['run'])
            self.assertIn("'nightly-dev'", workflow['concurrency']['group'])
            for name, job in workflow['jobs'].items():
                if 'if' in job:
                    self.assertEqual(job['if'], '${{ !cancelled() }}', name)
                if name == 'source':
                    continue
                self.assertIn('source', job['needs'])
                checkouts = [s for s in job['steps']
                             if s.get('uses', '').startswith('actions/checkout@')
                             and 'repository' not in s.get('with', {})
                             and s.get('with', {}).get('path') != '.ci-tools']
                self.assertEqual(len(checkouts), 1, name)
                self.assertEqual(checkouts[0]['with']['ref'],
                                 "${{ needs.source.outputs.sha || '0000000000000000000000000000000000000000' }}")

    def test_slim_pushes_have_real_tests_and_distinct_names(self):
        self.assertEqual(set(self.dev['on']['push']['branches']), {'dev', 'exp'})
        self.assertEqual(len(self.dev['jobs']), 1)
        job = self.dev['jobs']['test']
        self.assertNotIn('strategy', job)
        self.assertEqual(job['runs-on'], 'ubuntu-latest')
        self.assertTrue(job['name'].startswith('Development tests'))
        commands = {s.get('run'): s for s in job['steps'] if 'run' in s}
        for command in ('cargo fmt --check',
                        'cargo clippy --all-targets --locked -- -D warnings',
                        'cargo test --locked'):
            self.assertNotIn('if', commands[command])

    def test_required_names_run_canonical_coverage_without_exclusions(self):
        self.assertEqual(self.ci['jobs']['gates']['name'],
                         "${{ github.event_name == 'schedule' && 'Nightly ' || '' }}Gates (ubuntu-latest)")
        self.assertEqual(self.ci['jobs']['macos']['name'],
                         "${{ github.event_name == 'schedule' && 'Nightly ' || '' }}Tests (macos-latest)")
        for job in ('gates', 'macos'):
            steps = self.ci['jobs'][job]['steps']
            measurement = [s for s in steps if s.get('uses') == './.ci-tools/.github/actions/core-coverage']
            self.assertEqual(len(measurement), 1)
            self.assertNotIn('if', measurement[0])
            self.assertNotIn('continue-on-error', measurement[0])
        action = read('.github/actions/core-coverage/action.yml')
        commands = [s.get('run', '') for s in action['runs']['steps']]
        self.assertIn('cargo llvm-cov --locked --package runyte --no-report', commands)
        self.assertIn('cargo llvm-cov report --fail-under-lines 90', commands)
        self.assertFalse(any('--ignore-filename-regex' in c for c in commands))
        self.assertTrue(all('if' not in s and 'continue-on-error' not in s
                            for s in action['runs']['steps']))

    def test_stress_and_native_resource_envelopes_remain(self):
        stress = self.ci['jobs']['lifecycle-stress']
        commands = '\n'.join(s.get('run', '') for s in stress['steps'])
        self.assertIn('for attempt in {1..10}', commands)
        for suite in ('local_protocol', 'diagnostic_log', 'persistent_host', 'workspace_bulk'):
            self.assertIn('cargo test --locked --test ' + suite, commands)
        self.assertEqual(stress['strategy']['matrix']['os'], ['ubuntu-latest', 'macos-latest'])
        # Tests run with one Cargo job and two test threads. Only Clippy and
        # steps that compile without running anything may build with four.
        raised = {'windows': ['Lint', 'Compile native tests', 'Compile native examples'],
                  'windows-unit': ['Compile native unit tests']}
        for name, expected in raised.items():
            job = self.ci['jobs'][name]
            self.assertEqual(job['env']['CARGO_BUILD_JOBS'], '1', name)
            self.assertEqual(job['env']['RUST_TEST_THREADS'], '2', name)
            for profile in ('CARGO_PROFILE_DEV_DEBUG', 'CARGO_PROFILE_TEST_DEBUG'):
                self.assertEqual(job['env'][profile], 'line-tables-only', name)
            steps = []
            for step in job['steps']:
                env = step.get('env', {})
                self.assertNotIn('RUST_TEST_THREADS', env, step.get('name'))
                if 'CARGO_BUILD_JOBS' not in env:
                    continue
                self.assertEqual(env['CARGO_BUILD_JOBS'], '4', step['name'])
                command = step['run']
                self.assertNotIn('\n', command, step['name'])
                self.assertTrue(command.startswith(('cargo clippy ', 'cargo build '))
                                or (command.startswith('cargo test ') and ' --no-run ' in command),
                                step['name'])
                steps.append(step['name'])
            self.assertEqual(steps, expected, name)

    def test_native_windows_gate_requires_every_split_part(self):
        jobs = self.ci['jobs']
        gate = jobs['windows-result']
        self.assertEqual(gate['name'],
                         "${{ github.event_name == 'schedule' && 'Nightly ' || '' }}Native Windows")
        self.assertEqual(set(gate['needs']), {'source', 'windows', 'windows-unit'})
        check = [s for s in gate['steps'] if 'run' in s]
        self.assertEqual(len(check), 1)
        self.assertEqual(check[0]['env']['RESULTS'], "${{ join(needs.*.result, ' ') }}")
        self.assertIn('!= success', check[0]['run'])
        for name, job in jobs.items():
            if name != 'windows-result':
                self.assertFalse(job['name'].endswith('}}Native Windows'), name)
        for name in ('windows', 'windows-unit'):
            self.assertEqual(jobs[name]['timeout-minutes'], '60', name)

        # The parts together build and run every default `cargo test` target
        # once: binaries, integration tests and documentation tests here, the
        # examples built without running, and the library in windows-unit.
        integration = [s.get('run', '').strip() for s in jobs['windows']['steps']]
        self.assertIn("cargo test --locked --no-run --timings --bins --test '*'", integration)
        self.assertIn('cargo build --locked --timings --examples', integration)
        integration = '\n'.join(integration)
        self.assertIn("cargo test --locked --no-fail-fast --bins --test '*'\n", integration)
        self.assertIn('cargo test --locked --doc', integration)
        self.assertNotIn('--examples', integration.replace('cargo build --locked --timings --examples', ''))
        self.assertNotIn('--lib', integration)
        unit = jobs['windows-unit']
        shards = {s['name']: s['filter'] for s in unit['strategy']['matrix']['shard']}
        self.assertEqual(shards, {'app': 'app::tests::', 'rest': '--skip app::tests::'})
        self.assertEqual(unit['strategy']['fail-fast'], 'false')
        commands = '\n'.join(s.get('run', '') for s in unit['steps'])
        self.assertIn('cargo test --locked --no-run --timings --lib', commands)
        self.assertIn('cargo test --locked --no-fail-fast --lib -- ${{ matrix.shard.filter }}',
                      commands)
        self.assertIn(r"-notmatch 'test result: ok\. [1-9][0-9]* passed'", commands)
        clipboard = [s for s in unit['steps']
                     if s.get('name') == 'Accept isolated native clipboard operations']
        self.assertEqual(len(clipboard), 1)
        self.assertEqual(clipboard[0]['if'], "${{ !cancelled() && matrix.shard.name == 'rest' }}")

        uploads = [s['with']['name'] for name in ('windows', 'windows-unit')
                   for s in jobs[name]['steps']
                   if s.get('uses', '').startswith('actions/upload-artifact@')]
        self.assertEqual(uploads, ['windows-cargo-timings',
                                   'windows-cargo-timings-unit-${{ matrix.shard.name }}'])
        for name in ('windows', 'windows-unit'):
            reports = [s for s in jobs[name]['steps'] if s.get('name') == 'Report native crash metadata']
            self.assertEqual(len(reports), 1, name)
            self.assertEqual(reports[0]['if'], 'failure()', name)

    def test_rust_caches_save_only_from_the_branch_they_serve(self):
        # A pull request's cache is scoped to its merge ref, where no other run
        # can restore it. Development checks run only on dev and exp pushes.
        main = "${{ github.ref == 'refs/heads/main' }}"
        caches = 0
        for path in sorted((ROOT / '.github/workflows').glob('*.yml')):
            workflow = read(path.relative_to(ROOT))
            expected = "${{ github.ref == 'refs/heads/dev' }}" if path.name == 'development.yml' else main
            for name, job in workflow['jobs'].items():
                for step in job.get('steps', []):
                    if not step.get('uses', '').startswith('Swatinem/rust-cache@'):
                        continue
                    caches += 1
                    save = step.get('with', {}).get('save-if')
                    if path.name == 'ci.yml' and name == 'windows-unit':
                        self.assertEqual(save, 'false', name)
                    else:
                        self.assertEqual(save, expected, f'{path.name}: {name}')
                    if path.name == 'ci.yml' and name in ('windows', 'windows-unit'):
                        self.assertEqual(step['with']['shared-key'], 'windows-msvc', name)
        self.assertGreater(caches, 0)

    def test_plugin_lanes_test_the_same_06_candidate(self):
        for name in ('plugin-conformance', 'ru-time', 'frozen-plugin'):
            steps = [step for step in self.ci['jobs'][name]['steps'] if step.get('id') == 'candidate']
            self.assertEqual(len(steps), 1, name)
            self.assertIn('--candidate-version 0.6.0 ', steps[0]['run'], name)
            self.assertIn('0.6 candidate', steps[0]['name'], name)

    def test_artifacts_stay_in_run_and_consumers_cannot_rebuild(self):
        for name in ('ru-time', 'frozen-plugin'):
            job = self.ci['jobs'][name]
            self.assertIn('plugin-conformance', job['needs'])
            downloads = [s for s in job['steps']
                         if s.get('uses', '').startswith('actions/download-artifact@')]
            self.assertEqual(len(downloads), 1)
            self.assertEqual(downloads[0]['with']['name'], 'plugin-host-${{ matrix.os }}')
            self.assertNotIn('run-id', downloads[0]['with'])
            self.assertNotIn('github-token', downloads[0]['with'])
            commands = '\n'.join(s.get('run', '') for s in job['steps'])
            self.assertIn('plugin_host.py restore', commands)
            self.assertNotIn('cargo build', commands)

    def test_helpers_follow_workflow_revision_not_scheduled_source(self):
        for name in ('gates', 'macos', 'plugin-conformance', 'ru-time', 'frozen-plugin'):
            steps = self.ci['jobs'][name]['steps']
            helpers = [s for s in steps if s.get('with', {}).get('path') == '.ci-tools']
            self.assertEqual(len(helpers), 1)
            self.assertEqual(helpers[0]['with']['ref'], '${{ github.workflow_sha }}')
            self.assertEqual(helpers[0]['with']['sparse-checkout'], '.github')
            self.assertEqual(helpers[0]['with']['persist-credentials'], 'false')
