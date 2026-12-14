# MC-173 오프라인 페어링 화면 측정

Xcode와 iOS 시뮬레이터가 있는 Mac에서 저장소 루트 기준으로 실행한다. mobile과 relay/cloudflare의 개발 의존성이 설치되어 있어야 한다. 별도 테스트 앱은 React Native Web과 WKWebView로 연결 안내와 호스트 추가 화면만 표시한다. 네트워크·카메라·저장소 호출은 막고 앱 라우터는 두 화면 사이의 이동만 처리한다. 실제 기기나 계정은 필요 없다.

## 한 번에 검사하기

```bash
node scripts/pair-simulator/check.mjs
```

Node 22 이상과 설치된 iOS 16 이상 런타임이 필요하다. 가장 최신의 일반 iOS 런타임에서 iPhone 17e를 우선 사용하고, 없으면 해당 런타임의 첫 iPhone을 쓴다. 매번 `simctl --set`으로 임시 기기 집합을 만들고 그 안에 새로 만든 기기의 UDID로만 실행한다. 실행 중인 다른 시뮬레이터와 실제 기기는 조회하지 않는다. 기기, 앱, 출력 경로를 인자로 받지 않는다.

테스트 앱 안에서 **연결 안내 → QR 스캔 → 링크 붙여넣기 → QR 스캔** 순으로 이동한다. 링크 입력란이 나타났다가 사라지고 호스트 추가 제목과 카메라 안내가 보이면 준비 신호가 기록된다. 카메라 허용, 실제 링크 입력과 호스트 연결은 하지 않는다. 빌드와 부팅은 각각 최대 120초, 앱 실행부터 신호 대기까지는 최대 15초로 제한한다. 기기를 만든 뒤 검사가 실패해도 해당 기기의 종료와 정리를 시도한다.

성공 시 표준 출력의 `output` 폴더에 `pair.png`와 `report.json`이 남는다. `readyMs`는 앱 실행부터 준비 신호까지, `capturedMs`는 실행부터 PNG 저장까지, `totalMs`는 검사 시작부터 PNG 저장까지의 누적 시간이다. 보고서의 SHA-256으로 그림을 대조할 수 있다. 자동 확인 범위는 컴포넌트 이동과 이미지 파일의 기본 형식이다. 화면 배치는 그림을 열어 직접 확인한다. 이 명령은 MCP나 모델을 호출하지 않는다.

Mac이 없는 CI에서도 `node --test scripts/tests/pair-simulator.test.mjs`로 기기 선택, 대상 격리, 실패 처리와 정리를 검사한다.

## 두 MCP를 비교할 때만

아래는 [MC-173 최초 측정](../../docs/computer-use-research.md#페어링-화면-도달-실측-mc-173-2026-12-13)을 재현하기 위한 별도 절차다. 최초 측정은 커밋 `f541da4f`의 연결 안내 → QR 스캔 구간까지만 포함했다. 현재는 링크 탭 왕복도 검사하므로 이전 수치와 구간이 다르다. [mobile-mcp](https://github.com/mobile-next/mobile-mcp#telemetry)의 사용량 전송과 [MobileBuildMCP](https://github.com/getsentry/mobilebuildmcp.com/blob/main/app/docs/_content/privacy.mdx)의 오류 전송을 끄고 두 서버를 표준 입출력으로만 호출한다. 두 도구가 외부에서 버튼을 누를 수 있다는 근거는 부족해 기본 추천은 보류한다.

다른 시뮬레이터가 켜져 있으면 측정기가 실행을 거절한다. 아래 명령은 새 시뮬레이터를 만들며 실행 후에도 꺼진 상태로 남는다.

```bash
set -eu
app=$(bash scripts/pair-simulator/build.sh)
work=$(mktemp -d)
cp scripts/pair-simulator/measure.mjs "$work/"
cd "$work"
npm install --ignore-scripts --no-audit --no-fund @mobilenext/mobile-mcp@1.0.21 mobilebuildmcp@2.7.1 @modelcontextprotocol/sdk@1.32.2 js-tiktoken@1.0.21
id=$(xcrun simctl create 'Pair component MC-173' 'iPhone 17e' 'com.apple.CoreSimulator.SimRuntime.iOS-27-2')
trap 'xcrun simctl shutdown "$id"' EXIT
xcrun simctl boot "$id"
xcrun simctl bootstatus "$id" -b
xcrun simctl install "$id" "$app"
echo "$work"
for run in 1 2 3; do
  node measure.mjs "$id"
  mkdir "$run"
  mv mcp-server-mobile.png mobilebuildmcp.png "$run/"
done
```

두 서버와 표준 입출력으로 통신하며 원격 측정을 끈다. 앱 안에서 링크 탭을 거쳐 QR 화면으로 돌아오면 다음 프레임에 준비 신호를 쓴다. 매번 이전 신호를 지우며 15초 안에 새 신호가 없으면 실패한다. 출력에는 시작부터 각 도구 응답, 화면 확인, PNG 저장까지 누적 밀리초와 도구 요청·응답의 누적 토큰 수가 나온다. 저장된 그림도 직접 확인한다. [측정 결과와 한계](../../docs/computer-use-research.md#페어링-화면-도달-실측-mc-173-2026-12-13)
