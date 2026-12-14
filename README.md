<div align="center">

<img src="docs/img/logo.svg" width="150" alt="Pinchline logo: Ferris the crab holding a diff and a comment">

# Pinchline

**A native app built in Rust for reviewing GitHub pull requests from the keyboard.**<br>
An AI agent reads the pull request with you, plans the review and points at the risky lines.

[![Rust](https://img.shields.io/badge/Rust-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org) [![GPUI](https://img.shields.io/badge/UI-GPUI-4b5563?style=flat-square)](https://www.gpui.rs) [![Release](https://img.shields.io/github/v/release/0xmmhh/pinchline?include_prereleases&style=flat-square&label=release)](https://github.com/0xmmhh/pinchline/releases) [![License: MIT](https://img.shields.io/badge/license-MIT-22c55e?style=flat-square)](LICENSE) ![Platforms](https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey?style=flat-square)

[Features](#review-in-steps) &nbsp;·&nbsp; [Install](#install) &nbsp;·&nbsp; [Privacy](#privacy) &nbsp;·&nbsp; [Contributing](#contributing)

</div>

<br>

## Review in steps

**The agent reads the pull request while you read its description.**<br>
It writes a summary, lists the risks and open questions, and plans the review as steps. You go through the steps and mark each change as reviewed.

<table>
  <tr>
    <th width="50%">Before: the pull request's own description</th>
    <th width="50%">A few seconds later: the agent's summary and steps</th>
  </tr>
  <tr>
    <td valign="top"><img src="docs/img/steps-before.png" alt="A pull request with only its description while the agent plans the review"></td>
    <td valign="top"><img src="docs/img/steps-after.png" alt="The same pull request with the AI summary, risks, questions and five review steps"></td>
  </tr>
</table>

<br>

## AI notes on risky lines

**A note under each line that needs a closer look, marked as a risk or a question.**<br>
Only you see the notes. Nothing is posted.

<p align="center"><img src="docs/img/ai-note.png" width="800" alt="An AI note marked Risk under a line of code"></p>

<br>

## Ask about a line

**Put the cursor on a line and press <kbd>⌘</kbd> <kbd>I</kbd>.**<br>
The agent answers with links to the code it read.

<p align="center"><img src="docs/media/ask.gif" width="900" alt="Moving to a line, pressing Command I and asking the agent whether it is safe"></p>

<br>

## Review local changes too

**Not only pull requests: review your own branch before you push, uncommitted changes included.**<br>
Open a local repository and the agent plans the steps and writes notes the same way.

<p align="center"><img src="docs/img/local-queue.png" width="760" alt="A local branch under Local changes in the review queue, compared from main to the working tree"></p>
<p align="center"><sub>Your branch in the queue, above the pull requests waiting for you.</sub></p>
<br>
<p align="center"><img src="docs/img/local-review.png" width="900" alt="Reviewing a local branch: an AI note marked Risk under a lock that is not committed yet"></p>
<p align="center"><sub>The agent's note on a lock that is not committed yet.</sub></p>

<br>

## Suggested changes

**Press <kbd>⇧</kbd> <kbd>M</kbd> on a line, or on lines selected with <kbd>⇧</kbd> <kbd>V</kbd>, and edit the code.**<br>
It goes to GitHub as a suggestion the author applies in one click.

<p align="center"><img src="docs/img/suggestion.png" width="800" alt="A suggested change under its line, the old code in red and the new in green"></p>

<br>

## Command palette

**<kbd>⌘</kbd> <kbd>P</kbd> searches everything in one list: steps, files, commands and themes.**<br>
Pick a step or a file to jump to it, or run a command such as split view, wrapping long lines or opening the pull request on GitHub.

<p align="center"><img src="docs/media/palette.gif" width="900" alt="Opening a file and switching to split view from the command palette"></p>

<br>

## Themes

**24 themes, each with its own colours and font.**

<p align="center"><img src="docs/media/themes.gif" width="900" alt="Switching themes"></p>

<br>

## Install

### macOS

Apple silicon or Intel, macOS 13 or newer.

```sh
curl -fsSL https://github.com/0xmmhh/pinchline/releases/latest/download/install.sh | sh
```

### Windows

Windows 10 or 11, x64.

```powershell
irm https://github.com/0xmmhh/pinchline/releases/latest/download/install.ps1 | iex
```

> [!NOTE]
> The builds are not code-signed yet. On Windows, SmartScreen may warn on first start: choose **More info**, then **Run anyway**. Windows support is still in testing.

### What Pinchline needs

| | What for | |
| --- | --- | --- |
| **Git** | your checkouts and local changes | the installer offers to install it |
| **[GitHub CLI](https://cli.github.com)** | signing in and talking to GitHub | the installer offers to install it |
| **An AI agent** (optional) | summaries, steps, notes and answers | any agent that speaks the [Agent Client Protocol](https://agentclientprotocol.com): Claude Code, Codex, Gemini CLI, OpenCode |

> [!TIP]
> No agent? Everything else works, and you review file by file.

<details>
<summary><b>Build from source</b></summary>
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

<br>

## Privacy

- **No token stored.** Pinchline reaches GitHub through the `gh` CLI.
- **Nothing is posted until you send it.** Notes, drafts and progress stay on your machine.
- **Your code goes only to the agent you choose.** No analytics, no telemetry.

<br>

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) says how to build, test and send a change.

```sh
./scripts/check.sh      # fmt, clippy and tests: must pass before a merge
./scripts/bundle.sh     # release build into target/Pinchline.app
```

> [!IMPORTANT]
> Found a security problem? Please report it privately, as [SECURITY.md](SECURITY.md) describes, not in a public issue.

<br>

---

<div align="center">
<sub>MIT licensed, see <a href="LICENSE">LICENSE</a>. The logo adapts Ferris the crab by Karen Rustad Tölva (<a href="https://rustacean.net">rustacean.net</a>), in the public domain.</sub>
</div>
