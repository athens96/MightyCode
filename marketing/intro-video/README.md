# 소개 영상 (MC-463)

Mighty Code의 여섯 가지를 보여 주는 소개 영상을 명령 하나로 만듭니다. 화면은 실제 앱 코드를 예시 데이터로 그린 것이라,
앱이 바뀌면 다시 만들기만 하면 됩니다. 1080p, 30fps, 한국어 자막, 배경 음악이고 내레이션은 없습니다.

```bash
npm ci                          # 처음 한 번 (자막 글꼴)
npm run film                    # 전부: out/mighty-code-intro.mp4
npm run film -- --keep-shots    # 앱 화면은 그대로 두고 영상만
npm run film -- --stills        # 1초에 한 장씩 out/stills 에 (빠른 확인)
node capture.mjs loop bot       # 이름이 loop, bot 으로 시작하는 화면만 다시
```

필요한 것: `$MIGHTY_CHROME_FOR_TESTING`, `ffmpeg`(libx264), Rust, `web/`와 `native/windows/web/`의 `npm ci`.
`film.html`을 브라우저로 열면 소리 없이 바로 재생됩니다.

## 고칠 곳

| 바꿀 것 | 파일 |
| --- | --- |
| 자막, 장면 순서와 길이, 카메라, 마지막 장면의 주소(`SITE`) | `film.js` |
| 색, 글자 크기, 창과 휴대폰 모양 | `film.html` |
| 예시 요청, 에이전트, 루프, 봇의 내용 | `demo.mjs` |
| 어떤 화면을 몇 초 시점에 찍을지 | `capture.mjs` |
| 배경 음악 | `music.mjs` |

`host.js`는 데스크톱 화면이 기다리는 앱 호스트를, `remote.tsx`는 웹 화면이 기다리는 컴퓨터를 대신합니다. 흐름 보기의 내용은
앱과 같은 Rust 코드(`mighty-graph`의 `film_projection` 예제)가 만듭니다.

## 소재와 사용 조건

| 소재 | 출처 | 조건 |
| --- | --- | --- |
| 앱·웹 화면, 로고(`site/assets/icon.png`) | 이 저장소 | 우리 것 |
| 화면 속 이름, 요청, 결과 | `demo.mjs`에서 지어낸 것 | 실제 사용자 데이터 없음 |
| 자막 글꼴 Pretendard 1.3.9 | npm `pretendard` | SIL OFL 1.1, 영상에 써도 됨 |
| 배경 음악 | `music.mjs`가 계산한 소리 | 우리 것, 외부 음원 없음 |
| 만드는 도구 Playwright, Vite, ffmpeg | npm, Homebrew | 영상에 들어가지 않음 |

앱 화면 안의 글자는 찍은 컴퓨터의 시스템 글꼴로 그려집니다. Claude, Codex, Antigravity, Ouroboros는 각 회사와 프로젝트의
이름이며 어떤 에이전트를 쓸 수 있는지 알리는 데만 씁니다.
