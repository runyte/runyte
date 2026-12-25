#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
"""Desktop window acceptance on Windows: open the window, type, save, verify.

Runs one standalone window (`--window --ide`) and one window attached to a
persistent session (`--window --mux`), which it detaches and attaches again.
With `--launcher` it also starts the packaged launcher the way Explorer does
and requires the editor's window without a console window.

Input is posted to the window as messages, a key press for Enter and Esc and
the produced character for text, and pixels are read from the window itself.
Neither needs the window to have focus, so the run sends nothing to whichever
window the person is using, leaves the pointer and the clipboard alone, and
works in a session where no window can take focus. The price is that the
system's own input path is not exercised: the translation of a key press to a
character, with layouts, dead keys and input methods, happens before these
messages. The adapter's unit tests and the hands-on record cover that part.

State is isolated as in the other window harnesses: a temporary configuration,
project and home, and no `RUNYTE_*` variable inherited from the caller.
"""
import argparse
import ctypes as C
import ctypes.wintypes as W
import os
import pathlib
import struct
import subprocess
import sys
import tempfile
import time
import zlib

from native_readiness import (SessionsUnavailable, attachment_id, read_sessions, session_in,
                              wait_until, wait_window)

if sys.platform != 'win32':
    sys.exit('native_window_windows.py runs on Windows only; use native_window.py elsewhere')

user32 = C.WinDLL('user32', use_last_error=True)
gdi32 = C.WinDLL('gdi32', use_last_error=True)
ENUM = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
user32.EnumWindows.argtypes = [ENUM, W.LPARAM]
user32.GetWindowThreadProcessId.argtypes = [W.HWND, C.POINTER(W.DWORD)]
user32.IsWindowVisible.argtypes = [W.HWND]
user32.GetClientRect.argtypes = [W.HWND, C.POINTER(W.RECT)]
user32.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]
user32.GetClassNameW.argtypes = [W.HWND, W.LPWSTR, C.c_int]
kernel32 = C.WinDLL('kernel32', use_last_error=True)
kernel32.OpenProcess.argtypes = [W.DWORD, W.BOOL, W.DWORD]
kernel32.OpenProcess.restype = W.HANDLE
kernel32.QueryFullProcessImageNameW.argtypes = [W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD)]
kernel32.WaitForSingleObject.argtypes = [W.HANDLE, W.DWORD]
kernel32.CloseHandle.argtypes = [W.HANDLE]
kernel32.TerminateProcess.argtypes = [W.HANDLE, W.UINT]
user32.MapVirtualKeyW.argtypes = [W.UINT, W.UINT]
user32.PrintWindow.argtypes = [W.HWND, W.HDC, W.UINT]
user32.GetDC.argtypes = [W.HWND]
user32.GetDC.restype = W.HDC
user32.ReleaseDC.argtypes = [W.HWND, W.HDC]
gdi32.CreateCompatibleDC.argtypes = [W.HDC]
gdi32.CreateCompatibleDC.restype = W.HDC
gdi32.CreateCompatibleBitmap.argtypes = [W.HDC, C.c_int, C.c_int]
gdi32.CreateCompatibleBitmap.restype = W.HBITMAP
gdi32.SelectObject.argtypes = [W.HDC, W.HGDIOBJ]
gdi32.SelectObject.restype = W.HGDIOBJ
gdi32.GetDIBits.argtypes = [W.HDC, W.HBITMAP, W.UINT, W.UINT, C.c_void_p, C.c_void_p, W.UINT]
gdi32.DeleteObject.argtypes = [W.HGDIOBJ]
gdi32.DeleteDC.argtypes = [W.HDC]

# Sizes in real pixels, whatever the display scale.
user32.SetProcessDpiAwarenessContext.argtypes = [C.c_void_p]
user32.SetProcessDpiAwarenessContext(C.c_void_p(-4))

