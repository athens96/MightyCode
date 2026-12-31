<p align="center"><img src="docs/images/logo.webp" width="112" alt="Mighty Code logo"></p>

<h1 align="center">Mighty Code</h1>

<p align="center">Run your AI coding agents side by side in one desktop window, and see what each of them is doing.</p>

<p align="center">
  <a href="https://github.com/athens96/MightyCode/releases/latest"><img src="https://img.shields.io/github/v/release/athens96/MightyCode" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

<p align="center">
  <b>English</b> · <a href="README.ko.md">한국어</a><br>
  <a href="https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/">Download</a> ·
  <a href="https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/en/">Help</a> ·
  <a href="https://mightycode.athens96.workers.dev/en/">Website</a>
</p>

![Three agent panes in Mighty Code: the progress panel and the flow diagram of a running request](docs/images/overview.webp)

Mighty Code runs the agent CLIs installed on your computer (Claude Code, Codex, Antigravity, pi, opencode and Hermes) with your own accounts. It is available for macOS and Windows (beta), with a web client and an Android app to use your computer from elsewhere, in English, Korean, Chinese and Japanese.

## Features

- **Many agents, one window.** Open agent, terminal and file panes for each project folder, as tabs or splits.
- **On the web.** Open [mightycode.duckdns.org](https://mightycode.duckdns.org/) in a browser and use the workspaces, bots and loops of your own computer. The work runs there, with its files and accounts, and the traffic is end-to-end encrypted. See [Use it from a browser](#3-use-it-from-a-browser).
- **Work as a diagram.** Each request is drawn as a flow of steps, sub-agents and the final result, next to a progress panel. Switch to the log at any time.
- **Mighty Orchestration.** An agent can hand parts of a job to child panes, each in its own Git worktree, and merge the results.
- **Loops.** Set a goal and what counts as done. The app runs the checks itself, sends failures back for repair, asks an independent judge, then reports. Off by default: **Settings › General › Agent panes**.
- **Bots (beta).** Run an agent on a schedule or a trigger and get a report.
- **Styles.** Follow a set way of working, such as Ouroboros or Claude's plan mode.
- **Other ways in.** Check progress, answer approvals and send requests from the Android app, or open the workspaces of another Mac or PC. Phone traffic is end-to-end encrypted.

## Install

### 1. Get the app

Download it from the [download page](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/) or [GitHub Releases](https://github.com/athens96/MightyCode/releases/latest).

| Platform | File | How to install |
| --- | --- | --- |
| macOS 14+ (Apple silicon) | `MightyCode-macos.dmg` | Open it and drag Mighty Code to Applications. |
| Windows 10 (2004+) or 11, beta | `MightyCode-windows-x64-setup.exe` or `-arm64-setup.exe` | Run it. No administrator rights needed. The app is not code-signed, so if SmartScreen stops it, choose **More info › Run anyway**. |
| Android | `MightyCode-android.apk` | Install it, then scan the QR code in **Settings › Remote Connection › Phone** on your computer. |

The desktop app checks for signed updates and installs them automatically.

### 2. Get at least one agent CLI

On first launch, the **Required tools** screen can install these for you. To install one yourself:

| CLI | macOS | Windows (PowerShell) |
| --- | --- | --- |
| Claude Code | `curl -fsSL https://claude.ai/install.sh \| bash` | `irm https://claude.ai/install.ps1 \| iex` |
| Codex | `curl -fsSL https://chatgpt.com/codex/install.sh \| sh` | `irm https://chatgpt.com/codex/install.ps1 \| iex` |
| Antigravity | `curl -fsSL https://antigravity.google/cli/install.sh \| bash` | `irm https://antigravity.google/cli/install.ps1 \| iex` |
| pi (needs Node.js) | `npm install -g @mariozechner/pi-coding-agent` | same |
| opencode (needs Node.js) | `npm install -g @opencode/cli` | same |
| Hermes (needs Git on macOS) | `curl -fsSL https://hermes-agent.nousresearch.com/install.sh \| bash` | `irm https://hermes-agent.nousresearch.com/install.ps1 \| iex` |

Sign in to the CLI, add a project folder and send your first request. The [help pages](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/en/) cover the rest.

### 3. Use it from a browser

1. On your computer, open **Settings › Remote Connection › Web**, turn on web access and choose what to share. It is off by default.
2. Link the computer to your account there and sign in with Google. A new account works once an administrator approves it.
3. Open [mightycode.duckdns.org](https://mightycode.duckdns.org/) in any browser and pick the computer. It must be awake with the app running.
4. The first time, allow the browser in the app (or on a paired phone) within 60 seconds.

The [web guide](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/en/#remote-web) has the details.

## Built with

| Part | Technology | Source |
| --- | --- | --- |
| Desktop app | Rust, Tauri 2, Tokio, SQLite | [`native/tauri`](native/tauri/README.md) |
| Desktop interface | React 19, TypeScript, Vite | [`native/windows/web`](native/windows/web) |
| Terminal | Ghostty on macOS, xterm.js on Windows | |
| Android app | React Native, Expo | [`mobile`](mobile/README.md) |
| Web client | React, TypeScript, Vite | [`web`](web/README.md) |
| Account server | Rust, SQLite, Google sign-in | [`auth`](auth/README.md) |
| Relay | TypeScript on Cloudflare Workers, or Node.js to host it yourself | [`relay`](relay/README.md) |
| Encryption | X25519, HKDF-SHA256, ChaCha20-Poly1305 | [`docs/relay.md`](docs/relay.md) |

To build from source, start with [`native/tauri/README.md`](native/tauri/README.md). To run the desktop tests:

```bash
(cd native/tauri && cargo test --workspace)
(cd native/windows/web && npm ci && npm test)
```

## Security

Please report vulnerabilities privately, not in a public issue. See [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE). Third-party notices are in [NOTICE.md](NOTICE.md), [`licenses/`](licenses/) and [`native/licenses/`](native/licenses/). The phone remote's relay design draws on Paseo (Apache-2.0).
