# MC-173 오프라인 페어링 화면 측정

Xcode와 iOS 시뮬레이터가 있는 Mac에서 저장소 루트 기준으로 실행한다. mobile과 relay/cloudflare의 개발 의존성이 설치되어 있어야 한다. 별도 테스트 앱은 React Native Web과 WKWebView로 연결 안내와 호스트 추가 화면만 표시한다. 네트워크·카메라·저장소 호출은 막고 앱 라우터는 두 화면 사이의 이동만 처리한다. 실제 기기나 계정은 필요 없다.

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

두 서버와 표준 입출력으로 통신하며 원격 측정을 끈다. 앱 안에서 연결 버튼을 찾아 누른 뒤 제목과 권한 안내가 표시되면 다음 프레임에 준비 신호를 쓴다. 매번 이전 신호를 지우며 15초 안에 새 신호가 없으면 실패한다. 출력에는 시작부터 각 도구 응답, 화면 확인, PNG 저장까지 누적 밀리초와 도구 요청·응답의 누적 토큰 수가 나온다. 저장된 그림도 직접 확인한다. [측정 결과와 한계](../../docs/computer-use-research.md#페어링-화면-도달-실측-mc-173-2026-12-13)