WM_CLOSE, WM_KEYDOWN, WM_KEYUP, WM_CHAR = 0x0010, 0x0100, 0x0101, 0x0102
VK_RETURN, VK_ESCAPE = 0x0D, 0x1B
# The window's own content, composed by the system, with or without focus.
PW_CLIENTONLY, PW_RENDERFULLCONTENT = 1, 2


def visible_windows():
    """Every visible top-level window as (handle, owning process id, class name)."""
    found = []

    def visit(handle, _):
        if user32.IsWindowVisible(handle):
            owner = W.DWORD()
            user32.GetWindowThreadProcessId(handle, C.byref(owner))
            name = C.create_unicode_buffer(256)
            user32.GetClassNameW(handle, name, 256)
            found.append((handle, owner.value, name.value))
        return True

    user32.EnumWindows(ENUM(visit), 0)
    return found


def windows_of(pid):
    """The visible top-level windows of one process that are large enough to be the editor."""
    return [handle for handle, owner, _ in visible_windows()
            if owner == pid and min(client_size(handle)) > 100]


# Query a process's image path, and wait for its exit.
PROCESS_TERMINATE, PROCESS_QUERY_LIMITED_INFORMATION, SYNCHRONIZE = 0x0001, 0x1000, 0x00100000
# A console's own window, and a Windows Terminal window hosting one.
CONSOLE_CLASSES = ('ConsoleWindowClass', 'CASCADIA_HOSTING_WINDOW_CLASS')


def image_of(pid):
    """The executable a process runs, or None when it cannot be asked."""
    process = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid)
    if not process:
        return None
    try:
        size = W.DWORD(32768)
        path = C.create_unicode_buffer(size.value)
        if not kernel32.QueryFullProcessImageNameW(process, 0, path, C.byref(size)):
            return None
        return pathlib.Path(path.value)
    finally:
        kernel32.CloseHandle(process)


def client_size(handle):
    rect = W.RECT()
    user32.GetClientRect(handle, C.byref(rect))
    return rect.right, rect.bottom


