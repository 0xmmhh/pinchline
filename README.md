<div align="center">
<img src="docs/img/logo.svg" width="104" alt="Ferris holding a diff and a comment">

# Pinchline

**An AI agent reads the pull request with you, plans the review and points at the risky lines.**<br>
A native app built in Rust for reviewing GitHub pull requests from the keyboard.

[Install](#install) · [Walk through a review](#walk-through-a-review) · [Shortcuts](#shortcuts) · [Build from source](#build-from-source)

</div>

![A review step asks whether deleting an order can cause a duplicate ID. A private note points to the line that assigns it.](docs/img/review.png)

Pinchline groups related changes into **suggested steps**. Each step gives you a question to check and opens the relevant diff. In the example above, the store assigns IDs by counting orders. Delete order 2 from a set of three and the next order gets ID 3 again.

You can also review file by file without an agent, or open a local branch to check your own changes before pushing.

## Install

[Download the latest release](https://github.com/0xmmhh/pinchline/releases/latest) or use the installer for your platform. The screenshots here show the current source build, which may be ahead of the latest release.

**macOS 13 or later** · Apple silicon or Intel

```sh
curl -fsSL https://github.com/0xmmhh/pinchline/releases/latest/download/install.sh | sh
```

**Windows 10 or 11** · x64, PowerShell

```powershell
irm https://github.com/0xmmhh/pinchline/releases/latest/download/install.ps1 | iex
```

### First launch

1. Open Pinchline. Setup checks for Git, your GitHub sign-in and an optional review agent.
2. For GitHub reviews, sign in with [GitHub CLI](https://cli.github.com/) using `gh auth login`, then choose **Check again**.
3. For summaries, findings and suggested steps, connect an agent that supports the Agent Client Protocol (ACP). Choose **Review agent** in Settings, then pick a **Model** the agent offers or keep its default.

## Walk through a review

### Start in the queue

Select a pull request to see its description, CI status and changed lines. When a summary is ready, select a finding to jump to the line or a suggested step to open its diff.

In a narrow window, use ↑ and ↓ to move between pull requests. Click a row or press <kbd>Space</kbd> to show or hide its details. Moving to another row closes the preview. Press <kbd>Enter</kbd> to start the review with or without the preview open.

![Review queue with a failed CI check, three findings and two suggested steps for a retry change](docs/img/queue.png)

Use **Open PR from link** for a pull request outside your queue. **Open local repository** compares your branch with its base and includes uncommitted changes.

### Follow the code

Press <kbd>D</kbd> to switch between the steps and the summary. Risks and open questions link back to the diff. Mark a file reviewed with <kbd>Shift</kbd> + <kbd>L</kbd> to track your progress.

Use <kbd>⌘</kbd> + <kbd>P</kbd> to find a file by name. Press <kbd>S</kbd> to switch between unified and split views.

![Searching for Store, opening OrderStore.cs and switching to a split diff](docs/media/palette.gif)

### Ask about a line

Move to a line and press <kbd>⌘</kbd> + <kbd>I</kbd>. The Ask pane keeps the file and line attached to your question so you can check the answer against the code.

![Asking whether an ID can repeat after deletion and checking the answer alongside the diff](docs/media/ask.gif)

*The examples use sample pull requests. The conversation above uses a scripted response.*

### Leave feedback

Press <kbd>M</kbd> for a comment or <kbd>Shift</kbd> + <kbd>M</kbd> for a suggested change. To replace several lines, select them first with <kbd>Shift</kbd> + <kbd>V</kbd> and the arrow keys.

![Editing a suggested replacement that requires exactly three letters in the product code](docs/img/suggestion.png)

Edit the replacement in green and optionally explain it. **Add suggestion** saves it with your pending review. Press <kbd>V</kbd> to check your drafts, add a final message and choose **Comment**, **Request changes** or **Approve**.

## Shortcuts

On Windows, use <kbd>Ctrl</kbd> in place of <kbd>⌘</kbd>. Press <kbd>?</kbd> for the full list, even when **Show keyboard shortcuts** is off in Settings.

| Action | Keys |
| --- | --- |
| Move through the queue or diff | `J` / `K` or `↓` / `↑` |
| Filter the queue · refresh | `/` · `R` |
| Toggle the preview in a narrow queue | `Space` |
| Start the selected review · return to the queue | `Enter` · `Q` |
| Open a local repository · open a PR link | `Shift O` · `⌘ L` |
| Next unreviewed step · previous step | `⌘ J` · `⌘ K` |
| Next note · previous note | `]n` · `[n` |
| Fold or unfold a file | `Space` |
| Find a file · open the command palette | `⌘ P` · `⌘ Shift P` |
| Conversation · finish review | `C` · `V` |
| Toggle the sidebar · open Settings | `⌘ B` · `⌘ ,` |

## Appearance

Open the command palette and search for **Theme**. Move through Cursor Dark, Omarchy, Cute Cupcake, Dracula and GitHub Light to preview them. Press Enter to keep a theme or Escape to go back.

![Previewing all five themes on the same diff and choosing GitHub Light](docs/media/themes.gif)

Settings also lets you adjust pane separation, fonts and text sizes. Turn off **Show keyboard shortcuts** to hide key badges and shortcut bars while keeping the bindings active.

## Privacy and updates

- Pinchline uses your existing GitHub CLI sign-in. It stores review progress, cached data and drafts locally. Private findings stay out of the GitHub conversation. Posting a comment immediately or submitting a review sends it to GitHub.
- Your chosen agent may send code and review context to its provider. Check its permissions before opening sensitive repositories. **Agent web access** controls web requests handled by Pinchline. **Summarize the next PR** controls background preparation.
- **Update automatically** lets Pinchline check for updates daily and install a downloaded update on restart.

## Build from source

Clone this repository and open its directory. Install stable Rust and the platform tools below.

**macOS** with Xcode command line tools

```sh
./scripts/bundle.sh --install
open ~/Applications/Pinchline.app
```

**Windows** with MSVC build tools

```powershell
cargo build --release -p ui
.\target\release\pinchline.exe
```

To explore a sample diff without signing into GitHub, run `cargo run -p ui -- --demo`. To review a checkout against a specific base, run `cargo run -p ui -- /path/to/repository main`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the development workflow. Run `./scripts/check.sh` to check formatting, lint the workspace and run the test suite. Please follow [SECURITY.md](SECURITY.md) to report vulnerabilities privately.

[MIT license](LICENSE) · The logo adapts [Ferris the crab](https://rustacean.net) by Karen Rustad Tölva, in the public domain.
