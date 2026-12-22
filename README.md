# ribbondiff

Side-by-side diffs in the terminal with the curved ribbons of
[diffbandit.nvim](https://github.com/CoreyKaylor/diffbandit.nvim). Works as a pager for git
and lazygit, and as a viewer of its own.

```sh
cargo build --release          # target/release/ribbondiff
git diff | ribbondiff              # any unified diff on stdin
ribbondiff diff OLD NEW            # two files, interactive
ribbondiff git [--staged]          # changed files, interactive
ribbondiff --help                  # everything else
```

Ribbons are images in terminals with Kitty graphics and Unicode placeholders (Rex, Ghostty,
kitty), and block characters elsewhere. In tmux, images need `renderer = "kitty"` and
`allow-passthrough on`.

## git

```sh
git config --global pager.diff /path/to/ribbondiff
git config --global pager.show /path/to/ribbondiff
```

ribbondiff reads all its input before it shows anything, so it is a poor fit for `core.pager`
and a long `git log`.

## lazygit

```yaml
git:
  diffRenderers:
    - command: /path/to/ribbondiff --no-pager
      type: stdinFilter
```

## Merging

`ribbondiff merge BASE LOCAL REMOTE OUTPUT` shows local, result and remote side by side.
Changes that do not conflict are in the result from the start; conflicts are red.

| Key | |
| --- | --- |
| `n` `N` | next, previous conflict |
| `]c` `[c` | next, previous change |
| `>` `<` | take local, remote (again: put it back); a click on `»` or `«` does the same |
| `b` `x` `u` | take both, neither, undo |
| `w` `q` | save, quit |

Conflicts left open are saved with conflict markers, and the exit code is 1. `--auto` merges
without the view.

```sh
git config --global merge.tool ribbondiff
git config --global mergetool.ribbondiff.cmd '/path/to/ribbondiff merge "$BASE" "$LOCAL" "$REMOTE" "$MERGED"'
git config --global mergetool.ribbondiff.trustExitCode true
```

## Configuration

`~/.config/ribbondiff/config.toml`; `ribbondiff --generate-config` writes one with every option
explained (see [examples/config.toml](examples/config.toml)). `ribbondiff --list-themes` lists the
themes; the default, Nord, has the colours of nord.nvim. Files whose sides drift far apart get wider ribbons than in diffbandit.nvim; set
`max_divider_width = 1.45` for its fixed width.

## Licence

Apache-2.0. The diff alignment and the ribbon geometry are ported from diffbandit.nvim, which
models IntelliJ's diff viewer.