def pixels(handle):
    """The window's client area as rows of BGRA bytes, with its size."""
    width, height = client_size(handle)
    screen = user32.GetDC(None)
    memory = gdi32.CreateCompatibleDC(screen)
    bitmap = gdi32.CreateCompatibleBitmap(screen, width, height)
    previous = gdi32.SelectObject(memory, bitmap)
    try:
        if not user32.PrintWindow(handle, memory, PW_CLIENTONLY | PW_RENDERFULLCONTENT):
            raise AssertionError('the window refused to print its content')
        header = struct.pack('<IiiHHIIiiII', 40, width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
        data = C.create_string_buffer(width * height * 4)
        if gdi32.GetDIBits(memory, bitmap, 0, height, data, header, 0) != height:
            raise AssertionError('the window content could not be read')
        return data.raw, width, height
    finally:
        gdi32.SelectObject(memory, previous)
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(memory)
        user32.ReleaseDC(None, screen)


def save_png(handle, path):
    data, width, height = pixels(handle)
    rows = bytearray()
    for row in range(height):
        line = data[row * width * 4:(row + 1) * width * 4]
        rows.append(0)
        rows += bytes(byte for pixel in range(0, len(line), 4)
                      for byte in (line[pixel + 2], line[pixel + 1], line[pixel]))

    def chunk(kind, body):
        return (struct.pack('>I', len(body)) + kind + body
                + struct.pack('>I', zlib.crc32(kind + body) & 0xffffffff))

    path.write_bytes(b'\x89PNG\r\n\x1a\n'
                     + chunk(b'IHDR', struct.pack('>IIBBBBB', width, height, 8, 2, 0, 0, 0))
                     + chunk(b'IDAT', zlib.compress(bytes(rows), 6)) + chunk(b'IEND', b''))


def colours(handle):
    """How many distinct colours the window shows: one for a blank or unpainted surface."""
    data, _, _ = pixels(handle)
    return len({data[offset:offset + 3] for offset in range(0, len(data), 4 * 97)})


def key(handle, virtual_key):
    """One press of a key that produces no character, such as Enter or Esc."""
    scan = user32.MapVirtualKeyW(virtual_key, 0)
    user32.PostMessageW(handle, WM_KEYDOWN, virtual_key, 1 | (scan << 16))
    user32.PostMessageW(handle, WM_KEYUP, virtual_key, 1 | (scan << 16) | 0xC0000000)
    time.sleep(.03)


def text(handle, characters):
    """Type text, as the characters the system produces for key presses.

    A character key is not posted as a key press. The window answers such a
    press by asking the system to translate it, and the system appends the
    resulting character to the message queue, behind anything already posted:
    a key posted right after it would overtake the character. Real presses
    cannot be overtaken, because posted messages are served before input.
    Posting the character itself keeps everything in posting order.
    """
    for character in characters:
        encoded = character.encode('utf-16-le')
        for unit in struct.unpack(f'<{len(encoded) // 2}H', encoded):
            user32.PostMessageW(handle, WM_CHAR, unit, 1)
        time.sleep(.02)


def command(handle, line):
    key(handle, VK_ESCAPE)
    text(handle, ':' + line)
    key(handle, VK_RETURN)


class Fixture:
    """Isolated storage, environment and launches for one scenario."""

    def __init__(self, binary, output, name):
        self.binary = binary
        self.output = output
        self.name = name
        self.temporary = tempfile.TemporaryDirectory(prefix='runyte-window-', ignore_cleanup_errors=True)
        self.storage = pathlib.Path(os.path.realpath(self.temporary.name))
        self.project = self.storage / 'project'
        for directory in ('project', 'config', 'home', 'state', 'local'):
            (self.storage / directory).mkdir()
        self.config = self.storage / 'config' / 'config.yaml'
        self.config.write_text('lsp:\n  enable: false\n')
        self.env = {name: value for name, value in os.environ.items()
                    if not name.startswith('RUNYTE_')}
        self.env['RUNYTE_TEST_STATE_HOME'] = str(self.storage / 'state')
        self.env['RUNYTE_TEST_ACCOUNT_HOME'] = str(self.storage / 'home')
        self.env['RUNYTE_TEST_LOCAL_APP_DATA'] = str(self.storage / 'local')
        self.processes = []
        self.logs = []
        self.shown = None
        # Editors a launcher started for this fixture, by process id.
        self.launched = []

    def launch(self, *arguments):
        log = open(self.storage / f'window-{len(self.logs)}.log', 'w')
        self.logs.append(log)
        process = subprocess.Popen(
            [str(self.binary), '--config', str(self.config), '--window', *arguments],
            cwd=self.project, env=self.env, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
        self.processes.append(process)
        return process

    def run(self, *arguments, timeout=30):
        return subprocess.run([str(self.binary), '--config', str(self.config), *arguments],
                              cwd=self.project, env=self.env, stdin=subprocess.DEVNULL,
                              capture_output=True, timeout=timeout)

    def sessions(self, timeout=5):
        found = read_sessions(self.binary, timeout=timeout, cwd=self.project, env=self.env)
        for entry in found:
            # The report may spell a directory verbatim (`\\?\C:\...`).
            if same_directory(entry['directory'], self.project):
                entry['directory'] = os.path.realpath(self.project)
        return found

    def log_text(self):
        for log in self.logs:
            log.flush()
        return '\n'.join(path.read_text(errors='replace')[-3000:]
                         for path in sorted(self.storage.glob('window-*.log')))

    def window(self, process, timeout=60):
        """The process's window, once it shows more than a blank surface."""
        def alive():
            return process.poll() is None

        def ready():
            for handle in windows_of(process.pid):
                if colours(handle) > 1:
                    return handle
            return None

        try:
            self.shown = wait_until(ready, 'no painted window', timeout=timeout, alive=alive, interval=.1)
            return self.shown
        except AssertionError:
            state = 'still running' if alive() else f'exited {process.returncode}'
            shown = [(handle, client_size(handle), colours(handle)) for handle in windows_of(process.pid)]
            raise AssertionError(f'{self.name}: no painted window within {timeout}s; process {state}; '
                                 f'windows (handle, size, colours): {shown}\n{self.log_text()}') from None

    def shot(self, handle, label):
        if self.output:
            save_png(handle, self.output / f'{self.name}-{label}.png')

    def wait_file(self, path, expected, timeout=15):
        def matches():
            try:
                return path.read_text(encoding='utf-8') == expected
            except OSError:
                return False
        try:
            wait_until(matches, 'file', timeout=timeout, interval=.05)
        except AssertionError:
            found = path.read_text(encoding='utf-8') if path.exists() else None
            raise AssertionError(f'{self.name}: {path.name} holds {found!r}, expected {expected!r}\n'
                                 f'{self.log_text()}') from None

    def failed(self):
        """Keep what the last window showed when a scenario fails."""
        if self.output and self.shown and user32.IsWindowVisible(self.shown):
            try:
                save_png(self.shown, self.output / f'{self.name}-failed.png')
            except (AssertionError, OSError):
                pass

    def close(self):
        for process in self.processes:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=10)
        for pid in self.launched:
            # Only this fixture's own editor: the id may have been reused.
            if same_file(image_of(pid), self.binary):
                process = kernel32.OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, False, pid)
                if process:
                    kernel32.TerminateProcess(process, 1)
                    kernel32.WaitForSingleObject(process, 10000)
                    kernel32.CloseHandle(process)
        for log in self.logs:
            log.close()
        self.temporary.cleanup()


