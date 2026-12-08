# NOTICE · 제3자 저작물 고지

Mighty Code 자체는 MIT 라이선스로 배포됩니다(`LICENSE`). 아래 항목은 이 저장소가 참고하거나 포함한 제3자 저작물과 그 라이선스입니다.

## Paseo — Apache License 2.0

모바일 리모트의 **릴레이 연결 방식**(호스트와 클라이언트가 릴레이 서버에 바깥으로 접속하고, 릴레이는 암호문만 전달하며, 페어링 정보를 QR/링크로 교환하는 구조와 종단 간 암호화 핸드셰이크의 설계)은 Paseo 프로젝트를 참고해 설계했습니다.

- 프로젝트: Paseo — https://github.com/getpaseo/paseo
- 저작권: Copyright (c) 2025-present Mohamed Boudra
- 라이선스: Apache License, Version 2.0 — 전문은 `licenses/Apache-2.0.txt`, 원문은 http://www.apache.org/licenses/LICENSE-2.0

이 저장소의 `relay/`, `native/tauri/crates/mighty-remote/src/relay/`, `mobile/src/api/relay/`는 `docs/relay.md`의 규격을 바탕으로 새로 작성한 구현이며, Paseo의 소스 파일을 복사하지 않았습니다. 그럼에도 설계의 출처를 밝히기 위해 Apache License 2.0 §4의 취지에 따라 위 고지를 둡니다. 향후 Paseo의 코드를 직접 가져오는 경우에는 해당 파일에 원저작권 표시와 라이선스 헤더를 유지하고 이 문서에 파일 목록을 추가해야 합니다.

## WebRTC — BSD 3-Clause / MIT

Android 앱의 화면 보기(BETA)는 피어-투-피어 영상 전송에 WebRTC를 사용합니다. 아래 `licenses/` 파일은 각 상위 프로젝트가 배포하는 라이선스 전문을 그대로 받아 둔 것입니다. 데스크톱 앱(0.5부터 Rust + Tauri)은 WebRTC를 담지 않습니다. 0.4까지의 Swift 앱이 담던 WebRTC XCFramework(stasel/WebRTC, livekit/webrtc-xcframework)는 MC-125에서 그 앱과 함께 지웠습니다.

### WebRTC 핵심 라이브러리

