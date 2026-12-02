# SPDX-License-Identifier: MPL-2.0
"""Bounded observable readiness for the isolated native-window fixture."""
import mmap
import time


def wait_until(probe, message, *, timeout=15, alive=lambda: True,
               clock=time.monotonic, pause=time.sleep):
    deadline = clock() + timeout
    while True:
        value = probe()
        if value:
            return value
        if not alive() or clock() >= deadline:
            raise AssertionError(message)
        pause(.01)


def painted_host(states, workspace, predicate, previous_attachment=None):
    return next((state for state in states
                 if state['workspace'] == str(workspace) and state.get('painted')
                 and state['attachment'] != previous_attachment and predicate(state)), None)

def has_debug_witness(binary):
    # This environment selector is compiled only with debug_assertions. Inspect
    # the executable, never infer capability from its path or a missing state file.
    with open(binary, 'rb') as source:
        if not source.seek(0, 2):
            return False
        with mmap.mmap(source.fileno(), 0, access=mmap.ACCESS_READ) as image:
            return image.find(b'RUNYTE_NATIVE_TEST_STATE') >= 0
