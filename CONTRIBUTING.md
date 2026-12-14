# Contributing to Pinchline

Thanks for helping. Bug reports, ideas and pull requests are all welcome.

## Before you start

- **A bug:** open a [bug report](https://github.com/0xmmhh/pinchline/issues/new?template=bug.yml). Say which version, which system and the keys you pressed.
- **An idea:** open a [feature request](https://github.com/0xmmhh/pinchline/issues/new?template=feature.yml) first, so we can agree on it before you write code.
- **A security problem:** do not open an issue. See [SECURITY.md](SECURITY.md).
- **A small fix** (a typo, an obvious bug): just open a pull request.

## Build and run

You need Rust (stable). On macOS, also the Xcode command line tools; on Windows, the MSVC build tools. Pinchline needs Git and the [GitHub CLI](https://cli.github.com) (`gh auth login`) at run time.

```sh
cargo run -p ui -- --sandbox     # a practice repository, safe to break
cargo run -p ui -- --demo        # sample data, no GitHub
cargo run -p ui -- ~/code/repo   # your own local changes
cargo run -p ui                  # your pull requests on GitHub
./scripts/bundle.sh --install    # macOS: build Pinchline.app into ~/Applications
```

`--sandbox --reset` rebuilds the practice repository. Set `PINCHLINE_HOME` to a spare folder to keep your real settings and saved reviews out of a test.

## Where things are

| Crate | What it holds |
| --- | --- |
| `shell` | keys, themes, fuzzy search and paths for each system, without GPUI |
| `diff` | reading diffs, stable hunk ids, syntax highlighting |
| `git` | local checkouts, and GitHub through `gh`: pull requests, comments, reviews |
| `store` | review progress, saved in SQLite |
| `agent` | the AI agent over the Agent Client Protocol: plans, notes, answers |
| `ui` | the app itself, on GPUI |

## Making a change

1. Branch from `main`, with a name that says what changes (`split-diff-wrap`).
2. Keep one change per pull request, and add a test where the logic can be tested.
3. Run `./scripts/check.sh` (format, clippy with warnings as errors, all tests). CI runs the same on macOS and Windows, and builds on Linux.
4. Open a pull request with a plain title that says what changed. It becomes the commit message on `main`.

Pull requests are squash-merged once the checks pass.

### House rules

- **Keys:** when you add or change a key, update its on-screen hint and the `?` sheet ([keymap](crates/shell/src/keymap.rs)) in the same change.
- **Words on screen:** short, plain and self-explanatory. An error says what failed, why, and what to do next.
- **GitHub:** Pinchline never posts anything the user did not send. Keep it that way.
- **New dependencies:** say why in the pull request. `gpui` and `tree-sitter` are pinned on purpose.

## License

By contributing, you agree that your work is released under the [MIT License](LICENSE).
