<div align="center">

<img src="docs/logo.svg" width="128" height="128" alt="">

# ribbondiff

Side-by-side diffs in the terminal, with curved ribbons that show where each change went.

</div>

![Two versions of a file side by side, with ribbons joining the changes](docs/diff.png)

> [!WARNING]
> ribbondiff has only been tested on macOS. It may not work correctly on Linux or Windows.

ribbondiff brings the look of [diffbandit.nvim](https://github.com/CoreyKaylor/diffbandit.nvim)
to any terminal. It is a single program that works as:

- a **pager** for git and lazygit
- an **interactive viewer** for two files or a whole repository
- a **merge tool** with three panes

Lines are aligned the way IntelliJ does it, changed words are highlighted inside changed lines,
and code has syntax colours. The default theme follows nord.nvim.

**Contents:** [Install](#install) · [Usage](#usage) · [git](#git) · [lazygit](#lazygit) ·
[Merging](#merging) · [Configuration](#configuration) · [Terminals](#terminals)

## Reading a diff

| Colour | Meaning |
| --- | --- |
| Green | added lines; the thin line on the other side is where they go in |
| Red | deleted lines; the thin line on the other side is where they were |
| Blue | changed lines, with the changed words brighter |

New and deleted files keep the same layout, with one side empty:

![A new file in green on the right, a deleted file in red on the left](docs/files.png)

## Install

You need [Rust](https://rustup.rs).

```sh
git clone https://github.com/H4ckint0sh/ribbondiff.git
cd ribbondiff
cargo install --path .
```

This puts `ribbondiff` in `~/.cargo/bin`. If git or lazygit cannot find it there, use the full
path in the settings below.

## Usage

| Command | |
| --- | --- |
| `git diff \| ribbondiff` | show any unified diff from stdin |
| `ribbondiff diff OLD NEW` | compare two files, interactive |
| `ribbondiff git [--staged]` | browse the changed files of a repository, interactive |
| `ribbondiff pager OLD NEW` | print the comparison of two files |
| `ribbondiff merge BASE LOCAL REMOTE OUTPUT` | [merge](#merging) in three panes |

`ribbondiff --help` lists every option. Some useful ones: `--mode unified`,
`--ignore-whitespace`, `--theme NAME` and `--no-pager`.

Keys in the interactive diff:

| Key | |
| --- | --- |
| `]c` `[c` | next, previous change |
| `]f` `[f` | next, previous file |
| `j` `k`, arrows, mouse wheel | scroll |
| `space` `PgUp`, `ctrl-d` `ctrl-u` | scroll a page, half a page |
| `g` `G` | top, bottom |
| `h` `l` | scroll sideways |
| `tab` | switch side |
| `s` | scroll both sides together, or each on its own |
| `q` | close |

## git

```sh
git config --global pager.diff ribbondiff
git config --global pager.show ribbondiff
```

ribbondiff reads all its input before it shows anything, so it is a poor fit for `core.pager`
and a long `git log`.

## lazygit

![lazygit with ribbondiff's side-by-side diff in its main panel](docs/lazygit.png)

These examples go in lazygit's `config.yml`; `lazygit --print-config-dir` shows where it is. They
are tested with lazygit 0.68. If you already have `git:` or `customCommands:`, add to those instead
of writing them twice.

### Show diffs with ribbons

```yaml
git:
  diffRenderers:
    - command: ribbondiff --no-pager
```

Press `+` in lazygit to make the diff larger, and `_` to make it smaller.

### Use one column when there is little room

This shows a unified diff when lazygit's diff panel is narrower than 100 columns:

```yaml
git:
  diffRenderers:
    - command: ribbondiff --no-pager {{if lt .width 100}}--mode unified{{end}}
```

### Switch between two views

Press `|` to go to the next one:

```yaml
git:
  diffRenderers:
    - name: ribbons
      command: ribbondiff --no-pager
    - name: unified
      command: ribbondiff --no-pager --mode unified
```

### Browse all changes full screen

`V` in the Files panel opens the interactive viewer, and `q` closes it:

```yaml
customCommands:
  - key: "V"
    context: "files"
    command: ribbondiff git
    description: "Browse all changes in ribbondiff"
    output: terminal
```

### Solve conflicts

lazygit draws conflicted files itself. This makes `M` open the selected file in ribbondiff's
[merge view](#merging) instead of lazygit's own menu:

```yaml
customCommands:
  - key: "M"
    context: "files, mergeConflicts"
    command: >-
      git
      -c mergetool.ribbondiff.cmd='ribbondiff merge "$BASE" "$LOCAL" "$REMOTE" "$MERGED"'
      -c mergetool.ribbondiff.trustExitCode=true
      -c mergetool.keepBackup=false
      -c mergetool.writeToTemp=true
      mergetool --no-prompt --tool=ribbondiff -- {{.SelectedPath | quote}}
    description: "Solve conflicts in ribbondiff"
    output: terminal
```

Choose a side with `←` `→`, take it with `space`, then save with `w`. lazygit shows the file as
staged.

### Go straight back to lazygit

After `V` and `M`, lazygit waits for enter before it comes back. To skip that:

```yaml
promptToReturnFromSubprocess: false
```

## Merging

Local, result and remote side by side. Changes that do not conflict are in the result from the
start. Conflicts are red, the one to solve now has a grey background, and the bottom line says what to
do next:

![Three panes with one open conflict on a grey background](docs/merge.png)

After taking both sides, remote first:

![The same merge with the conflict resolved](docs/merge-resolved.png)

Set it as git's merge tool, then run `git mergetool` when a merge stops on conflicts:

```sh
git config --global merge.tool ribbondiff
git config --global mergetool.ribbondiff.cmd 'ribbondiff merge "$BASE" "$LOCAL" "$REMOTE" "$MERGED"'
git config --global mergetool.ribbondiff.trustExitCode true
git config --global mergetool.keepBackup false    # optional: leave no .orig files
```

| Key | |
| --- | --- |
| `←` `→` | go to the local, remote side; its name in the title bar is highlighted |
| `space` | take that side; again to put it back |
| `↑` `↓` | previous, next conflict |
| `b` `x` `u` | take both, neither, undo |
| `w` `q` | save, quit |
| `n` `N` | next, previous conflict that is not solved |
| `]c` `[c` | next, previous change, also those without a conflict |
| `>` `<` | add the local, remote side; both in the order you press them |

Clicking `»` or `«` takes that side too. `j` `k` and the mouse wheel scroll, `h` `l` scroll
sideways.

Conflicts left open are saved with conflict markers, and the exit code is 1. `--auto` merges
without the view. The result cannot be edited by hand in the view.

## Configuration

Settings live in `~/.config/ribbondiff/config.toml`. Every key is optional, and command-line
options win over the file.

```sh
ribbondiff --generate-config   # write a file with every option explained
ribbondiff --config            # show the file and where it is
ribbondiff --list-themes       # list the themes
```

For example:

```toml
theme = "Nord"
mode = "side-by-side"      # or "unified"
word_diff = true
context = 3

[ribbon]
renderer = "auto"          # "kitty" = always images, "cells" = always block characters
max_divider_width = 4.0    # 1.45 = the fixed width of diffbandit.nvim

[colors]
add = "#3b5440"
delete = "#5a3a42"
change = "#34465e"
```

See [examples/config.toml](examples/config.toml) for the rest. `themes_dir` adds your own
`.tmTheme` files.

## Terminals

| Terminal | Ribbons |
| --- | --- |
| kitty, Ghostty, Rex | smooth images (Kitty graphics with Unicode placeholders) |
| tmux inside one of those | images with `renderer = "kitty"` and tmux's `allow-passthrough on` |
| others | block characters |

ribbondiff needs a terminal with 24-bit colour.

## Releasing

[CHANGELOG.md](CHANGELOG.md) lists what changed in each version. To release a new one, open a pull
request that:

1. sets the new `version` in `Cargo.toml`, followed by `cargo build` to update `Cargo.lock`
2. renames `Unreleased` in the changelog to `## VERSION - DATE`, with a new empty `Unreleased` above it

When it is merged, GitHub Actions runs the tests, makes the tag and publishes the release.

## Licence

[Apache-2.0](LICENSE). The diff alignment and the ribbon geometry are ported from
diffbandit.nvim, which models IntelliJ's diff viewer.
