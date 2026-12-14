# Security policy

## Reporting a problem

Please do not open a public issue for a security problem.

Report it privately on the [Security tab](https://github.com/0xmmhh/pinchline/security/advisories/new) of this repository (**Report a vulnerability**). Only the maintainer sees the report.

Say what is affected, how to reproduce it, and what someone could do with it. A short proof of concept helps.

## What happens next

- You get a first reply within 7 days.
- Once the problem is confirmed, the fix goes into the next release, sooner if it is serious.
- When the fix is out, the advisory is published, crediting you unless you prefer otherwise.

## Supported versions

Pinchline is in beta. Only the latest release gets security fixes.

## What counts

Anything that lets someone else, or a pull request under review, reach what they should not. For example:

- Pinchline posting to GitHub, or running a command, that you did not ask for.
- A token, credential or private code leaving your machine, other than to GitHub through `gh` and to the AI agent you chose.
- Code in a pull request that runs while you only review it.
- A flaw in the installers or the release files.

Bugs in the GitHub CLI or in an AI agent belong to those projects, but tell us if Pinchline makes them worse.