def changed_after(fixture, handle, act, what):
    """Run act and require the window's content to change."""
    before = zlib.crc32(pixels(handle)[0])
    act()
    wait_until(lambda: zlib.crc32(pixels(handle)[0]) != before,
               f'{fixture.name}: the window did not repaint after {what}', timeout=10, interval=.05)


def standalone(binary, output):
    """A standalone window: paint, typing in Insert and Normal mode, a save, a guarded close."""
    fixture = Fixture(binary, output, 'standalone')
    try:
        notes = fixture.project / 'notes.txt'
        notes.write_text('')
        process = fixture.launch('--ide', 'notes.txt')
        handle = fixture.window(process)
        fixture.shot(handle, 'started')
        # Plain keys, a shifted letter, a character outside ASCII, and punctuation.
        changed_after(fixture, handle, lambda: text(handle, 'i' + 'window 42 Zą?'), 'typing')
        command(handle, 'w')
        fixture.wait_file(notes, 'window 42 Zą?')
        # In Normal mode a character is a key, also one outside ASCII: from the
        # start of the file, `f` `ą` selects through that letter and `d`
        # deletes the selection.
        changed_after(fixture, handle, lambda: text(handle, 'ggfąd'), 'Normal-mode keys')
        command(handle, 'w')
        fixture.wait_file(notes, '?')
        fixture.shot(handle, 'saved')
        # Closing a window with nothing unsaved ends the process.
        user32.PostMessageW(handle, WM_CLOSE, 0, 0)
        try:
            code = process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            raise AssertionError('standalone: the process did not exit after its window closed\n'
                                 + fixture.log_text()) from None
        assert code == 0, f'standalone: exit code {code}\n{fixture.log_text()}'
        print('standalone window: painted, typed, saved, closed', flush=True)
    except BaseException:
        fixture.failed()
        raise
    finally:
        fixture.close()


def serve(fixture):
    """Start the session's host as a child of this harness and wait until it is listed.

    A window starts its host detached, outside every job object it is in. A
    shell or a CI runner whose job forbids that makes the launch fail, so
    there the harness starts the host the way the host tests do.
    """
    made = fixture.run('--init', str(fixture.project))
    assert made.returncode == 0, f'session: --init failed: {made.stderr[-2000:]!r}'
    log = open(fixture.storage / 'window-host.log', 'w')
    fixture.logs.append(log)
    host = subprocess.Popen(
        [str(fixture.binary), '--config', str(fixture.config), '--serve', '--detached-host',
         '--project-root', str(fixture.project)],
        cwd=fixture.project, env=fixture.env, stdin=subprocess.DEVNULL, stdout=log, stderr=log,
        creationflags=subprocess.CREATE_NO_WINDOW)
    fixture.processes.append(host)

    def listed():
        try:
            found = session_in(fixture.sessions(), fixture.project)
        except SessionsUnavailable:
            return False
        return bool(found) and found['state'] == 'running'
    try:
        wait_until(listed, 'host', timeout=60, alive=lambda: host.poll() is None, interval=.1)
    except AssertionError:
        raise AssertionError('session: the host this harness started did not become ready\n'
                             + fixture.log_text()) from None


