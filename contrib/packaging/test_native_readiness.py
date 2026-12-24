# SPDX-License-Identifier: MPL-2.0
"""Native fixture waits must observe publication, not elapsed startup time."""
import importlib.util
import json
from pathlib import Path
import subprocess
import unittest

path = Path(__file__).resolve().parents[2] / 'tests/native_readiness.py'
spec = importlib.util.spec_from_file_location('native_readiness', path)
readiness = importlib.util.module_from_spec(spec)
spec.loader.exec_module(readiness)

PROJECT = '/fixture/project'


def session(attachment=None, directory=PROJECT, state='running'):
    return dict(id='0' * 32, name='project', directory=directory, state=state,
                attachment=attachment)


def window(number, drawn=False):
    return dict(id=number, window=True, drawn=drawn)


class Clock:
    """A host whose session list changes at set times, on a clock that only waiting moves."""
    def __init__(self, *timeline):
        self.now = 0.0
        self.timeline = timeline

    def read(self):
        answer = [answer for start, answer in self.timeline if start <= self.now][-1]
        if isinstance(answer, Exception):
            raise answer
        return answer

    def pause(self, delay):
        self.now += delay

    def wait(self, previous=None, **options):
        return readiness.wait_window(self.read, PROJECT, 'fixture condition', previous,
                                     clock=lambda: self.now, pause=self.pause, **options)


class WindowReadinessTests(unittest.TestCase):
    def assert_ready(self, clock, at, attachment, previous=None):
        self.assertEqual(clock.wait(previous)['attachment'], attachment)
        self.assertGreaterEqual(clock.now, at)
        self.assertLess(clock.now, at + .1)

    def test_delayed_attachment_waits_until_it_has_drawn(self):
        ready = window(1, True)
        self.assert_ready(Clock(
            (0, []),
            (2, [session(state='stopped')]),
            (4, [session(state='unresponsive')]),
            (5, [session()]),
            (6, [session(window(1))]),
            (9, [session(ready)]),
        ), 9, ready)

    def test_workspace_return_ignores_other_sessions_and_the_attachment_that_left(self):
        ready = window(5, True)
        other = session(window(2, True), directory='/fixture/other')
        self.assert_ready(Clock(
            (0, [other, session(window(3, True))]),
            (1, [other, session()]),
            (2, [other, session(window(5))]),
            (3, [other, session(ready)]),
        ), 3, ready, previous=3)

    def test_reattachment_ignores_a_terminal_client(self):
        ready = window(4, True)
        self.assert_ready(Clock(
            (0, [session(window(2, True))]),
            (1, [session(dict(id=3, window=False, drawn=None))]),
            (2, [session()]),
            (3, [session(window(4))]),
            (5, [session(ready)]),
        ), 5, ready, previous=2)

    def test_readiness_that_never_comes_names_the_condition_and_last_observation(self):
        for answer, expected in [
            ([], 'null'),
            ([session(window(2, True))], '"id": 2'),
            ([session(window(3))], '"drawn": false'),
            (readiness.SessionsUnavailable('took over 5s'), 'took over 5s'),
        ]:
            clock = Clock((0, answer))
            with self.assertRaises(AssertionError) as failure:
                clock.wait(previous=2, timeout=15)
            self.assertIn('fixture condition', str(failure.exception))
            self.assertIn('15s', str(failure.exception))
            self.assertIn(expected, str(failure.exception))
            self.assertGreaterEqual(clock.now, 15)
            self.assertLess(clock.now, 15.1)

    def test_a_failed_poll_is_retried_but_an_exited_editor_is_not(self):
        ready = window(1, True)
        self.assert_ready(Clock((0, readiness.SessionsUnavailable('busy')),
                                (1, [session(ready)])), 1, ready)
        clock = Clock((0, [session()]))
        with self.assertRaisesRegex(AssertionError, 'fixture condition'):
            clock.wait(alive=lambda: False)
        self.assertEqual(clock.now, 0)

    def test_current_attachment_waits_for_a_session_that_did_not_answer(self):
        for answer, expected in [([], None), ([session()], None), ([session(window(6))], 6)]:
            clock = Clock((0, [session(state='unresponsive')]),
                          (1, readiness.SessionsUnavailable('busy')), (2, answer))
            self.assertEqual(readiness.attachment_id(
                clock.read, PROJECT, clock=lambda: clock.now, pause=clock.pause), expected)
            self.assertGreaterEqual(clock.now, 2)


class SessionListTests(unittest.TestCase):
    def read(self, code=0, output=b'', error=b''):
        def run(command, **options):
            self.assertEqual(command, ['/fixture/runyte', '--session-list', '--json'])
            self.assertEqual(options['timeout'], 5)
            return subprocess.CompletedProcess(command, code, output, error)
        return readiness.read_sessions('/fixture/runyte', run=run)

    def test_reads_the_documented_version(self):
        sessions = [session(window(1, True))]
        self.assertEqual(
            self.read(output=json.dumps(dict(version=1, sessions=sessions)).encode()), sessions)

    def test_a_binary_without_the_capability_is_refused(self):
        with self.assertRaisesRegex(AssertionError, 'exited 1: --json is available only'):
            self.read(1, error=b'--json is available only with --context-list\n')
        for output in [b'', b'ID  NAME', b'[]', b'{"version": 2, "sessions": []}', b'{"version": 1}']:
            with self.assertRaises(readiness.SessionsUnavailable):
                self.read(output=output)

    def test_a_poll_has_its_own_time_limit(self):
        def run(command, **options):
            raise subprocess.TimeoutExpired(command, options['timeout'])
        with self.assertRaisesRegex(readiness.SessionsUnavailable, 'over 3s'):
            readiness.read_sessions('/fixture/runyte', timeout=3, run=run)


class WaitUntilTests(unittest.TestCase):
    def test_delayed_publication_is_observed_before_one_conversion(self):
        now = [0.0]
        conversions = []
        def pause(delay):
            now[0] += delay
        def owner():
            return 42 if now[0] >= .15 else 0
        readiness.wait_until(owner, 'no owner', clock=lambda:now[0], pause=pause)
        conversions.append(owner())
        self.assertEqual(conversions, [42])
        self.assertGreaterEqual(now[0], .15)

    def test_absent_publication_and_editor_exit_fail_without_conversion(self):
        now = [0.0]
        def pause(delay):
            now[0] += delay
        with self.assertRaisesRegex(AssertionError, 'no publication'):
            readiness.wait_until(lambda:0, 'no publication', timeout=.1,
                                 clock=lambda:now[0], pause=pause)
        self.assertLess(now[0], .12)
        with self.assertRaisesRegex(AssertionError, 'editor exited'):
            readiness.wait_until(lambda:0, 'editor exited', alive=lambda:False,
                                 pause=lambda _:self.fail('waited after exit'))
