## Plugins

A plugin is a separate program that Runyte starts and talks to over stdin and
stdout. You can write one in any language, such as Python, JavaScript, Rust or
C. A plugin can add a command that changes your text. It can also be a whole
application inside Runyte, such as a remote file browser or a media player,
with its own lists, menus and forms.

There is no plugin store and no automatic discovery. A plugin runs only when
you enable it in your configuration. It runs with your permissions, without a
sandbox, so only enable programs you trust.

The [plugin guide](../plugins.md) is the full reference. It covers
installing and configuring plugins, command names, errors, limits and the
stable API.

#### Try it

The guide's first example adds an `uppercase` command.

1. Copy [uppercase.py](../plugins/uppercase.py) and
   [application.py](../plugins/application.py) into one directory. Python 3.10
   or newer is enough.
2. Add this to your configuration, with your own absolute paths:

   ```yaml
   plugins:
     - id: case
       enabled: true
       api: runyte-1
       runyte: ">=0.3.0, <0.7.0"
       executable: /absolute/path/to/python3
       args: [/absolute/path/to/plugins/uppercase.py]
       capabilities: [text, selections]
   key-tables:
     text-normal:
       bind:
         F12: plugin.case.uppercase
   ```

3. Run `:config-reload`.
4. Select some text and press `F12`, or type `::uppercase`. The selection is
   upper-cased.
5. Press `u`. The whole change is undone in one step.

### Using plugins

| Key or command | Action |
| --- | --- |
| `::` | Open the command palette with only plugin commands |
| `:plugins` | Open the plugin manager |
| `:plugin-stop <id>` | Stop a plugin, or cancel its pending restart |
| `:plugin-restart <id>` | Start a plugin again once it has cleaned up |
| `Tab` in a plugin's list | Actions from that plugin |

Every plugin command has a full name, `:plugin.<id>.<command>`, that always
works. A plugin can also offer a short name after `::`, such as `::time` from
the ru-time plugin. If two plugins claim the same short name, it is turned off
for both and `:notifications` reports the conflict. The name comes back once
only one of them is running. Press `Backspace` over the second colon to return
to the ordinary palette.

### Binding keys to plugin commands

You bind a plugin command in a key table by its full name without the colon,
like any other action. Use `arg` for the text you would type after the name in
the palette:

```yaml
key-tables:
  text-normal:
    bind:
      F12: plugin.case.uppercase
      F11: { action: plugin.notes.open, arg: inbox }
```

Runyte looks the command up when you press the key, so your configuration
loads whether or not the plugin runs. While the plugin isn't running, the key
says why on the message line and does nothing else - no other key's action
runs in its place. The key hints and help mark it as unavailable.

| Rule | Detail |
| --- | --- |
| Name | The full name, `plugin.<id>.<command>`. A short name after `::` is refused, because the plugin chooses it and it can change. |
| Tables | Tables read in Normal and Select. Typing tables, lists and the control tables of prompts and menus refuse plugin commands. |
| Steps | A plugin command must be the last step, as in `[select-line, plugin.case.uppercase]`. |
| Default keys | A table entry for a command turns off the key the plugin offers for it, and the `Enter` of its main action. |

The older form, `plugins[].bindings`, still works. It is how a command of a
plugin's own list gets a key that applies only in that list. The [plugin
guide](../plugins.md#binding-plugin-commands) has every rule.

The plugin manager (`:plugins`) lists configured, disabled and failed
plugins. Select one to see what it may do, its running jobs and its errors.
`Enter` offers to stop or restart it. A restart doesn't repeat earlier
actions. Stopping a plugin keeps its open lists readable and its unsaved
documents editable. In `mux`, plugins keep running while you are detached.

### What plugins can do

A plugin command can read the buffer and selections it was run on and
replace text, as one step you can undo. Plugins run in the background. If you
change the text before the plugin answers, its result is refused.

A plugin can show its own list in a pane, with a `Tab` menu of actions. The
menu can depend on the selected rows. For example, a database browser can
offer Connect for a disconnected database and Disconnect for a connected one.
A plugin can also open read-only documents of up to 8 MiB and 250,000 lines,
which you can scroll, search and copy.

A plugin can ask for text, offer a list to choose from, or show a form.
Secret fields are masked. A pasted value with a line break or another control
character is refused, so a stray newline can't submit a form. Path fields
complete local paths with `Tab`, starting at the workspace root.

A plugin can create unsaved documents and save them. Remote documents, for
example over SFTP, edit like ordinary files, with highlighting, and saving
uploads them. When the server can't promise a safe overwrite, Runyte asks you
first. `:diff-remote` compares your edits with a fresh copy from the server.
`:reload` fetches a fresh copy and can keep your edits on top of it.

A plugin can also run jobs and helper programs, show notifications, open a
terminal, a web page or a file in its usual application, and save small
preferences for the workspace. The [application
guide](../plugins/applications.md) covers each of these.

A plugin doing ongoing work, such as playing music, holds an **activity**.
An activity keeps the persistent session from stopping, and
`:service-health` and the session manager show it. To quit while one runs,
stop the plugin in `:plugins` first, or `:detach` in `mux` to leave it
running. `:q!` doesn't skip this check.

### Example applications

The [application guide](../plugins/applications.md) has runnable examples:

| Example | What it shows |
| --- | --- |
| [SFTP browser and editor](../plugins/applications.md#sftp-browser-and-editor) | Remote files over SSH |
| [FTP/FTPS browser and editor](../plugins/applications.md#ftp-and-ftps-browser-and-editor) | The same workflow over standard-library FTP/FTPS |
| [Local media controller](../plugins/applications.md#local-media-controller) | Audio and video playback through mpv |
| [Todo showcase](../plugins/todo/README.md) | Matching Python, Rust, and C task-list applications |
| Task list, local file manager, document, memory provider, background jobs | Other runnable examples in the guide |

The SFTP browser checks SSH host keys and uses your identity files or SSH
agent. Run `::sftp .` with its documented profile, press `Enter` to open a
file, and `:write` to save it back.

The FTP browser uses certificate-checked FTPS by default. Plain FTP has to be
chosen in the profile, and is labelled as such. Credentials come from a
private file.

Both browsers can download, upload, make directories, rename and delete. Each
of these asks you to confirm in Runyte before anything changes. Files up to
8 MiB are supported.

The media controller plays audio and video from the workspace through mpv,
with a playlist. Playback goes on while you are detached, and keeps the
session running until you pause. The [service adapter
guide](../plugins/media-services.md) covers Spotify and YouTube.

<!-- navigation -->
[Contents](README.md) · [Previous: MCP server](agent-access-to-workspace-context.md) · [Next: Configuration](configuration.md)
