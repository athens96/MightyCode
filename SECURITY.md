# Security policy

## Supported versions

Fixes go into the [latest release](https://github.com/athens96/MightyCode/releases/latest). Older versions do not get separate
fixes, so please update before you report, and check that the problem is still there.

## Report a vulnerability

Report it privately on GitHub: open this repository's **Security** tab and choose **Report a vulnerability**.

Do not describe a vulnerability in a public issue, pull request or discussion. If you do not see the button, open an issue that
only asks for a private way to report, with no details of the problem.

Please include:

- the part affected, its version, and your operating system or browser
- the steps to reproduce it, or a small proof of concept
- what an attacker could do with it, and what they need first (for example a paired phone, or access to the same network)
- logs or screenshots if they help, with tokens, keys, pairing codes and personal data removed

Please keep the details private until a fix is released. Test only with your own computers and accounts, and do not run load or
denial-of-service tests against the hosted services.

## Scope

In scope, as found in this repository:

- the desktop app (macOS and Windows), including its updater
- the phone app and its update server
- the web client
- the relay
- the account server

Out of scope:

- problems in the agent CLIs themselves (Claude Code, Codex, Antigravity, pi, opencode, Hermes) or in their models and services:
  report those to the company or project that makes them. How Mighty Code starts a CLI, passes data to it or handles its approvals
  is in scope.
- attacks that need full control of the computer or the user's account on it beforehand
