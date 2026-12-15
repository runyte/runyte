## Migrating to 0.6

Runyte 0.6 changes where your keys can be. This page lists each change and
what to write instead. If you upgrade from a version before 0.5, follow
[Migrating to 0.5](migrating-to-0.5.md) first.

A change here never stops Runyte from starting. Runyte reports what it no
longer reads in the `Key bindings` notification and loads the rest of your
configuration.

### `keybinds.d/` is no longer read

Runyte 0.5 read every `.yaml` file in a `keybinds.d/` directory beside the
configuration file and added it to your `keys` section. Runyte 0.6 doesn't
read the directory. If it is still there and has `.yaml` files, or Runyte
can't list what is in it, Runyte tells you once each time it loads the
configuration.

Move what the files hold into the `keys` section of your configuration file,
or into a [preset of your own](key-binding-advanced.md#presets-of-your-own) in
`presets.d/`. Then delete the directory. When two files set the same key, keep
the one from the file that came last in name order, since that is the one
0.5 used. A `keybinds.d` file also won over the keys written in the
configuration file itself, so where both set a key, keep the one from
`keybinds.d`.

```yaml
# 0.5: keybinds.d/normal.yaml
bind:
  normal:
    F5: save
```

```yaml
# 0.6: config.yaml
keys:
  bind:
    normal:
      F5: save
```

`:write-config` now writes your keys in the configuration file too, and
doesn't write the built-in keys as comments any more.

### Shared tables have new names

The presets' shared tables have names without `-keys`:

| 0.5 | 0.6 |
| --- | --- |
| `modal-keys` | `modal` |
| `insert-keys` | `typing` |
| `git-browser-keys` | `git-lists` |
| `git-browser-visual` (Vim preset) | `git-lists-visual` |

Change the name wherever you wrote it: as a table under `keys.bind` or
`modes`, in `inherits` and `use-bindings`, in `buffer-types`, in `mode-enter`
and in an `if: {mode: ...}` condition. Runyte leaves out a table under an old
name, and an `inherits` or `use-bindings` that names one, and tells you the
new name. In the other places the old name is a mistake like any unknown
mode, and the message adds the new name.

`modal`, `typing`, `git-lists` and `git-lists-visual` are now the names of
built-in tables. If you declared a mode of your own with one of these names,
rename it first. Otherwise your declaration changes the built-in table, and
its keys work in every mode that inherits it. Runyte doesn't report this.

```yaml
# 0.5
keys:
  bind:
    modal-keys:
      F9: open-navigator
```

```yaml
# 0.6
keys:
  bind:
    modal:
      F9: open-navigator
```

<!-- navigation -->
[Contents](README.md) · [Previous: Migrating to 0.5](migrating-to-0.5.md) · [Next: Project layout](project-layout.md)
