# 메신저에서 작업 요청과 승인

데스크톱을 켜 둔 상태에서 Telegram 개인 채팅, Slack 또는 Discord 채널 중 하나를 연결할 수 있습니다. 기본값은 꺼짐입니다. 한 번에 한 사용자의 작업 하나를 추적합니다.

## 연결 전 확인

- 봇에게 준 권한으로 작업이 실행됩니다. 작업용 계정과 권한을 제한한 창을 권장합니다.
- 등록한 사용자와 채널 ID가 모두 일치할 때만 요청을 처리합니다. 다른 채널 구성원도 채널에 보낸 내용은 볼 수 있습니다. 페어링에는 본인과 봇만 있는 채널을 사용하세요.
- 진행 상태, 일부 도구 이름과 요약, 단일 선택 질문과 선택지는 메신저로 전송됩니다. 전체 대화, 도구 입력 JSON과 파일은 보내지 않습니다. 경로, 일부 코드 기호나 감지된 비밀 값이 포함된 카드는 데스크톱에서 확인합니다. 필터가 모든 민감한 문구를 알아낼 수 없으므로 민감한 내용을 다루는 창에는 연결하지 마세요.
- 도구 이름, 요약, 질문이나 선택지에 이메일 주소처럼 `@` 양쪽에 공백 없이 문자가 붙은 경우 카드 전체를 데스크톱에서만 표시합니다. 메신저에는 확인 안내만 보냅니다.
- 요약만으로 판단하기 어려우면 데스크톱에서 원문을 확인하세요. 창에서 다른 요청이 시작되면 기존 버튼은 만료됩니다. 계획 승인은 이후 편집을 개별 확인하는 방식입니다.

## 설정

앱 데이터의 `control/messenger.json`에 아래 예시 중 하나를 넣습니다. 대상 별칭마다 워크스페이스 ID와 봇 창 ID를 순서대로 넣습니다. 토큰을 저장한 파일은 본인만 읽고 쓸 수 있게 보관하세요. macOS에서 그룹이나 타인에게 파일 권한이 있으면 연결을 시작하지 않습니다.

### Telegram

전용 봇으로 [Telegram Bot API](https://core.telegram.org/bots/api#getupdates)의 getUpdates를 사용합니다. 같은 봇에 다른 수신 프로그램을 연결하지 마세요.

```json
{"token":"<bot token>","user":123456789,"targets":{"review":["<workspace ID>","<pane ID>"]}}
```

### Slack

[Socket Mode](https://docs.slack.dev/apis/events-api/using-socket-mode/)와 버튼 상호작용을 켭니다. 대상 채널의 메시지 이벤트를 구독하고 앱에 채널 메시지 전송 권한을 줍니다. app_token은 연결용 앱 토큰입니다.

```json
{"token":"<bot token>","gateway":{"provider":"slack","app_token":"<app token>","channel":"D123","user":"U123"},"targets":{"review":["<workspace ID>","<pane ID>"]}}
```

### Discord

[Gateway](https://docs.discord.com/developers/events/gateway) 메시지 본문 접근과 채널 메시지 전송을 허용한 봇을 사용합니다. [버튼 이벤트](https://docs.discord.com/developers/interactions/receiving-and-responding)는 Gateway로 받습니다.

```json
{"token":"<bot token>","gateway":{"provider":"discord","channel":"123456789","user":"987654321"},"targets":{"review":["<workspace ID>","<pane ID>"]}}
```

## 사용

1. 환경 변수 `MIGHTY_MESSENGER=1`로 데스크톱을 시작합니다.
2. 10분 내에 `control/messenger-pair`에 생성된 일회용 코드를 보냅니다. Telegram은 `/pair <코드>`, Slack과 Discord는 `!pair <코드>`입니다. 봇 토큰이나 로컬 제어 토큰을 보내지 마세요.
3. 연결 확인 후 Telegram에서는 `/run review 테스트 결과를 정리해 줘`, Slack과 Discord에서는 `!run review 테스트 결과를 정리해 줘`처럼 요청합니다. 사용 중인 창에는 새 작업이 들어가지 않습니다.
4. 연결을 끊으려면 환경 변수 없이 앱을 다시 시작합니다. 재연결할 때는 새 코드가 필요합니다.
