## Diagnostics and logging

When something goes wrong, there are four places to look:

| Where | Answers |
| --- | --- |
| Interaction line | What did the last command do? |
| `:notifications` | What happened in this workspace recently? |
| `:service-health` | What state are language servers, plugins and other services in right now? |
| **Diagnostic log** | What went wrong, even after Runyte has exited? |

The diagnostic log is a small file that stays after Runyte exits, so you can
see the first failure without having to reproduce it. Anything you can act on
also shows up in the other three places.

### Reading the log

`:log-open` opens the log as a read-only `[log]` buffer, which you can search,
split and scroll as usual. In `mux`, it is the session host's `host.log`.
`:service-health` shows where the log is, its level, and whether logging
itself failed.

Each record is one line: the time, the level, the process that wrote it, the
short workspace ID, the part of Runyte, the message, and any `key=value`
details.

```
2026-08-27T12:34:56.789+02:00 WARN  host[8123] ws=a1b2c3d4 lsp: language server stopped: exited with 1 language=rust
```

Records contain local paths and process details. Read a log before you share
it.

### When a window or terminal client disappears

A persistent session outlives the window or terminal attached to it. If that
goes away without detaching, the session keeps running and leaves one warning
in its `:notifications`, with the time. You see it when you attach again.

The warning says why when the session knows: a write to the client timed
out, the client stopped reading, a message was invalid or cut short, or the
connection failed. Otherwise it says the cause is unknown, because a closed
connection looks the same whether the client crashed, was killed or its
terminal was closed.

`:detach`, quitting, closing a window normally and switching sessions leave
no warning. The warning stays with the session that lost its client, and
never includes your text, terminal output or anything you typed.

### Levels and startup controls

| Flags | Level |
| --- | --- |
| *(none)* | warning |
| `-v` | info |
| `-vv` | debug |
| `-vvv` and beyond | trace |

By default only warnings and errors are written, so normal use writes very
little.

Use `--log PATH` to write the log to a file you choose. If Runyte can't use
that file, it doesn't start, because quietly logging somewhere else would
mislead you. If another running Runyte is using the file, Runyte waits up to
two seconds for it, then refuses.

If the default log file can't be written, only logging stops. You keep
editing, and the failure shows on standard error, in the notifications and in
`:service-health`.

A persistent session keeps the logging it started with. The launch that
starts it, `--serve` and `--session-restart` pass on `-v` and `--log`. When
you attach to a session that is already running, they are ignored, and Runyte
tells you so. To change the level, restart the session:

```sh
runyte --session-restart -vv     # the only way to change a running host's logging
```

A restart refuses while there is unsaved work. Save first, or add `--force`
if you mean it.

### Who owns the log

The process that holds the editor state writes the log:

| Mode | Owner | File |
| --- | --- | --- |
| ide | the editor process | `.runyte/standalone-<pid>.log` |
| mux | the host process | `.runyte/host.log` |
| editor | the editor process, only with `--log PATH` | that path |

Several ide editors can open one workspace, so each one writes its own file,
named with its process ID.

In `mux`, the session host writes the log, also while nothing is attached.
It records clients attaching, detaching, being refused and disconnecting. A
client never writes to it. Problems with a client's own keyboard input,
drawing or terminal setup are printed to standard error after the terminal is
restored.

Logs live in the workspace's state directory, normally `.runyte/`, and never
in a directory Git tracks.

On Linux and macOS, only you can read a log (`0600`). On Windows it has an
ACL for your account only, and must be on local NTFS. Runyte refuses to write
a log through a symlink, a hard link, or a special file such as a FIFO.

### What is recorded, and what never is

The log records:

- startup, version, workspace and shutdown
- a session starting, retiring when idle, and being stopped or killed
- clients attaching, detaching, being refused, closing, or sending broken
  messages
- language servers becoming ready, restarting and stopping
- terminals that fail to start, and programs that exit
- Git failures
- background services that stop unexpectedly
- crashes, with where they happened and, when enabled, a backtrace

It never records your keystrokes, screen contents, successful commands, edits,
or full language-server messages. At no level does the log contain your text,
selections, clipboard, typed or pasted text, terminal output, credentials,
environment variable values, or program output.

For the same reason, some records are thinner than you might expect. A failed
Git command records the exit status, but not its arguments or Git's error
text, because a failed commit's arguments contain your message. A stopped
language server records the language, but not the reason, because that can
contain the server's output. The full details are in `:notifications`,
`:lsp-status` and the interaction line.

Not recorded yet: the file watcher beyond its stopping, and a session restart
as such (it shows as a stop and a start).

<a id="bounds"></a>

### Log size and rotation

- A log grows to at most 4 MiB. Then it is renamed with `.1` at the end and a
  new one starts, so a log never takes more than about 8 MiB.
- When an ide editor starts, it keeps the logs of the four most recent ide
  editors that have exited, and deletes older ones. Logs of running editors
  are never deleted.
- Logging never makes Runyte wait for the disk. If records arrive faster than
  they can be written, some are dropped, and a later record says how many.
- On exit and after a crash, Runyte writes what it can for a short time, and
  never hangs.

<!-- navigation -->
[Contents](README.md) · [Previous: Bindable action reference](actions-reference.md) · [Next: Migrating to 0.5](migrating-to-0.5.md)
