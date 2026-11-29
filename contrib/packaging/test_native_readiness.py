# SPDX-License-Identifier: MPL-2.0
"""Native fixture waits must observe publication, not elapsed startup time."""
import importlib.util
from pathlib import Path
import unittest
import tempfile

path = Path(__file__).resolve().parents[2] / 'tests/native_readiness.py'
spec = importlib.util.spec_from_file_location('native_readiness', path)
readiness = importlib.util.module_from_spec(spec)
spec.loader.exec_module(readiness)


class NativeReadinessTests(unittest.TestCase):
    def test_witness_capability_is_detected_in_the_executable_not_its_name(self):
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / 'runyte'
            for content, expected in [(b'', False), (b'release', False),
                                      (b'prefixRUNYTE_NATIVE_TEST_STATEsuffix', True)]:
                binary.write_bytes(content)
                self.assertEqual(readiness.has_debug_witness(binary), expected)
            binary.unlink()
            with self.assertRaises(FileNotFoundError):
                readiness.has_debug_witness(binary)

    def test_old_workspace_paint_cannot_satisfy_a_return_attachment(self):
        state = dict(workspace='/fixture/project', attachment=2, painted=True, mode='Normal')
        predicate = lambda value: value['mode'] == 'Normal'
        ready = lambda values: readiness.painted_host(values, '/fixture/project', predicate, 2)
        self.assertIsNone(ready([state]))
        self.assertIsNone(ready([{**state, 'attachment':3, 'painted':False}]))
        self.assertIsNone(ready([{**state, 'attachment':3, 'mode':'Command'}]))
        self.assertIsNone(ready([{**state, 'attachment':3, 'workspace':'/fixture/other'}]))
        attached = {**state, 'attachment':3}
        self.assertEqual(ready([state, attached]), attached)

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
