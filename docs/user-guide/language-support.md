## Language support

Syntax highlighting just works. Runyte has Tree-sitter grammars for many
languages built in, so there is nothing to download or install, and a file is
highlighted as soon as you open it.

Language servers give you completion, go to definition, rename, diagnostics
and the rest. `rust-analyzer` works out of the box. Any other server needs a
few lines of configuration, and Runyte asks once per workspace before it runs
one.

### Language servers

A language server is a separate program that understands one language. Runyte
starts it in the background and asks it for completions, definitions,
diagnostics and so on. You install the server, and tell Runyte how to start it.

#### Try it

To use Marksman for Markdown:

1. Install Marksman so it is on your `PATH`.
2. Add it under `lsp` in the configuration file:

   ```yaml
   lsp:
     enable: true
     markdown:
       command: marksman
       args: ["server"]
   ```

3. Run `:config-reload`.
4. Allow language servers in this workspace: answer the prompt shown when the
   workspace first opened, or run `:lsp-trust` (see
   [Permission to run servers](#permission-to-run-servers)). A reload doesn't
   ask again.
5. Open a Markdown file and press `Space l ?`. It reports the server as ready.

#### Setting up a server

Copy-ready definitions for the servers Runyte is tested with are in
[docs/lsp/](../lsp/README.md). `:help lsp` repeats the steps above inside the
editor. A server definition has these fields:

| Field | Meaning |
| --- | --- |
| `command` | Executable name or absolute path |
| `args` | Optional list of arguments. The server is started directly, not through a shell. |
| `initialization_options` | Optional. Passed to the server as they are, as `initializationOptions` |
| `roots` | Optional list of file names that mark a project root, such as `[pyproject.toml]`. See [Server roots](#server-roots). |

The key under `lsp` is the language name Runyte also uses for highlighting:
`rust`, `python`, `swift`, `c`, `cpp`, `javascript`, `typescript`, `tsx`,
`html`, `css`, `go`, `bash`, `java`, `kotlin`, `json`, `jsonc`, `sql`, `lua`,
`c-sharp`, `zig`, `cmake`, `proto`, `make`, `ini`, `toml`, `yaml` and
`markdown`. Any other key under `lsp`, apart from `enable`, is an error.
`lsp.servers.<language>` also works, but `lsp.<language>` is preferred.

Servers can only be defined in the YAML file. `Space o o` can only turn LSP on
or off as a whole.

| Command | Effect |
| --- | --- |
| `:config-reload` | Pick up changed definitions, restarting only the languages that changed |
| `:lsp-restart [language]` | Restart a stopped server, or every server of one language. It doesn't re-read the configuration file, so use `:config-reload` after editing it. |
| `:lsp-status` (`Space l ?`) | Report which servers started or failed. `:not` keeps the full report. |
| `:service-health` | Show whether the active document has a server configured and attached |

`lsp.enable` is read at startup. After changing it, start ide-mode Runyte
again, or restart a persistent session with
`runyte --session-restart [WORKSPACE]` (with the same `--config PATH` if the
session used one).

A server that is missing, crashes or answers slowly never makes the editor
wait. You only lose its features. Diagnostics from a stopped server are
removed, and a server that fails to start shows up in `:lsp-status` and in the
notifications.

#### Permission to run servers

The first time a workspace opens with LSP enabled, Runyte asks whether
language servers may run there.

| Choice | Lasts |
| --- | --- |
| **Keep LSP disabled** (default) | - |
| **Allow LSP once** | Until the ide-mode editor or the persistent session stops |
| **Always allow LSP** | Remembered for this exact workspace |
| `Esc` | Closes the question and changes nothing. On a first visit, LSP stays off |

It asks because language servers can run project code, such as build scripts
and plugins, with your permissions. Your answer covers every configured
server and future changes to the code. It is permission to run those tools,
not a security review or a sandbox. Editing, search and highlighting work
either way.

Holding a key down or replaying a macro can't answer the question, though in
some terminals the first repeat of a held key
[counts as a press](configuration.md#held-key-speed).

`:lsp-trust` asks again, so you can change your mind. Disabling LSP there
stops the servers at once, but can't undo code they already ran. In `mux`, the
session owns the decision, so detaching and attaching again doesn't skip it.
With `lsp.enable: false` Runyte never asks.

The decisions are stored in `lsp-trust/` in Runyte's per-user cache directory,
not in `.runyte/`. Clearing the cache makes Runyte ask again. A decision
belongs to the real path of the workspace. A symlink to it shares the
decision, but a clone, another worktree or a nested workspace asks again.

If Runyte can't read or save decisions, LSP stays off, and the question
explains why and offers only **Keep LSP disabled for now** and **Allow LSP
once**. Run `:lsp-trust` again once the cache is fixed.

#### Server roots

A workspace can hold several projects in one language, such as two Rust
crates side by side, or a Python package inside a bigger repository. Runyte
starts each document's server at the root of the project the file belongs to,
so the server reads the right `Cargo.toml` or `pyproject.toml`. One server
runs per language and root.

Runyte finds the root the way Helix does. It walks up from the document's
directory to the workspace root and takes the top-most directory holding
one of the language's marker files. So a member of a Cargo workspace is served
from the Cargo workspace, not from its own crate. A document with no marker
above it, or outside the workspace, uses the workspace root.

| Language | Built-in markers |
| --- | --- |
| `rust` | `Cargo.toml`, `Cargo.lock` |
| `python` | `pyproject.toml`, `setup.py`, `poetry.lock`, `pyrightconfig.json` |
| `go` | `go.work`, `go.mod` |
| `javascript` | `package.json`, `jsconfig.json` |
| `typescript`, `tsx` | `package.json`, `tsconfig.json` |
| `swift` | `Package.swift` |
| `java` | `pom.xml`, `build.gradle`, `build.gradle.kts` |
| `kotlin` | `settings.gradle`, `settings.gradle.kts` |
| `lua` | `.luarc.json`, `.luacheckrc`, `.stylua.toml`, `selene.toml`, `.git` |
| `zig` | `build.zig` |
| `markdown` | `.marksman.toml` |
| `dockerfile` | `Dockerfile`, `Containerfile` |
| `php` | `composer.json`, `index.php` |
| `elixir` | `mix.exs`, `mix.lock` |

Other languages have no markers, and their servers run at the workspace root.
`roots` in a server definition replaces the list. Each entry is one file or
directory name, and `[]` runs the server at the workspace root.

`:lsp-status` names a server running below the workspace root with its
directory, as in `rust (tools): rust-analyzer (ready)`. A marker file you
create later takes effect after `:lsp-restart` or `:config-reload`.
Permission covers the whole workspace, so every root inside it shares one
decision.

#### What a server is asked

Runyte only asks a server for what it said it supports when it started:
hover, completion, signature help, the goto commands, references, symbols,
rename, code actions and formatting. If you ask for one the server doesn't
support, the interaction line says it is unavailable. A server that claims a
feature and then answers `Method not found` is reported as an error.

The characters that open completion and signature help also come from the
server. A server that supports them but names no characters gets `.` and `:`
for completion, and `(` and `,` for signature help. Some servers name the
closing `)` too, so in `f(g(a), b)` the popup stays open after the inner `)`.
`tests/lsp_real_servers.rs` records what each tested server does.

#### Edits from a server

Servers can't create, rename or delete files. Such parts of an edit are
reported and skipped. Files that a rename changes are opened as buffers, so
nothing is written behind your back. You save them when you are ready.

An edit must stay inside the project and match the text it was made for. If
any part doesn't, the whole edit is refused. Diagnostics for an older version
of a document are ignored.

#### Compatibility tests

Runyte is tested against real servers: Pyright (Python), SourceKit-LSP
(Swift), clangd (C and C++), typescript-language-server (JavaScript), gopls
(Go), rust-analyzer (Rust) and Marksman (Markdown). The tests run in Docker
and are not part of an ordinary `cargo test`, because the image downloads
several large toolchains:

```sh
tests/lsp/run.sh
```

They check definitions, completion, hover, signature help, references,
rename, formatting, code actions and diagnostics, as far as each server
supports them. `tests/lsp_real_servers.rs` marks each feature as tested,
advertised only, or unsupported for each server.

### Language features

| Key | Action |
| --- | --- |
| `Space l h` | Show documentation for the symbol under the cursor |
| `Space l s` / `Space l S` | Document / workspace symbols |
| `Space l d` | Diagnostics |
| `Space l r` / `Space l a` | Rename symbol / apply a code action |
| `Space l c` | Ask for completions (`Ctrl-x` in Insert mode) |
| `Space l f` / `Space l R` / `Space l ?` | Format / restart language servers / report language-server state |
| `Space l g d/D/y/r/i` | Definition / declaration / type definition / references / implementation |
| `gd` / `gD` | Go to definition / declaration |
| `gy` / `gi` | Go to type definition / implementation |
| `gr` | Go to references |
| `:format` | Format the buffer (typed equivalent of `Space l f`) |
| `Tab` | Code actions for the selection |

`Space l h` opens the documentation in a popup next to the symbol. A short
one closes on the next key, which then works as usual. When there are more
than twelve lines, the title says how much was left out, and `Enter` opens the
whole text in a read-only `[documentation]` buffer.

The goto keys jump straight to a single result. Several results open a list.
Type to filter it, move with the arrows or `Ctrl-n` / `Ctrl-p`, press `Enter`
to open a result and `Esc` to close the list.

A completion that adds an import is undone in one step, and so is a rename
across a file.

#### Completion

Three sources share one popup:

| Source | Appears | Needs |
| --- | --- | --- |
| Language server | After one of the server's trigger characters, on `Ctrl-x`, or with `Space l c` | A server |
| Path | When the text before the cursor is a directory followed by part of a name | Nothing |
| Word | When you have typed `editor.word_completion_minimum` characters of a word (3) | Nothing |

| Key | Effect |
| --- | --- |
| `Tab` | Accept |
| `Esc` | Dismiss |
| `Enter` | Always inserts a newline and dismisses the popup |

`Enter` never accepts, because the popup can open on its own after any three
letters. That way you never accept a word by accident at the end of a line.
For word completion, and in an editable explorer, `Esc` closes the popup
and returns to Normal mode in one press.

With a language server, `Ctrl-x` includes the word already before the cursor.
The popup stays active until you type a space or newline, accept, or dismiss
it. Typing narrows the list. If nothing matches, the popup hides, and comes
back when you press `Backspace`. Moving the cursor ends it.

Path completion works on any path, not only after `/`, and also when you edit
an existing path. Relative paths work from the active file's directory
and from the project root. Directories end in `/`, and accepting one offers
what is inside. A large directory shows its first few hundred names, but
typing narrows against all of them. The command palette completes paths the
same way.

Word completion offers words from every open buffer in the workspace,
including file names in open explorers. Words from the current buffer come
first, the most frequent first. A word is letters and numbers. A hyphen
between two letters stays inside, so `up-to-date` is one word. It works in
files, the scratch buffer and the commit message. Turn it off, or change how
many letters start it, with `editor.word_completion` and
`editor.word_completion_minimum` in `Space o o`.

### Syntax highlighting

Grammars are compiled into Runyte. Nothing is fetched from the network or
loaded from a grammar directory.

#### Language detection

Runyte checks, in this order: the exact file name, a known file name prefix,
the extension (in any case), and the `#!` line. Most languages are detected
by their usual extension. Some less obvious ones:

| Language name | Detected files include |
| --- | --- |
| `bash` | `.bashrc`, `.bash_profile`; `sh`, `bash`, `ebuild`, `eclass` extensions; `sh`, `bash`, `dash` shebangs |
| `cmake` | `CMakeLists.txt` |
| `make` | `Makefile`, `makefile`, `GNUmakefile` |
| `lua` | `lua` shebangs |
| `dockerfile` | `Dockerfile`, `Containerfile`, their lowercase names, dot-suffixed variants such as `Dockerfile.dev`, and `.dockerfile` / `.containerfile` |
| `kotlin` | `.kt`, `.kts` |
| `jsonc` | `.jsonc`, `tsconfig.json`, `jsconfig.json`, `devcontainer.json`, and `.devcontainer.json` |
| `xml` | `.xml`, `.svg`, `.xsd`, `.xsl`, `.xslt`, `.wsdl`, `.xaml`, `.csproj`, `.fsproj`, `.vbproj`, `.props`, `.targets`, `.resx`, and `.plist` |
| `hcl` | `.hcl`, `.tf`, and `.tfvars`, including `terragrunt.hcl` and `production.auto.tfvars` |
| `ruby` | `.rb`, `.rake`, `.gemspec`, `.ru`, `Gemfile`, `Rakefile`, `Guardfile`, `Vagrantfile`, `Brewfile`, `Podfile`, `Fastfile`, `Appfile`, `.irbrc`, and `.pryrc`; `ruby` and `jruby` shebangs |
| `php` | `.php`, `.phtml`, `.php3`, `.php4`, `.php5`, `.php7`, `.php8`, and `.phps`; `php` shebangs |
| `elixir` | `.ex` and `.exs`, including `mix.exs`, `config.exs`, and `.formatter.exs` |

Terraform's `.tf.json` files stay JSON.

#### Notes by language

| Language | Notes |
| --- | --- |
| INI | Both `;` and `#` start a comment. `toggle-comments` inserts `;`. |
| JSONC | JSON with `//` and `/* */` comments. `toggle-comments` inserts `//`, and does nothing in plain JSON. Configure its server under `lsp.jsonc`, because one under `lsp.json` doesn't attach to JSONC files. Only the file names in the detection table count as JSONC, so `.vscode/settings.json` and `tsconfig.base.json` stay JSON. A trailing comma still highlights, but some folds around it go missing. |
| Dockerfile | Commands and `RUN` heredocs are highlighted as Bash, even when `SHELL` picks another shell. Markdown fences use `dockerfile`. |
| Kotlin | Multi-dollar strings and guarded `when` branches work. Context receivers don't yet, so in `context(Logger) fun …` a function text object starts at `fun`. |
| XML | Uses its own grammar, not the HTML one. |
| HCL | Markdown fences can use `hcl` or `tf`. |
| Ruby | Local variables are told apart from method calls. In `object = Object.new; def object.greet; end`, the receiver `object` can still be coloured as a function. |
| PHP | Code inside `<?php` and `<?=` is highlighted, and so is the HTML around it, with its JavaScript and CSS. A heredoc whose label names a language, such as `SQL` or `JSON`, is highlighted in that language. PHP in a Markdown fence needs an opening `<?php`. |
| Elixir | Highlights without an Elixir install. EEx and HEEx templates are not detected as Elixir, and no Elixir language server is set up. |

Dockerfile, XML, HCL, Ruby, PHP and Elixir have no outline, folds, syntax
indentation, or function, class and parameter text objects. Selecting by
syntax tree still works.

#### Large files

In files over 128 KB, code embedded in another language, such as a fenced
block in Markdown, is not highlighted. Markdown's inline formatting counts as
embedded too. Above the limit, headings, lists and quotes keep their colours,
but emphasis, links and inline code don't. There is no other size limit on
highlighting.

#### Background parsing

Parsing runs in the background, so a big file opens at once in plain colours
and the highlighting appears a moment later, without moving the cursor or the
view. While you type, the old colours stay until the new parse is ready. If
parsing fails, the file stays editable as plain text, and `:service-health`
says why.

Outline, folds, matching brackets, text objects and syntax selection need an
up-to-date parse. Until it arrives, `Space x` commands and `mm` are dimmed and
report `Syntax is still parsing`. Editing, search, saving and language
servers don't wait.

### Rendered Markdown

Press `?` in a Markdown document to read it as a formatted page. `?` again
returns to the source. `:render` (also `:markdown`) does the same.

| Source | Rendered page |
| --- | --- |
| `**strong**` | **strong** (bold) |
| `*emphasis*` | *emphasis* (italic) |
| `~~struck~~` | crossed out |
| `# Heading` | Heading without hashes. The first level is underlined with a rule |
| `- item` | `•`, then `◦` and `▪` by depth |
| `1. item` | Keeps its number |
| `- [ ]` / `- [x]` | `☐` / `☑` |
| `> quote` | Marked in the margin with `▌` |
| `---` | A rule |
| A table | Re-aligned around `│` |
| A fenced code block | Indented, without fences |
| `[text](url)` | The text followed by its destination, underlined |
| YAML front matter | Kept without its `---` fences, in the dimmed colour |

Anything else is shown as written.

Switching keeps your place. The cursor lands on the same text in the other
form. On the page, `g f` on a link opens its destination, and `Space e` opens
the source's directory.

The page is a read-only buffer next to the document. You can search, select,
split and copy in it. It shows unsaved edits, and updates when you come back
to it after editing. Closing the document closes its page too.

Each pane remembers whether you left a document as a page or as source.
Opening the document again by name shows it the same way. Opening it at a
position, such as a search result, a diagnostic or a definition, always shows
the source.

The scratch buffer renders too while `editor.scratch_markdown` is on. Its page
is called `[rendered scratch]`.

Rendered pages wrap long lines by default. Set
`editor.always_wrap_rendered_markdown: false` to follow `editor.soft_wrap`
(`Space p s`) instead. Tables fit the pane's width, wrapping long cells inside
their column. If the pane is too narrow, the table scrolls sideways. Copying
from a table copies the cell text, without the lines and padding.

Bold and underline work in every terminal, italic in most. Each style also has
a theme colour, the `markup.*` entries in
[Syntax colours](themes.md#syntax-colours), so the difference shows even where
an attribute doesn't.

### Document preview

In the desktop window, `:preview` shows the selected text, or the whole buffer
when nothing is selected, as a formatted document. Markdown gets proportional
type, HTML and SVG are drawn as graphics, JSON is pretty-printed, and YAML
and source code are highlighted. It includes unsaved edits. In the terminal edition it
tells you it needs `--window`.

The page uses your theme's colours. Set `editor.preview_theme_colors: false`
to keep a plain light page. HTML and SVG keep their own look.

| Key | Action |
| --- | --- |
| `j` / `k`, `h` / `l`, arrow keys | Scroll |
| `gg` / `ge` | Go to the top / bottom |
| `+` / `-`, `z1` | Zoom in / out, reset |
| `Ctrl` with the mouse wheel (`Cmd` on macOS) | Zoom |
| Drag with the left button, then `y` or `Ctrl-Shift-c` | Select and copy text |
| `Esc` or `q` | Return to the source |

The preview is static. Links show where they point but don't navigate,
scripts and network access are off, and local images must be inside the
document's directory. A preview holds at most 1 MiB, so select a part of a
larger file. Run `:preview` again to refresh it.

Desktop packages include the preview. The Linux desktop archives need glibc
2.39 or newer. See the [desktop packaging guide](../../contrib/packaging/README.md),
or the [preview instructions](../../crates/runyte-preview/README.md) for a
build from source and the preview's limits.

<!-- navigation -->
[Contents](README.md) · [Previous: Git](git.md) · [Next: Workspaces and persistent sessions](workspaces-and-persistent-sessions.md)
