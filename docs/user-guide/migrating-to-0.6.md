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
read the directory. If it is still there and has `.yaml` files, Runyte tells
you once each time it loads the configuration.

Move what the files hold into the `keys` section of your configuration file,
or into a [preset of your own](key-binding-advanced.md#presets-of-your-own) in
`presets.d/`. Then delete the directory. When two files set the same key, keep
the one from the file that came last in name order, since that is the one
0.5 used.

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

<!-- navigation -->
[Contents](README.md) · [Previous: Migrating to 0.5](migrating-to-0.5.md) · [Next: Project layout](project-layout.md)
