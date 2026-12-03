# SPDX-License-Identifier: MPL-2.0
"""Bounded process cleanup for native-window acceptance fixtures."""
import errno
import os
import select
import subprocess
import time


def wait_pty_exit(process, master, timeout=15):
    """Drain rendering output while waiting, so a full PTY cannot block exit."""
    deadline = time.monotonic() + timeout
    while process.poll() is None:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            raise subprocess.TimeoutExpired(process.args, timeout)
        if select.select([master], [], [], min(.1, remaining))[0]:
            try:
                output = os.read(master, 65536)
            except OSError as error:
                if error.errno != errno.EIO:
                    raise
                output = b''  # Linux reports EIO when the slave closes.
            if not output:
                return process.wait(timeout=max(0, deadline - time.monotonic()))
    return process.returncode


def stop_process(process, timeout=5):
    """Reap a fixture child even when its signal handler cannot finish."""
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=timeout)