def session(binary, output, own_host=False):
    """A window attached to a session: type and save, detach, attach again, stop the session."""
    fixture = Fixture(binary, output, 'session')
    try:
        notes = fixture.project / 'notes.txt'
        notes.write_text('')
        # A binary that cannot report sessions fails here, before any wait depends on it.
        fixture.sessions(timeout=60)
        if own_host:
            serve(fixture)
        # A session launch names the project directory, which makes it a workspace.
        process = fixture.launch('--mux', str(fixture.project))
        handle = fixture.window(process)
        wait_window(fixture.sessions, fixture.project, 'first attachment', timeout=60,
                    alive=lambda: process.poll() is None)
        first = attachment_id(fixture.sessions, fixture.project)
        fixture.shot(handle, 'attached')
        changed_after(fixture, handle, lambda: command(handle, 'open notes.txt'), 'opening a file')
        changed_after(fixture, handle, lambda: text(handle, 'i' + 'first'), 'typing')
        command(handle, 'w')
        fixture.wait_file(notes, 'first')
        # Leave an unsaved edit in the session, then close the window: the
        # window detaches and the session keeps the edit.
        text(handle, 'o' + 'second')
        key(handle, VK_ESCAPE)
        user32.PostMessageW(handle, WM_CLOSE, 0, 0)
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            raise AssertionError('session: the window process did not exit after detaching\n'
                                 + fixture.log_text()) from None

        def detached():
            try:
                found = session_in(fixture.sessions(), fixture.project)
            except SessionsUnavailable:
                return False
            return bool(found) and found['state'] == 'running' and found['attachment'] is None
        wait_until(detached, 'session: the session did not keep running detached', timeout=20, interval=.1)
        assert notes.read_text(encoding='utf-8') == 'first', 'session: detaching saved the buffer'

        again = fixture.launch('--mux', str(fixture.project))
        handle = fixture.window(again)
        wait_window(fixture.sessions, fixture.project, 'second attachment', first, timeout=60,
                    alive=lambda: again.poll() is None)
        fixture.shot(handle, 'reattached')
        command(handle, 'w')
        fixture.wait_file(notes, 'first\nsecond')

        # Detach again, then stop the session from outside.
        user32.PostMessageW(handle, WM_CLOSE, 0, 0)
        try:
            again.wait(timeout=20)
        except subprocess.TimeoutExpired:
            raise AssertionError('session: the second window process did not exit after detaching\n'
                                 + fixture.log_text()) from None
        wait_until(detached, 'session: the session did not keep running after the second detach',
                   timeout=20, interval=.1)
        stopped = fixture.run('--session-stop', str(fixture.project))
        assert stopped.returncode == 0, f'session: --session-stop failed: {stopped.stderr[-2000:]!r}'

        def ended():
            try:
                found = session_in(fixture.sessions(), fixture.project)
            except SessionsUnavailable:
                return False
            return found is None or found['state'] == 'stopped'
        wait_until(ended, 'session: the session still runs after --session-stop', timeout=20, interval=.1)
        print('session window: attached, typed, saved, detached, reattached, stopped', flush=True)
    except BaseException:
        fixture.failed()
        raise
    finally:
        try:
            fixture.run('--session-stop-all', timeout=20)
        except (OSError, subprocess.TimeoutExpired):
            pass
        fixture.close()


