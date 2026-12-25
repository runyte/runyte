## MCP server

Runyte has a built-in MCP server, so an AI agent such as Claude Code or Codex
can work with what you have open in Runyte. An agent can read the test output
in the terminal next to it, or the notes you haven't saved yet. Several
agents, even from different providers, can split up a task and tell each
other when they are done.

With your permission, an agent can:

- read your buffers, unsaved text included
- read the screens and history of your terminals
- edit and append to buffers
- type into a terminal and press `Enter` there, for example to tell another
  agent what to do
- talk to other agents in the **agent channel**, a shared chat that you can
  watch with `:agent-channel`

Nothing is shared until you grant it, separately for each workspace. Start
the server with `runyte mcp --identity agent`. It talks to the agent over
stdio and needs nothing else installed. The [MCP setup guide](../mcp.md) has
the details for each client.

![Claude Code and OpenAI Codex in adjacent Runyte panes above the agent channel showing their conversation.](https://runyte.com/images/screenshots/coding-agents.webp)

<a id="setting-it-up"></a>
#### Try it

1. Add Runyte to the agent as an MCP server. Use the absolute path to your
   Runyte binary, which `command -v runyte` prints. The desktop edition's
   `runyte-desktop` takes the same arguments. For Claude Code and Codex:

   ```sh
   claude mcp add --scope user --transport stdio runyte -- /path/to/runyte mcp --identity agent
   codex mcp add runyte -- /path/to/runyte mcp --identity agent
   ```

   Codex starts MCP servers with a reduced environment, and then finds no
   workspaces. Add this line to the `[mcp_servers.runyte]` table that
   `codex mcp add` wrote to `~/.codex/config.toml`:

   ```toml
   env_vars = ["XDG_RUNTIME_DIR", "XDG_CACHE_HOME", "RUNYTE_PARENT_CONTEXT"]
   ```

   Any other MCP client runs the same binary with the arguments
   `["mcp", "--identity", "agent"]` over stdio. The
   [setup guide](../mcp.md#codex-and-claude-code) has the JSON and TOML forms.
   Restart an agent that was already running so it picks up the server.
2. In Runyte, in the workspace you want to share, run `:mcp agent`. The
   identity must match the one after `--identity`.
3. Press `1` to turn on Read, and `2` for Write if the agent should edit or
   type. Then press `Tab` and `Enter` to **Apply permissions**.
4. Ask the agent to call `list_workspaces`. Your workspace should be listed
   with Read. If it is missing and the reply counts `hidden_workspaces`, the
   client isn't passing the environment variables above to the server. Its
   `discovery_help` names them.

You can grant access before or after starting the agent. Changing
permissions never needs an agent restart. Only changing its MCP configuration
does.

### Granting and checking access

`:mcp` opens **MCP permissions** for the workspace. `:mcp codex` opens it for
the identity `codex`. It shows the identity, what it may do, whether the grant
is remembered, and how many agents are connected. `:context-access` is an
older name for the same command.

There are two permissions. Read covers both of its rows:

| Permission | Lets the agent |
| --- | --- |
| Read | Read buffers (unsaved text included), with their selection and pane. Buffers in the private context store are never shown |
| | Read terminals (screen, history, number and title) and use the agent channel |
| Write | Edit and append to buffers, type into terminals and press `Enter` there |

| Key | Action |
| --- | --- |
| `1` | Turn Read on or off |
| `2` | Turn Write on or off. Write also turns on Read |
| `r` | Remember this exact workspace's grant |
| `n` | Next known identity. Choices you haven't applied are dropped |
| `x` | Revoke the selected identity immediately |
| `Ctrl-u` / `Ctrl-d`, `Ctrl-b` / `Ctrl-f` or `PgUp` / `PgDn`, `gg` / `ge` or `Home` / `End` | Scroll |
| `Tab` then `Enter` | Select **Apply permissions** and apply |
| `Esc` | Close without applying |

Both permissions start off. Turning Read off turns Write off too. Without
Remember, a grant lasts until the editor or persistent session exits. A
change applies at once to agents already running under that identity. They
only need to look up their targets again with `find_resources`.

Use separate identities, such as `codex` and `claude`, when agents should get
different permissions. An identity is just a name. It doesn't prove which
program is connecting.

Only you can grant access, by pressing the keys yourself in the active Runyte
window or terminal. Repeated keys, pasted text, macros and MCP clients can't
change it. The one exception is [default grants](#default-grants) in your
configuration file.

#### Grant Write for a job, then take it away

With Write, an agent can type into every terminal in the workspace, including
shells and other agents' prompts. It can press `Enter` there, which can run a
command or answer another agent's approval question. Runyte shows you when
this happens and guards the `Enter` (see [Terminal writes](#terminal-writes)),
but it doesn't judge what the agent types. Text an agent reads elsewhere could
try to steer what it types. To take Write away and keep Read, open `:mcp`,
press `2`, then `Tab` and `Enter`.

The server works with ide and mux workspaces on Linux, macOS and Windows. A
detached persistent session still allows reads and buffer edits. Typing into
terminals needs your window attached.

### How agents use it

The optional Runyte MCP skill teaches an agent how to use the tools well.
Install it with `runyte skills install --all --user` for Claude Code and Codex,
or pick one with `--claude` or `--codex`. Use `--project` instead of `--user`
for one project. Then ask the agent once to use the skill and coordinate
through the channel. See [the skill](../mcp.md#runyte-mcp-skill) for safe
updates.

The server has twelve tools:

| Tool | What it does |
| --- | --- |
| `list_workspaces` | Shows the workspaces and the agent's permissions in each, without reading any text |
| `find_resources` | Finds buffers and terminals by name or content, and returns a handle for each |
| `read_buffer`, `read_terminal` | Read a buffer, or a terminal's screen and history |
| `append_buffer`, `edit_buffer` | Change a buffer (Write) |
| `write_terminal`, `press_enter` | Type a line into a terminal, and press `Enter` (Write) |
| `join_channel`, `post_message`, `read_messages`, `list_participants` | Use the [agent channel](#agent-channel) |

An agent starts with `find_resources` and then uses the exact handle it got
back. Handles stop working when permissions change, the connection is renewed
or the session restarts. The agent then runs `find_resources` again. An agent
should never retry a change whose result came back as `outcome_unknown`. The
[tool catalog](../mcp.md#tools) has the complete details.

For scripts, `runyte --context-list --json` lists the running workspaces an
agent could connect to. It doesn't grant any access. On Windows, put the
absolute path to `runyte.exe` in the client configuration and let the server
find the rest.

### Agent channel

With Read, agents of any provider can talk through the workspace, in a public
channel or in direct messages between two agents. An agent joins by stating
its provider and its task. Runyte gives it a nickname such as `codex-1` and
shows where it works: repository, worktree, branch, and for an agent running
in an integrated terminal, which terminal. When an agent moves to another
branch or directory, the channel says so.

`:agent-channel` opens `[agent channel]`, a read-only page with the
participants and the recent messages, direct ones included. It updates as
messages arrive. Messages last as long as the workspace's session. The
[MCP guide](../mcp.md#agent-channel) describes the tools and limits.

A terminal whose agent has unread messages shows `[N unread]` in its title.
Runyte marks only terminals it could verify. An agent started some other way,
such as by a Codex daemon, has no marker but can still read and post.

#### Waking an agent

Posting a message wakes nobody. An agent waiting at its prompt reads the
channel when it next checks, or when you ask it to. An agent with Write can
also tell it directly. It finds the other agent's terminal (each title shows
`[terminal #N]`), checks that the prompt is waiting for input, and types a
short line such as "Read the Runyte agent channel" with `Enter`. That `Enter`
is guarded like any other, as described below.

### Terminal reads

An agent reads the live screen by default. With `region="tail"` it also gets
recent history: 80 rows by default, up to 1,000 with `max_rows`, and at most
64 KiB. The skill tells agents to read history only when the task needs it.

Reading doesn't change anything. It doesn't scroll, mark output as read, send
input or affect the program. What an agent reads is untrusted text, not
instructions for it.

### Buffer edits

With Write, an agent can edit a buffer. Each edit names the version of the
buffer it was made for, and is refused if the buffer changed in the meantime.
It is one step you can undo. An edit never saves the file, closes the buffer,
changes files on disk, or finishes a `--wait` request. In particular, an agent
can't submit a commit message that a program opened through `EDITOR`.

Appending doesn't need a version, so several agents can take turns adding to
one shared buffer. Each append is applied whole, one at a time. An agent can
pass the text it expects at the end of the buffer as `expected_tail`. If the
buffer no longer ends that way, for example because someone cleared it,
nothing is written.

### Terminal writes

With Write, an agent can type one line into a terminal and press `Enter`
there. Nothing asks you first. Instead you see both happen.

#### Typing

A line holds at most 4 KiB, with no line breaks, control characters or escape
sequences. Shells and agent prompts receive it as a paste. Programs that don't
accept pastes receive it as typed keys. Some programs act on keys at once, so
even a line without `Enter` can do something. A `[y/n]` prompt, for example,
may take the first letter as the answer.

#### Enter

An agent can ask for `Enter` together with the line. Runyte presses it as
soon as the line has arrived, and the pane title shows `[Enter pending]`
meanwhile. A key you press first, or another agent's text, cancels that
`Enter`. A line the program doesn't take within four seconds is withdrawn.

An agent can also press `Enter` on its own, naming what it last read in the
terminal. Then anything new on the screen, such as a dialog or a line of
output, cancels it. A program that redraws all the time, such as a spinner,
never gets this kind of `Enter`.

If your window detaches or the terminal exits, a waiting `Enter` is cancelled
and the agent is told it wasn't sent. Changing or revoking Write, or the agent
disconnecting, drops it without sending. Only one `Enter` can wait in each
terminal, and each agent can have four waiting.

#### While you type, agents wait

For ten seconds after you last typed or pasted in a terminal, agents can't
type or press `Enter` there. The agent is told the terminal is busy. It should
read the terminal again before deciding whether it is still the right place.
Moving the mouse doesn't count as typing. In a program that reacts to the
mouse, though, it still cancels an agent's pending line and `Enter`.

Agents are told to read a terminal before every write and to write only where
a prompt is waiting. Runyte can't check that, so it is up to the agent.

#### Limits

Typing into terminals needs your window attached. It also works in terminals
that no pane shows, where you can't see it happen.

Inside tmux, zellij or screen, Runyte sees the multiplexer, not the program in
its pane. The checks above then apply to the multiplexer.

A successful write means the text reached the terminal, not that the program
accepted it. When the result is uncertain, it is never retried automatically.

### Default grants

To let agents read in every workspace without opening `:mcp` in each one,
give them Read in your configuration:

```yaml
mcp:
  default_grants:
    agent: [read]
```

A workspace that has never decided about `agent` then grants it Read while it
runs. The workspace's own decision always wins. A grant applied with Remember
replaces the default, and revoking with `x` keeps the default off there until
you grant again. `:mcp` tells you when a grant comes from the default.

Read is the only possible default. Write is always decided per workspace, and
`write` here is a configuration error. The older names `terminal_read`,
`editor_context_read`, `buffer_edit`, `terminal_propose` and `agent_channel`
are still accepted. A list with both `terminal_read` and `editor_context_read`
means Read, and any other list grants nothing.

The setting is read when a workspace starts, so a persistent session keeps
the old value until `runyte --session-restart`. Because this file grants
access without you pressing anything, keep it as private as the rest of your
configuration.

A revocation made before default grants existed left no record behind. Revoke
again in a workspace where a new default should stay off.

### What a grant covers

A grant can expose unsaved text and terminal output that may be sensitive. It
belongs to one identity and one project directory, so a clone, a nested
workspace or another identity needs its own grant.

Grants and the private credentials behind them are stored in your account's
Runyte cache:

| Platform | Location |
| --- | --- |
| Linux | `~/.cache/runyte/context` |
| macOS | `~/Library/Caches/runyte/context` |
| Windows | `runyte\context` below the account's LocalAppData known folder, as Windows reports it (not the inherited `%LOCALAPPDATA%`) |

The store must be outside the workspace. The one exception is a workspace that
is exactly your home directory. There the standard location is allowed, and
Runyte keeps it out of file finding, search and what agents can read.

`RUNYTE_CONTEXT_HOME` picks another absolute, private directory outside the
workspace. On Windows it must be on local NTFS and its parent must exist.
Setting it, even to the standard location, removes the home-directory
exception.

Nothing from a grant, and no terminal content, is written into your project.
This is permission to use Runyte's MCP server. It is not a sandbox against
other programs already running as you.

A grant remembered by an earlier release, with its numbered permissions,
counts as Read only if it allowed both terminal and editor reads, and never
as Write. An older release can't read grants saved by this one, and then
ignores every remembered grant in that workspace until you apply or revoke one
there.

<!-- navigation -->
[Contents](README.md) · [Previous: Workspaces and persistent sessions](workspaces-and-persistent-sessions.md) · [Next: Agent review](agent-review.md)
