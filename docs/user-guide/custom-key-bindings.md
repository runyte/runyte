## Custom key bindings

You can change almost any key in Runyte: move it, remove it, or make it do something
else. Your keys live in the `key-tables` section of the [configuration
file](configuration.md#where-the-configuration-lives), and what applies to all of
them, such as the preset and the variables, in the `keys` section. Mouse gestures
are in `pointer`. You write these by hand. The settings page can only choose the
preset.

<a id="bind-rebind-or-a-macro"></a>
#### bind, a variable or a macro?

There are three ways to change what a key does:

| | What it does | Use it to |
| --- | --- | --- |
| `bind` | Gives a key something to do | Add, change or remove a key. This is the one you need most of the time. |
| A variable | Gives other keys to a name the preset's keys are written with | Move a whole menu, such as every key that starts with the leader, without listing its keys |
| A macro | Makes a key press other keys | Repeat something you already type by hand |

Here is one of each:

```yaml
keys:
  variables:
    Leader: Ctrl-x                 # a variable: Space g g is now Ctrl-x g g
key-tables:
  text-normal:
    bind:
      Alt-j: join-lines            # bind: this key runs this action
      F7: { macro-keys: "xd" }     # a macro: the same as typing x and then d
```

`bind` is in a **table**, here `text-normal`, which says where the key works. A macro
also goes under `bind`, because you still say which key starts it.

If both would work, choose an action instead of a macro. An action does the same
thing whatever your keys are, and a macro changes when you change the keys it
presses.

| Part | What is in it |
| --- | --- |
| [Basics](key-binding-basics.md) | Choose a preset, change and move keys, write macros. Enough for most people. |
| [Syntax](key-binding-syntax.md) | Every word you can write, and why a key does what it does |
| [Advanced](key-binding-advanced.md) | Keys that run several steps, and modes and presets of your own |
| [Key binding reference](key-binding-reference.md) | Every setting, mode and buffer type, the control tables of prompts and menus, mouse gestures, and both presets in full |
| [Action reference](actions-reference.md) | Every action you can bind |

Upgrading a configuration from 0.5? See [Migrating to 0.6](migrating-to-0.6.md). From
an earlier version, start with [Migrating to 0.5](migrating-to-0.5.md).

<!-- navigation -->
[Contents](README.md) · [Previous: Configuration](configuration.md) · [Next: Basics](key-binding-basics.md)

<!-- moved sections: links from before the chapter was split -->

**Moved from this chapter**

- <a id="quick-examples"></a>[Bind](key-binding-basics.md#bind)
  - <a id="open-the-finder-with-ctrl-p"></a>[Bind](key-binding-basics.md#bind)
  - <a id="run-several-actions-from-one-key"></a>[Several actions](key-binding-basics.md#several-actions)
  - <a id="make-a-key-do-nothing"></a>[Remove or move one key](key-binding-basics.md#remove-or-move-one-key)
  - <a id="move-a-built-in-key-or-menu"></a>[Move a whole menu](key-binding-basics.md#move-a-whole-menu)
- <a id="how-key-bindings-work"></a>[How it works](key-binding-syntax.md#how-it-works)
- <a id="the-keys-section"></a>[The keys section](key-binding-reference.md#the-keys-section)
- <a id="changing-the-leader-and-window-keys"></a>[Leaders](key-binding-basics.md#leaders)
- <a id="moving-default-bindings"></a>[Move a whole menu](key-binding-basics.md#move-a-whole-menu)
- <a id="binding-actions"></a>[Specification](key-binding-syntax.md#specification)
- <a id="key-binding-recipes"></a>[Recipes](key-binding-basics.md#recipes)
  - <a id="sort-the-selected-lines"></a>[An action with an argument](key-binding-basics.md#an-action-with-an-argument)
  - <a id="switch-to-a-particular-theme"></a>[Recipes](key-binding-basics.md#recipes)
  - <a id="open-a-file"></a>[Recipes](key-binding-basics.md#recipes)
  - <a id="select-a-line-and-start-typing-at-its-end"></a>[Recipes](key-binding-basics.md#recipes)
  - <a id="open-the-action-list-with-f2"></a>[Recipes](key-binding-basics.md#recipes)
  - <a id="open-the-navigator-with-f9-everywhere-terminals-included"></a>[Where a key works](key-binding-basics.md#where-a-key-works)
  - <a id="copy-and-keep-the-selection"></a>[Recipes](key-binding-basics.md#recipes)
- <a id="named-modes-and-buffer-types"></a>[Named modes and buffer types](key-binding-advanced.md#named-modes-and-buffer-types)
  - <a id="your-own-modes"></a>[Named modes and buffer types](key-binding-advanced.md#named-modes-and-buffer-types)
  - <a id="how-null-and-inheritance-combine"></a>[How null and inheritance combine](key-binding-advanced.md#how-null-and-inheritance-combine)
  - <a id="merging-and-reloading"></a>[Rules for modes](key-binding-advanced.md#rules-for-modes)
  - <a id="the-presets-modes"></a>[Runyte modes](key-binding-syntax.md#runyte-modes)
  - <a id="lists"></a>[Overlay lists and merge reviews](key-binding-reference.md#overlay-lists-and-merge-reviews)
- <a id="sharing-binding-tables"></a>[Sharing binding tables](key-binding-advanced.md#sharing-binding-tables)
- <a id="replacing-a-menu-in-one-mode"></a>[Replacing a menu in one mode](key-binding-basics.md#replacing-a-menu-in-one-mode)
- <a id="mode-properties"></a>[Mode properties](key-binding-reference.md#mode-properties)
  - <a id="motions"></a>[`motions`](key-binding-reference.md#motions)
  - <a id="selection-extent"></a>[`selection-extent`](key-binding-reference.md#selection-extent)
  - <a id="vim-style-properties"></a>[Vim-style properties](key-binding-reference.md#vim-style-properties)
- <a id="submodes-and-completion-programs"></a>[Submodes and completion programs](key-binding-advanced.md#submodes-and-completion-programs)
  - <a id="an-operator-like-vims-d"></a>[An operator like Vim's `d`](key-binding-advanced.md#an-operator-like-vims-d)
  - <a id="carrying-a-count-and-register-into-a-submode"></a><a id="text-objects-counts-and-registers"></a>[Text objects, counts and registers](key-binding-advanced.md#text-objects-counts-and-registers)
  - <a id="when-after-each-runs"></a><a id="what-happens-after-each-key"></a>[What happens after each key](key-binding-advanced.md#what-happens-after-each-key)
  - <a id="when-a-submode-stops-working"></a>[When a submode stops working](key-binding-advanced.md#when-a-submode-stops-working)
  - <a id="what-makes-a-mode-a-submode"></a><a id="submode-details"></a>[Submode details](key-binding-reference.md#submode-details)
  - <a id="after-each-details"></a>[after-each details](key-binding-reference.md#after-each-details)
- <a id="mode-entry-and-conditional-programs"></a>[Mode entry and conditional programs](key-binding-advanced.md#mode-entry-and-conditional-programs)
  - <a id="temporary-modes"></a>[Temporary modes](key-binding-advanced.md#temporary-modes)
  - <a id="counted-insertion"></a>[Counted insertion](key-binding-reference.md#counted-insertion)
  - <a id="how-programs-are-checked"></a>[How programs are checked](key-binding-reference.md#how-programs-are-checked)
- <a id="action-sequences"></a>[Action sequences](key-binding-advanced.md#action-sequences)
  - <a id="selection-and-mode-steps"></a>[Selection and mode steps](key-binding-advanced.md#selection-and-mode-steps)
  - <a id="arguments-instead-of-prompts"></a>[Arguments instead of prompts](key-binding-advanced.md#arguments-instead-of-prompts)
  - <a id="steps-after-a-prompt"></a>[Steps after a prompt](key-binding-advanced.md#steps-after-a-prompt)
  - <a id="what-has-to-come-last"></a>[What has to come last](key-binding-advanced.md#what-has-to-come-last)
  - <a id="when-a-step-fails"></a>[When a step fails](key-binding-advanced.md#when-a-step-fails)
  - <a id="counts"></a>[Counts](key-binding-advanced.md#counts)
  - <a id="undo"></a>[Undo](key-binding-advanced.md#undo)
- <a id="per-step-count-register-and-motion-selection"></a>[Options for one step](key-binding-advanced.md#options-for-one-step)
  - <a id="continue-on-failure"></a>[`continue-on-failure`](key-binding-reference.md#continue-on-failure)
  - <a id="extend"></a>[`extend`](key-binding-reference.md#extend)
  - <a id="exclusive"></a>[`exclusive`](key-binding-reference.md#exclusive)
  - <a id="options-in-shared-tables"></a>[Programs in shared tables](key-binding-reference.md#programs-in-shared-tables)
- <a id="removed-bundled-mode-actions"></a>[Removed bundled mode actions](migrating-to-0.5.md#removed-bundled-mode-actions)
- <a id="programs-in-lists-and-merge-reviews"></a>[Programs in lists and merge reviews](key-binding-reference.md#programs-in-lists-and-merge-reviews)
- <a id="prompts-menus-and-other-controls"></a>[Prompts, menus and other controls](key-binding-reference.md#prompts-menus-and-other-controls)
  - <a id="the-owners"></a>[The control tables](key-binding-reference.md#the-owners)
  - <a id="the-leader-in-menus"></a>[The leader in controls](key-binding-reference.md#the-leader-in-menus)
  - <a id="completion"></a>[Completion](key-binding-reference.md#completion)
  - <a id="menus"></a>[Menus](key-binding-reference.md#menus)
  - <a id="confirmations"></a>[Confirmations](key-binding-reference.md#confirmations)
  - <a id="prompts"></a>[Prompts](key-binding-reference.md#prompts)
  - <a id="pickers"></a>[Pickers](key-binding-reference.md#pickers)
  - <a id="session-navigation"></a>[Session navigation](key-binding-reference.md#session-navigation)
  - <a id="plugin-input"></a>[Plugin input](key-binding-reference.md#plugin-input)
  - <a id="small-controls"></a>[Small controls](key-binding-reference.md#small-controls)
  - <a id="the-desktop-window"></a>[The desktop window](key-binding-reference.md#the-desktop-window)
  - <a id="pane-previews"></a>[Pane previews](key-binding-reference.md#pane-previews)
- <a id="mouse-gestures"></a>[Mouse gestures](key-binding-reference.md#mouse-gestures)
  - [Pointer regions](key-binding-reference.md#pointer-regions)
  - [Writing a gesture](key-binding-reference.md#writing-a-gesture)
  - <a id="gesture-groups"></a>[Which entry decides](key-binding-reference.md#which-entry-decides)
  - <a id="which-gesture-wins"></a>[Which gesture wins](key-binding-reference.md#which-gesture-wins)
- <a id="how-bindings-are-resolved"></a>[From the preset to your keys](key-binding-syntax.md#from-the-preset-to-your-keys)
- <a id="complete-examples"></a>[Complete examples](key-binding-advanced.md#complete-examples)
  - <a id="runytes-keys-with-a-few-changes"></a>[Runyte's keys with a few changes](key-binding-advanced.md#runytes-keys-with-a-few-changes)
  - <a id="vims-keys-with-a-few-changes"></a>[Vim's keys with a few changes](key-binding-advanced.md#vims-keys-with-a-few-changes)
  - <a id="how-a-preset-is-put-together"></a>[What d w does in the Vim preset](key-binding-advanced.md#what-d-w-does-in-the-vim-preset)
- <a id="the-vim-preset-in-full"></a>[The Vim preset in full](key-binding-reference.md#the-vim-preset-in-full)
- <a id="the-runyte-preset-in-full"></a>[The Runyte preset in full](key-binding-reference.md#the-runyte-preset-in-full)
- <a id="without-the-built-in-keys"></a>[Without the built-in keys](key-binding-advanced.md#without-the-built-in-keys)
  - <a id="what-goes"></a>[What goes and what stays](key-binding-advanced.md#what-goes-and-what-stays)
  - <a id="what-stays"></a>[What goes and what stays](key-binding-advanced.md#what-goes-and-what-stays)
  - <a id="a-way-out-is-required"></a>[A way out is required](key-binding-advanced.md#a-way-out-is-required)
- <a id="configured-macros"></a>[Macros](key-binding-basics.md#configured-macros)
  - <a id="macro-files"></a>[A file for each macro](key-binding-basics.md#a-file-for-each-macro)
  - <a id="saving-and-copying-recordings"></a>[Keep a macro you recorded](key-binding-basics.md#keep-a-macro-you-recorded)
- <a id="discovering-actions-and-bindings"></a>[Finding the name of an action](key-binding-basics.md#finding-the-name-of-an-action)
  - <a id="exporting-your-keymap"></a>[Exporting your keymap](key-binding-advanced.md#exporting-your-keymap)
- <a id="limits-and-errors"></a>[Limits and errors](key-binding-reference.md#limits-and-errors)
- <a id="remembered-verification"></a>[Remembered verification](key-binding-reference.md#remembered-verification)
- <a id="upgrading-to-05"></a>[Upgrading to 0.5](migrating-to-0.5.md#upgrading-to-05)
- <a id="action-name-migration"></a>[Action name migration](migrating-to-0.5.md#action-name-migration)