def launcher(binary, launcher_path, output):
    """A launch as from Explorer: the launcher starts the editor's window and no console window."""
    fixture = Fixture(binary, output, 'launcher')
    try:
        notes = fixture.project / 'notes.txt'
        notes.write_text('')
        # The launcher starts the editor in the person's home.
        fixture.env['USERPROFILE'] = fixture.env['HOME'] = str(fixture.storage / 'home')
        before = {handle for handle, _, _ in visible_windows()}
        consoles = []
        started = subprocess.Popen(
            [str(launcher_path), '--config', str(fixture.config), '--ide', 'notes.txt'],
            cwd=fixture.project, env=fixture.env, stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        editor = None

        def painted():
            nonlocal editor
            for handle, owner, name in visible_windows():
                if handle in before:
                    continue
                if name in CONSOLE_CLASSES:
                    consoles.append((handle, owner, name))
                elif (min(client_size(handle)) > 100 and same_file(image_of(owner), binary)
                      and colours(handle) > 1):
                    editor = owner
                    fixture.launched.append(owner)
                    return handle
            return None

        handle = wait_until(painted, 'launcher: the launcher opened no editor window',
                            timeout=60, interval=.02)
        fixture.shown = handle
        assert started.wait(timeout=20) == 0, f'launcher: exit code {started.returncode}'
        # A console window would show at the start; keep looking for a moment.
        deadline = time.monotonic() + 1.5
        while time.monotonic() < deadline:
            painted()
            time.sleep(.02)
        assert not consoles, ('launcher: a console window appeared during the launch '
                              f'(handle, process, class): {sorted(set(consoles))}')
        fixture.shot(handle, 'started')
        # The named file is resolved against the directory the launcher was started in.
        changed_after(fixture, handle, lambda: text(handle, 'i' + 'launched'), 'typing')
        command(handle, 'w')
        fixture.wait_file(notes, 'launched')
        process = kernel32.OpenProcess(SYNCHRONIZE, False, editor)
        assert process, 'launcher: the editor process cannot be opened'
        try:
            user32.PostMessageW(handle, WM_CLOSE, 0, 0)
            assert kernel32.WaitForSingleObject(process, 20000) == 0, \
                'launcher: the editor did not exit after its window closed'
            fixture.launched.clear()
        finally:
            kernel32.CloseHandle(process)
        print('launcher: window opened without a console window, typed, saved, closed', flush=True)
    except BaseException:
        fixture.failed()
        raise
    finally:
        fixture.close()


def same_file(first, second):
    try:
        return first is not None and os.path.samefile(first, second)
    except OSError:
        return False


def same_directory(reported, directory):
    """Whether a session's directory is this one; the report may use the verbatim spelling."""
    def plain(path):
        path = str(path)
        return os.path.normcase(path[4:] if path.startswith('\\\\?\\') else path)
    return plain(reported) == plain(os.path.realpath(directory))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--binary', required=True, type=pathlib.Path,
                        help='the desktop executable, for example target/debug/runyte-desktop.exe')
    parser.add_argument('--output', type=pathlib.Path,
                        help='a directory for window captures')
    parser.add_argument('--launcher', type=pathlib.Path,
                        help='the packaged launcher beside the executable; adds the launcher scenario')
    parser.add_argument('--scenario', choices=['standalone', 'session', 'launcher', 'all'], default='all')
    parser.add_argument('--own-host', action='store_true',
                        help='start the session host as a child of the harness instead of letting the '
                             'window start a detached one; needed where a job object forbids breakaway, '
                             'as in a hosted CI job')
    args = parser.parse_args()
    binary = args.binary.resolve()
    assert binary.is_file(), f'{binary} does not exist'
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
    if args.scenario in ('standalone', 'all'):
        standalone(binary, args.output)
    if args.scenario in ('session', 'all'):
        session(binary, args.output, args.own_host)
    if args.scenario == 'launcher' and not args.launcher:
        parser.error('the launcher scenario needs --launcher')
    if args.launcher and args.scenario in ('launcher', 'all'):
        launcher(binary, args.launcher.resolve(), args.output)


if __name__ == '__main__':
    main()
