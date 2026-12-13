<div align="center">

<img src="docs/img/logo.svg" width="150" alt="Pinchline logo: Ferris the crab holding a diff and a comment">

# Pinchline

A native app built in Rust for reviewing GitHub pull requests from the keyboard.

[![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org) [![GPUI](https://img.shields.io/badge/UI-GPUI-4b5563?style=flat-square)](https://www.gpui.rs) [![Release](https://img.shields.io/github/v/release/0xmmhh/pinchline?include_prereleases&style=flat-square&label=beta)](https://github.com/0xmmhh/pinchline/releases) [![License: MIT](https://img.shields.io/badge/license-MIT-22c55e?style=flat-square)](LICENSE) ![Platforms](https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey?style=flat-square)

</div>

## Features

### Review in steps

Open a pull request and the agent starts reading it. While you read the description, it writes a summary, lists the risks and open questions, and plans the review as steps. You go through the steps and mark each change as reviewed.

<table>
  <tr>
    <th width="50%">Before: the pull request's own description</th>
    <th width="50%">After a few seconds: the agent's summary and steps</th>
  </tr>
  <tr>
    <td valign="top"><img src="docs/img/steps-before.png" alt="A pull request with only its description while the agent plans the review"></td>
    <td valign="top"><img src="docs/img/steps-after.png" alt="The same pull request with the AI summary, risks, questions and five review steps"></td>
  </tr>
</table>

### AI notes on risky lines

The agent leaves a note under each line that needs a closer look, marked as a risk or a question. Only you see the notes; nothing is posted.

<p align="center"><img src="docs/img/ai-note.png" width="800" alt="An AI note marked Risk under a line of code"></p>

### Ask about a line

Put the cursor on a line and press ⌘I. The agent answers with links to the code it read.

<p align="center"><img src="docs/media/ask.gif" width="900" alt="Moving to a line, pressing Command I and asking the agent whether it is safe"></p>

### Review local changes too

Not only pull requests: open a local repository and review your own branch, uncommitted changes included. The agent plans the steps and writes notes the same way, so you can catch problems before you push.

<p align="center"><img src="docs/img/local-queue.png" width="760" alt="A local branch under Local changes in the review queue, compared from main to the working tree"></p>
<p align="center"><sub>Your branch in the queue, above the pull requests waiting for you.</sub></p>
<br>
<p align="center"><img src="docs/img/local-review.png" width="900" alt="Reviewing a local branch: an AI note marked Risk under a lock that is not committed yet"></p>
<p align="center"><sub>The agent's note on a lock that is not committed yet.</sub></p>

### Suggested changes

Press ⇧M on a line, or on lines selected with ⇧V, and edit the code. It goes to GitHub as a suggestion the author applies in one click.

<p align="center"><img src="docs/img/suggestion.png" width="800" alt="A suggested change under its line, the old code in red and the new in green"></p>

### Command palette

⌘P searches everything in one list: the steps, the files of the pull request, every command with its key, and the themes. Pick a step or a file to jump to it, or run a command such as split view, wrapping long lines or opening the pull request on GitHub.

<p align="center"><img src="docs/media/palette.gif" width="900" alt="Opening a file and switching to split view from the command palette"></p>

### Themes

24 themes, each with its own colours and font.

<p align="center"><img src="docs/media/themes.gif" width="900" alt="Switching themes"></p>

## Install

macOS (Apple silicon or Intel):

```sh
curl -fsSL https://github.com/0xmmhh/pinchline/releases/download/TAG/install.sh | sh
```

Windows 10 or 11 (x64, in testing):

```powershell
irm https://github.com/0xmmhh/pinchline/releases/download/TAG/install.ps1 | iex
```

Replace `TAG` with a tag from the [releases page](https://github.com/0xmmhh/pinchline/releases). Pinchline needs Git and the [GitHub CLI](https://cli.github.com); the installer offers to install them and asks before it runs anything. The AI features need an agent that speaks the [Agent Client Protocol](https://agentclientprotocol.com), such as Claude Code, Codex, Gemini CLI or OpenCode. Without one you review file by file.

The builds are not code-signed yet. On Windows, SmartScreen may warn on first start: choose **More info**, then **Run anyway**.

<details>
<summary>Build from source</summary>
<br>

macOS 13 or newer, Rust (stable) and the Xcode command line tools:

```sh
git clone https://github.com/0xmmhh/pinchline.git && cd pinchline
./scripts/bundle.sh --install            # builds Pinchline.app into ~/Applications
```

Windows, with Rust (stable) and the MSVC build tools:

```powershell
git clone https://github.com/0xmmhh/pinchline.git; cd pinchline
cargo build --release -p ui
.\target\release\pinchline.exe
```

</details>

## Privacy

- GitHub is reached through the `gh` CLI. Pinchline stores no token.
- Nothing is posted to GitHub until you send it.
- Code goes only to the agent you choose. No analytics, no telemetry.

## Development

```sh
./scripts/check.sh      # fmt, clippy and tests: must pass before a merge
./scripts/bundle.sh     # release build into target/Pinchline.app
```

When you change a key or a label, update its on-screen hint and the `?` sheet ([keymap](crates/shell/src/keymap.rs)) in the same change.

## License

MIT, see [LICENSE](LICENSE). The logo adapts Ferris the crab by Karen Rustad Tölva ([rustacean.net](https://rustacean.net)), which is in the public domain.