react-native-webrtc가 담는 WebRTC 바이너리는 Google이 관리하는 WebRTC 오픈소스 프로젝트(https://webrtc.googlesource.com/src)를 빌드한 것이므로 이 핵심 라이브러리 고지가 적용됩니다.

- 프로젝트: WebRTC — https://webrtc.org / https://webrtc.googlesource.com/src
- 저작권: Copyright (c) 2011, The WebRTC project authors. All rights reserved.
- 라이선스: BSD 3-Clause License — 전문은 `licenses/WebRTC-BSD-3-Clause.txt` (상위 저장소의 `LICENSE`와 바이트 단위로 동일)

### react-native-webrtc (Android 앱)

- 프로젝트: react-native-webrtc — https://github.com/react-native-webrtc/react-native-webrtc
- 저작권: Copyright (c) 2017-present React Native WebRTC Community / Copyright (c) 2015-2017 Howard Yang
- 라이선스: MIT License — 전문은 `licenses/react-native-webrtc-MIT.txt`

### @config-plugins/react-native-webrtc (Expo 설정 플러그인)

- 프로젝트: expo/config-plugins — https://github.com/expo/config-plugins (`packages/react-native-webrtc`)
- 라이선스: MIT License (패키지 메타데이터에 선언되어 있고, 상위 저장소에는 별도 전문 파일이 없습니다)

## Zstandard (zstd) — BSD 3-Clause

화면 공유(BETA)의 클립보드는 zstd 형식으로 압축합니다. Android 앱은 `react-native-zstd`로 zstd 라이브러리를 포함하고, 데스크톱 앱은 Rust 크레이트 `ruzstd`로 풉니다.

- 프로젝트: Zstandard — https://github.com/facebook/zstd
- 저작권: Copyright (c) Meta Platforms, Inc. and affiliates. All rights reserved.
- 라이선스: BSD 3-Clause License(상위 프로젝트는 BSD와 GPLv2 중 선택하게 하며, 이 앱은 BSD를 따릅니다) — 전문은 `licenses/zstd-BSD-3-Clause.txt`

## 앱에 함께 들어가는 그 밖의 구성 요소

라이선스 전문은 `native/licenses/`에 있습니다. Mac 앱은 `Contents/Resources/ThirdPartyLicenses/`에, Windows 앱은 설치 폴더(와 zip)의 `ThirdPartyLicenses\`에 함께 들어갑니다. Windows에는 Mac에만 있는 터미널(Ghostty와 그 안에 묶인 것, bash-preexec)의 고지는 넣지 않습니다.

- **Mac 앱**
  - 앱 안 브라우저가 없어 브라우저 엔진(Chromium Embedded Framework)을 담지 않습니다. 웹 페이지는 기본 브라우저에서 열립니다.
  - Ghostty(터미널, GhosttyKit; 런타임 파일은 `native/tauri/vendor/ghostty/`) — MIT. 그 안에 정적으로 묶인 Oniguruma(BSD 2-Clause), FreeType(FreeType License를 따름; Portions of this software are copyright © 2026 The FreeType Project (www.freetype.org). All rights reserved.), simdutf·Wuffs(MIT를 따름), Highway(BSD 3-Clause를 따름), libpng, zlib — `Ghostty-*-LICENSE`.
  - bash-preexec — MIT.
  - Node.js는 앱에 담지 않습니다.
- **Windows 앱**: WebView2 SDK(`WebView2-LICENSE.txt`·`WebView2-NOTICE.txt`). 화면은 따로 설치된 Microsoft Edge WebView2 런타임이 그립니다. 0.4까지의 C# 앱이 담던 .NET·ASP.NET Core 런타임, Windows App SDK, Bouncy Castle, QRCoder, ZstdSharp, Win2D는 MC-125에서 그 앱과 함께 지웠습니다.
- **릴레이와 모바일 앱**: 릴레이 서버(`relay/`)와 모바일 앱(`mobile/`)의 npm 의존성(`ws`, `@noble/curves`, `@noble/hashes`, `@noble/ciphers`, Expo 등)은 각 패키지의 `LICENSE`를 따르며 `package-lock.json`에 버전이 고정되어 있습니다. Cloudflare 릴레이(`relay/cloudflare/`)의 배포 코드에는 외부 패키지가 없습니다.
- **앱 화면(맥·Windows 공통)**: 소스 미리보기와 변경사항(diff) 보기는 `@pierre/diffs`·`@pierre/highlights`·`@pierre/patches`·`@pierre/theme`·`@pierre/theming`(Apache License 2.0, `pierre-diffs-LICENSE.md`), 색칠은 Shiki(MIT, `shiki-LICENSE`, 문법과 테마는 각 원본의 라이선스를 따르며 `@shikijs/langs`·`@shikijs/themes`에 고지가 있습니다), diff 계산은 jsdiff(BSD 3-Clause, `jsdiff-LICENSE`), 터미널은 xterm.js·addon-fit(MIT, `xterm-LICENSE`·`xterm-addon-fit-LICENSE`), 아이콘은 아래의 Lucide, 그 밖에 hast-util-to-html(MIT, `hast-util-to-html-LICENSE`)·lru_map(MIT, `lru_map-LICENSE`)을 씁니다. 버전은 `native/windows/web/package-lock.json`에 고정되어 있습니다.
- **앱에 들어가는 모든 패키지**: Rust 크레이트는 `rust-crates-NOTICES.txt`, 화면의 npm 패키지(React, react-dom, @tauri-apps/api 포함)는 `page-packages-NOTICES.txt`에 라이선스 전문이 있습니다. 의존성을 더하면 `python3 scripts/third-party-notices.py`로 다시 만듭니다.
- 펫과 앱 아이콘: `assets/`(생성 기록 `generation.md`).

---

# NOTICE (English)

Mighty Code itself is distributed under the MIT License (see `LICENSE`). This file lists third-party works this repository references or includes.

## Paseo — Apache License 2.0

The relay-based mobile remote design (host and client both dialing out to a relay that forwards only ciphertext, pairing exchanged as a QR/link, and the shape of the end-to-end encryption handshake) was designed with reference to the Paseo project.

- Project: Paseo — https://github.com/getpaseo/paseo
- Copyright (c) 2025-present Mohamed Boudra
- License: Apache License, Version 2.0 — full text in `licenses/Apache-2.0.txt` and at http://www.apache.org/licenses/LICENSE-2.0

The implementations in `relay/`, `native/tauri/crates/mighty-remote/src/relay/` and `mobile/src/api/relay/` were written from the specification in `docs/relay.md`; no Paseo source files were copied. This notice is kept in the spirit of Apache License 2.0 §4 to credit the origin of the design. If Paseo code is ever incorporated directly, keep the original copyright and license headers in those files and list them here.

## WebRTC — BSD 3-Clause / MIT

The peer-to-peer video transport of the Android app's screen view (BETA) uses WebRTC. Each file under `licenses/` below is the upstream project's licence text, copied verbatim. The desktop app (Rust + Tauri since 0.5) ships no WebRTC; the WebRTC XCFramework the 0.4 Swift app embedded (stasel/WebRTC, livekit/webrtc-xcframework) went with that app in MC-125.

### WebRTC core library

The WebRTC binary react-native-webrtc carries is built from the Google-maintained WebRTC open-source project at https://webrtc.googlesource.com/src, so this core notice applies.

- Project: WebRTC — https://webrtc.org / https://webrtc.googlesource.com/src
- Copyright (c) 2011, The WebRTC project authors. All rights reserved.
- License: BSD 3-Clause License — full text in `licenses/WebRTC-BSD-3-Clause.txt` (byte-identical to the upstream `LICENSE`)

### react-native-webrtc (Android app)

- Project: react-native-webrtc — https://github.com/react-native-webrtc/react-native-webrtc
- Copyright (c) 2017-present React Native WebRTC Community / Copyright (c) 2015-2017 Howard Yang
- License: MIT License — full text in `licenses/react-native-webrtc-MIT.txt`

### @config-plugins/react-native-webrtc (Expo config plugin)

- Project: expo/config-plugins — https://github.com/expo/config-plugins (`packages/react-native-webrtc`)
- License: MIT License (declared in the package metadata; the upstream repository publishes no separate licence text file)

## Zstandard (zstd) — BSD 3-Clause

The screen-share (BETA) clipboard is compressed with zstd. The Android app carries the zstd library through `react-native-zstd`; the desktop app decodes it with the Rust crate `ruzstd`.

- Project: Zstandard — https://github.com/facebook/zstd
- Copyright: Copyright (c) Meta Platforms, Inc. and affiliates. All rights reserved.
- License: BSD 3-Clause License (upstream offers BSD or GPLv2; this app follows BSD) — full text in `licenses/zstd-BSD-3-Clause.txt`

## Other components shipped in the apps

The license texts are in `native/licenses/`. The Mac app carries them in `Contents/Resources/ThirdPartyLicenses/`, the Windows app in `ThirdPartyLicenses\` of its install folder (and zip), without the notices of the Mac-only terminal (Ghostty and what is linked into it, bash-preexec).

- **Mac app**: no browser engine (Chromium Embedded Framework is not shipped: there is no in-app browser, web pages open in the default browser). Ghostty (the terminal, GhosttyKit; its runtime files in `native/tauri/vendor/ghostty/`, MIT) with what is statically linked into it: Oniguruma (BSD 2-Clause), FreeType (under the FreeType License; Portions of this software are copyright © 2026 The FreeType Project (www.freetype.org). All rights reserved.), simdutf and Wuffs (under MIT), Highway (under BSD 3-Clause), libpng and zlib, in `Ghostty-*-LICENSE`. bash-preexec (MIT). Node.js is not shipped.
- **The app's page (Mac and Windows)**: the source preview and the diff view use `@pierre/diffs`, `@pierre/highlights`, `@pierre/patches`, `@pierre/theme` and `@pierre/theming` (Apache License 2.0, `pierre-diffs-LICENSE.md`), Shiki for the colours (MIT, `shiki-LICENSE`; its grammars and themes keep their own licences, noted in `@shikijs/langs` and `@shikijs/themes`), jsdiff for the diff (BSD 3-Clause, `jsdiff-LICENSE`), xterm.js and addon-fit for the terminal (MIT, `xterm-LICENSE`, `xterm-addon-fit-LICENSE`), Lucide for the icons (below), hast-util-to-html (MIT, `hast-util-to-html-LICENSE`) and lru_map (MIT, `lru_map-LICENSE`). Their versions are pinned in `native/windows/web/package-lock.json`.
- **Every package built into the app**: the license texts of the Rust crates are in `rust-crates-NOTICES.txt`, those of the page's npm packages (React, react-dom and @tauri-apps/api among them) in `page-packages-NOTICES.txt`. After adding a dependency, `python3 scripts/third-party-notices.py` writes both again.
- **Windows app**: the WebView2 SDK (`WebView2-LICENSE.txt`, `WebView2-NOTICE.txt`); the page is drawn by the separately installed Microsoft Edge WebView2 Runtime. The self-contained .NET and ASP.NET Core runtimes, the Windows App SDK, Bouncy Castle, QRCoder, ZstdSharp and Win2D the 0.4 C# app shipped went with that app in MC-125.

## Provider marks

The Claude, Codex (OpenAI) and Gemini marks drawn in the app come from outline data in `native/windows/web/src/conversation/providerMarks.ts`. The Claude and Gemini outlines follow Simple Icons (https://simpleicons.org, CC0 1.0); the OpenAI outline is the company's published mark. All three are trademarks of their owners (Anthropic, OpenAI, Google) and are used only to identify which company's CLI a pane runs; MightyCode is not affiliated with or endorsed by them.

The phone app draws the same outlines: the data is copied into `mobile/src/lib/provider-marks.ts` and rendered with `react-native-svg`, under the same terms.


## App page icons — ISC

Mac·Windows 앱 화면의 아이콘은 Lucide(lucide-static 1.61.0)의 도형 데이터를 `native/windows/web/src/icons/lucide.ts`로 옮겨 그립니다.

The app's page (Mac and Windows) draws Lucide icons (lucide-static 1.61.0), their shapes copied into `native/windows/web/src/icons/lucide.ts`.

- Lucide 1.61.0 — https://lucide.dev — Copyright (c) Lucide Icons and Contributors (ISC; the icons derived from Feather, Copyright (c) 2013-present Cole Bemis, MIT); `native/licenses/lucide-LICENSE`.
