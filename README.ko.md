<p align="center"><img src="docs/images/logo.webp" width="112" alt="Mighty Code logo"></p>

<h1 align="center">Mighty Code</h1>

<p align="center">여러 AI 코딩 에이전트를 한 창에서 나란히 실행하고, 각자 무엇을 하는지 한눈에 봅니다.</p>

<p align="center">
  <a href="https://github.com/athens96/MightyCode/releases/latest"><img src="https://img.shields.io/github/v/release/athens96/MightyCode" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>한국어</b><br>
  <a href="https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/">내려받기</a> ·
  <a href="https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/ko/">도움말</a> ·
  <a href="https://mightycode.athens96.workers.dev/">웹사이트</a>
</p>

![마이티 코드의 실행 창 세 개: 실행 중인 요청의 진행 상황과 흐름 그림](docs/images/overview.webp)

마이티 코드는 이 컴퓨터에 설치된 에이전트 CLI(Claude Code, Codex, Antigravity, pi, opencode, Hermes)를 내 계정으로 실행합니다. macOS와 Windows(베타)에서 실행하고, 밖에서는 웹과 Android 앱으로 내 컴퓨터를 씁니다. 화면은 한국어, 영어, 중국어, 일본어를 지원합니다.

## 특징

- **한 창에 여러 에이전트.** 프로젝트 폴더마다 에이전트, 터미널, 파일 창을 탭이나 분할로 엽니다.
- **웹.** 브라우저에서 [mightycode.duckdns.org](https://mightycode.duckdns.org/)를 열어 내 컴퓨터의 워크스페이스, 봇, 루프를 씁니다. 작업은 그 컴퓨터의 파일과 계정으로 실행되고, 연결은 종단 간 암호화됩니다. [웹에서 쓰기](#3-웹에서-쓰기)를 보세요.
- **그림으로 보는 작업.** 요청마다 단계, 하위 에이전트, 최종 결과를 흐름 그림으로 보여 주고 옆에 진행 상황을 표시합니다. 언제든 로그로 바꿔 볼 수 있습니다.
- **마이티 오케스트레이션.** 에이전트가 일을 나눠 자식 창에 맡깁니다. 자식 창은 각자 Git worktree에서 일하고, 결과를 합칩니다.
- **루프.** 목표와 완료 조건을 정하면 앱이 직접 검사하고, 실패하면 고치게 하고, 독립된 심판에게 확인받은 뒤 보고합니다. 처음에는 꺼져 있으며 **설정 › 일반 › 에이전트 창**에서 켭니다.
- **봇(베타).** 정해진 시간이나 조건에 맞춰 에이전트를 실행하고 보고를 받습니다.
- **스타일.** 오로보로스나 클러드 플랜처럼 정해진 방식으로 일을 진행합니다.
- **휴대폰과 다른 컴퓨터.** Android 앱에서 진행 상황을 보고 승인하고 요청을 보내거나, 다른 Mac·PC의 워크스페이스를 엽니다. 휴대폰 연결은 종단 간 암호화됩니다.

## 설치

### 1. 앱 받기

[다운로드 페이지](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/)나 [GitHub Releases](https://github.com/athens96/MightyCode/releases/latest)에서 받습니다.

| 플랫폼 | 파일 | 설치 방법 |
| --- | --- | --- |
| macOS 14 이상(Apple silicon) | `MightyCode-macos.dmg` | 열고 Mighty Code를 응용 프로그램 폴더로 끌어다 놓습니다. |
| Windows 10(2004 이상)·11, 베타 | `MightyCode-windows-x64-setup.exe` 또는 `-arm64-setup.exe` | 실행합니다. 관리자 권한은 필요 없습니다. 코드 서명이 없어 SmartScreen이 막으면 **추가 정보 › 실행**을 누릅니다. |
| Android | `MightyCode-android.apk` | 설치한 뒤 컴퓨터의 **설정 › 원격 연결 › 휴대폰**에 나오는 QR 코드를 찍습니다. |

데스크톱 앱은 서명된 새 버전을 확인해 자동으로 설치합니다.

### 2. 에이전트 CLI 하나 이상 준비하기

앱을 처음 열면 나오는 **필요한 도구** 화면에서 설치할 수 있습니다. 직접 설치하려면:

| CLI | macOS | Windows (PowerShell) |
| --- | --- | --- |
| Claude Code | `curl -fsSL https://claude.ai/install.sh \| bash` | `irm https://claude.ai/install.ps1 \| iex` |
| Codex | `curl -fsSL https://chatgpt.com/codex/install.sh \| sh` | `irm https://chatgpt.com/codex/install.ps1 \| iex` |
| Antigravity | `curl -fsSL https://antigravity.google/cli/install.sh \| bash` | `irm https://antigravity.google/cli/install.ps1 \| iex` |
| pi (Node.js 필요) | `npm install -g @mariozechner/pi-coding-agent` | 같음 |
| opencode (Node.js 필요) | `npm install -g @opencode/cli` | 같음 |
| Hermes (macOS는 Git 필요) | `curl -fsSL https://hermes-agent.nousresearch.com/install.sh \| bash` | `irm https://hermes-agent.nousresearch.com/install.ps1 \| iex` |

CLI에 로그인하고 프로젝트 폴더를 추가한 뒤 첫 요청을 보내세요. 자세한 사용법은 [도움말](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/ko/)에 있습니다.

### 3. 웹에서 쓰기

1. 컴퓨터의 **설정 › 원격 연결 › 웹**에서 웹 연결을 허용하고 공유할 것을 고릅니다. 처음에는 꺼져 있습니다.
2. 같은 화면에서 컴퓨터를 계정에 연결하고 Google로 로그인합니다. 새 계정은 관리자가 허락한 뒤에 쓸 수 있습니다.
3. 아무 브라우저에서나 [mightycode.duckdns.org](https://mightycode.duckdns.org/)를 열고 컴퓨터를 고릅니다. 컴퓨터가 켜져 있고 앱이 실행 중이어야 합니다.
4. 새 브라우저는 처음 한 번, 60초 안에 앱이나 연결된 휴대폰에서 허용합니다.

자세한 내용은 [웹 도움말](https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/help/ko/#remote-web)에 있습니다.

## 사용한 기술

| 부분 | 기술 | 소스 |
| --- | --- | --- |
| 데스크톱 앱 | Rust, Tauri 2, Tokio, SQLite | [`native/tauri`](native/tauri/README.md) |
| 데스크톱 화면 | React 19, TypeScript, Vite | [`native/windows/web`](native/windows/web) |
| 터미널 | macOS는 Ghostty, Windows는 xterm.js | |
| Android 앱 | React Native, Expo | [`mobile`](mobile/README.md) |
| 웹 클라이언트 | React, TypeScript, Vite | [`web`](web/README.md) |
| 계정 서버 | Rust, SQLite, Google 로그인 | [`auth`](auth/README.md) |
| 릴레이 | TypeScript, Cloudflare Workers(직접 운영할 때는 Node.js) | [`relay`](relay/README.md) |
| 암호화 | X25519, HKDF-SHA256, ChaCha20-Poly1305 | [`docs/relay.md`](docs/relay.md) |

소스에서 빌드하는 방법은 [`native/tauri/README.md`](native/tauri/README.md)에 있습니다. 데스크톱 테스트는 이렇게 실행합니다.

```bash
(cd native/tauri && cargo test --workspace)
(cd native/windows/web && npm ci && npm test)
```

## 보안

취약점은 공개 이슈에 적지 말고 비공개로 알려 주세요. 방법은 [SECURITY.md](SECURITY.md)(영어)에 있습니다.

## 라이선스

[MIT](LICENSE). 타사 고지는 [NOTICE.md](NOTICE.md), [`licenses/`](licenses/), [`native/licenses/`](native/licenses/)에 있습니다. 휴대폰 원격의 릴레이 설계는 Paseo(Apache-2.0)를 참고했습니다.
