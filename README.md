# ribbon

Side-by-side diffs in the terminal with the curved ribbons of
[diffbandit.nvim](https://github.com/CoreyKaylor/diffbandit.nvim). Works as a pager for git
and lazygit, and as a viewer of its own.

```sh
cargo build --release          # target/release/ribbon
git diff | ribbon              # any unified diff on stdin
ribbon diff OLD NEW            # two files, interactive
ribbon git [--staged]          # changed files, interactive
ribbon --help                  # everything else
```

Ribbons are images in terminals with Kitty graphics and Unicode placeholders (Rex, Ghostty,
kitty), and block characters elsewhere. In tmux, images need `renderer = "kitty"` and
`allow-passthrough on`.

## git

```sh
git config --global pager.diff /path/to/ribbon
git config --global pager.show /path/to/ribbon
```

ribbon reads all its input before it shows anything, so it is a poor fit for `core.pager`
and a long `git log`.

## lazygit

```yaml
git:
  diffRenderers:
    - command: /path/to/ribbon --no-pager
      type: stdinFilter
```

## Configuration

`~/.config/ribbon/config.toml`; `ribbon --generate-config` writes one with every option
explained (see [examples/config.toml](examples/config.toml)). `ribbon --list-themes` lists the
themes. Files whose sides drift far apart get wider ribbons than in diffbandit.nvim; set
`max_divider_width = 1.45` for its fixed width.

## Licence

Apache-2.0. The diff alignment and the ribbon geometry are ported from diffbandit.nvim, which
models IntelliJ's diff viewer.
