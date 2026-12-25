# Runyte user guide

This guide takes you from the first launch of Runyte to customizing it to your liking.
Read "Getting started" first - after that you can already use Runyte for real
work, and come back to the other chapters when you need them.

The same chapters are on [runyte.com](https://runyte.com/), in the repository,
and inside the editor: type `:help guide`. For a short project overview, see
the [main README](../../README.md).

## Contents

**Getting started**

- [Overview - What Runyte is and what it can do](overview.md)
- [Install and run - Installing, updating, and starting Runyte](install-and-run.md)
- [First steps - A short hands-on walkthrough](first-steps.md)
- [The screen - Panes, status line, messages, help, and mouse](the-screen.md)

**Editing**

- [Key bindings - Editing, Insert mode, search, text objects, macros](key-bindings.md)
- [The Vim-style preset - Vim keys on top of Runyte](vim-preset.md)

**Working in Runyte**

- [Files and buffers - Finder, file explorer, directory tree, comparisons](files-and-buffers.md)
- [Panes - Splits, floating panes, zen and fullscreen](panes.md)
- [Terminals - Terminal sessions inside Runyte](terminals.md)
- [Git - Status, staging, branches, history, pull and push](git.md)
- [Language support - Syntax highlighting, Markdown, language servers](language-support.md)

**Sessions and agents**

- [Workspaces and persistent sessions - The editor, ide, and mux run modes](workspaces-and-persistent-sessions.md)
- [MCP server - Giving AI agents access to your workspace](agent-access-to-workspace-context.md)
- [Agent review - Reading an agent's changes while it works](agent-review.md)
- [Plugins - Extending Runyte with external programs](plugins.md)

**Make it yours**

- [Configuration - The configuration file and every setting](configuration.md)
- [Custom key bindings - Change any key, from one shortcut to a whole keymap](custom-key-bindings.md)
  - [Basics - Presets, your own keys, moving keys, the leader and macros](key-binding-basics.md)
  - [Syntax - Every word you can write, and how modes work, with diagrams](key-binding-syntax.md)
  - [Advanced - Programs, submodes, and modes and presets of your own](key-binding-advanced.md)
  - [Key binding reference - Every setting, mode and buffer type, and both presets in full](key-binding-reference.md)
  - [Action reference - Every action you can bind](actions-reference.md)
- [Themes - Built-in and custom themes](themes.md)

**Reference**

- [Commands - The command palette and every `:` command](commands.md)
- [Diagnostics and logging - The diagnostic log](diagnostics-and-logging.md)
- [Migrating to 0.5 - Configuration changes and compatibility](migrating-to-0.5.md)
- [Migrating to 0.6 - What changed in key configuration, and what to write instead](migrating-to-0.6.md)
- [Project layout - How the source code is organised](project-layout.md)
- [License](license.md)

## Maintaining the guide

These chapters are the authoritative guide for the repository, embedded `:help`,
and runyte.com. The Contents list above defines their
assembly order, and an indented entry belongs to the chapter above it. Keep chapter
headings and anchors stable. Links may point directly to another chapter.
Run `python3 contrib/check_user_guide.py` from the repository root to check
chapter navigation and local links.
The website importer reads this checkout. Do not hand-edit imported website data.

Related references: [installation](../../INSTALLATION.md), [plugins](../plugins.md),
[MCP](../mcp.md), and [FAQ](../faq.md).
