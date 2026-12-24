# SPDX-License-Identifier: MPL-2.0
"""Bounded observable readiness for the isolated native-window fixture."""
import json
import os
import subprocess
import time

SESSION_LIST_VERSION = 1


class SessionsUnavailable(AssertionError):
    """`runyte --session-list --json` gave no usable answer."""


def wait_until(probe, message, *, timeout=15, alive=lambda: True,
               clock=time.monotonic, pause=time.sleep, interval=.01):
    """Return probe's first true value. message may be a function of no arguments."""
    deadline = clock() + timeout
    while True:
        value = probe()
        if value:
            return value
        if not alive() or clock() >= deadline:
            raise AssertionError(message() if callable(message) else message)
        pause(interval)


def read_sessions(binary, *, timeout=5, run=subprocess.run, **options):
    """The sessions one bounded `runyte --session-list --json` reports."""
    try:
        result = run([str(binary), '--session-list', '--json'], stdin=subprocess.DEVNULL,
                     capture_output=True, timeout=timeout, **options)
    except subprocess.TimeoutExpired:
        raise SessionsUnavailable(f'--session-list --json took over {timeout}s') from None
    if result.returncode:
        detail = result.stderr[-2000:].decode(errors='replace').strip()
        raise SessionsUnavailable(f'--session-list --json exited {result.returncode}: {detail}')
    try:
        document = json.loads(result.stdout)
        if document['version'] != SESSION_LIST_VERSION:
            raise ValueError(f'version {document["version"]}')
        return document['sessions']
    except (ValueError, KeyError, TypeError) as error:
        raise SessionsUnavailable(f'--session-list --json is not understood: {error!r}') from None


def session_in(sessions, directory):
    directory = os.path.realpath(directory)
    return next((session for session in sessions if session['directory'] == directory), None)


def drawn_window(session, previous=None):
    """Whether a window other than the previous attachment has drawn this session.

    The window draws a session's frame only once it routes input to that
    session, so nothing typed afterwards can reach the one it left.
    """
    attachment = session and session['attachment']
    return bool(attachment and attachment['id'] != previous and attachment['drawn'])


def wait_window(read, directory, condition, previous=None, *, timeout=15, **waiting):
    """Wait for a drawn window, naming the condition and last observation if none comes."""
    seen = None

    def probe():
        nonlocal seen
        try:
            seen = session_in(read(), directory)
        except SessionsUnavailable as error:
            seen = str(error)
            return None
        return seen if drawn_window(seen, previous) else None

    return wait_until(
        probe, lambda: f'{condition}: waited up to {timeout}s for a window to draw {directory} '
        f'(previous attachment: {previous}); last observation: {json.dumps(seen)}',
        timeout=timeout, interval=.05, **waiting)


def attachment_id(read, directory, **waiting):
    """The current attachment's id, or None when the session has none."""
    def probe():
        try:
            session = session_in(read(), directory)
        except SessionsUnavailable:
            return None
        if session and session['state'] == 'unresponsive':
            return None
        return (session and session['attachment'],)  # A true value even when detached.

    attachment, = wait_until(probe, f'the session in {directory} did not answer',
                             interval=.05, **waiting)
    return attachment and attachment['id']
