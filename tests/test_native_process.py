# SPDX-License-Identifier: MPL-2.0
import os
import pty
import select
import signal
import subprocess
import sys
import unittest

from native_process import stop_process, wait_pty_exit


class NativeProcessTests(unittest.TestCase):
    def test_wait_drains_more_than_the_pty_capacity(self):
        master, slave = pty.openpty()
        process = subprocess.Popen(
            [sys.executable, '-c', 'import os; os.write(1, b"x" * (1024 * 1024))'],
            stdin=slave, stdout=slave, stderr=slave,
        )
        os.close(slave)
        try:
            with self.assertRaises(subprocess.TimeoutExpired):
                process.wait(timeout=.1)
            self.assertEqual(wait_pty_exit(process, master, timeout=5), 0)
        finally:
            stop_process(process)
            os.close(master)

    def test_cleanup_kills_a_child_that_ignores_termination(self):
        process = subprocess.Popen(
            [sys.executable, '-c',
             'import signal, time; signal.signal(signal.SIGTERM, signal.SIG_IGN); '
             'print("ready", flush=True); time.sleep(60)'],
            stdout=subprocess.PIPE,
        )
        try:
            self.assertTrue(select.select([process.stdout], [], [], 5)[0])
            self.assertEqual(process.stdout.readline(), b'ready\n')
            stop_process(process, timeout=.1)
            self.assertEqual(process.returncode, -signal.SIGKILL)
        finally:
            stop_process(process)
            process.stdout.close()


if __name__ == '__main__':
    unittest.main()
