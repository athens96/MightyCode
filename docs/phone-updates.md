# 폰 앱 업데이트 서버

휴대폰 앱(`mobile/`, Expo)은 APK를 다시 깔지 않고 JavaScript 번들만 새로 받을 수 있습니다(expo-updates, over-the-air). 그 업데이트를 알려 주는 서버가 Cloudflare Worker `mighty-phone-updates`입니다: `https://mighty-phone-updates.athens96.workers.dev`. 코드는 `phone-updates/`이고, 릴레이(`relay/`, [`relay-cloudflare.md`](relay-cloudflare.md))와는 따로 배포합니다. 일감은 MC-271입니다.

## 왜 따로 두는가

- EAS Update 무료 요금제로는 업데이트에 서명할 수 없습니다. 서명 없는 업데이트는 누가 바꿔치기해도 앱이 알 수 없습니다.
- 그래서 앱에 인증서(`mobile/certs/phone-update-certificate.pem`, RSA 2048)를 넣어 두고, 앱이 받은 매니페스트의 서명을 직접 확인합니다(`app.json`의 `updates.codeSigningCertificate`, `codeSigningMetadata` `keyid: "main"`, `alg: "rsa-v1_5-sha256"`). 서명이 틀리면 앱은 그 업데이트를 받지 않습니다.
- 개인 키는 저장소에 없습니다. 릴리스 쪽(GitHub `release` 환경의 비밀값 `MIGHTY_PHONE_UPDATE_SIGNING_KEY`)이 매니페스트에 서명해 R2에 올립니다. 순서는 [`release.md`](release.md)의 "폰 앱 번들 업데이트"에 있습니다.
- Worker는 키도 비밀값도 갖지 않고 아무것도 서명하지 않습니다. R2에 있는, 이미 서명된 바이트를 그대로 돌려줄 뿐입니다.

## 요청과 응답

앱은 `app.json`의 `updates.url`(`https://mighty-phone-updates.athens96.workers.dev/android/manifest`)로 이렇게 묻습니다(expo-updates 프로토콜 v1).

```
GET /android/manifest
expo-platform: android
expo-protocol-version: 1
expo-runtime-version: <40자리 소문자 16진수 fingerprint>
expo-expect-signature: sig, keyid="main", alg="rsa-v1_5-sha256"
accept: multipart/mixed,application/expo+json,application/json
```

`eas-client-id`와 가끔 `expo-fatal-error`(앱이 죽은 이유, 자유 텍스트)도 옵니다. 둘 다 믿을 수 없거나 개인적인 값이라 Worker는 요청 헤더를 로그에 남기지 않습니다. 로그에는 런타임과 결과(`update`, `no-update`, `bad-runtime` …)만 남습니다.

| 경우 | 응답 |
| --- | --- |
| `expo-platform`이 `android`가 아님 | 400, 짧은 텍스트 이유 |
| `expo-protocol-version`이 `1`이 아님 | 400 |
| `expo-runtime-version`이 `^[0-9a-f]{40}$`가 아님(대문자, 39·41자, `../x` 포함) | 400. 이 검사를 지나야만 런타임을 R2 키에 씁니다 |
| 그 런타임의 `update.json`이 없음 | 204, 본문 없음 = "업데이트 없음" |
| `update.json`이 있고 올바름 | 200, 본문은 서명된 매니페스트 그대로(바이트 단위로 같음), `content-type: application/json; charset=utf-8`, `expo-signature: <서명>` |
| `update.json`이 깨짐 | 500. 깨진 봉투는 내보내지 않습니다 |
| R2를 읽다 실패 | 503, `retry-after: 60`, 자세한 내용은 알려 주지 않습니다 |
| `GET /healthz` | 200 `ok` |
| 다른 경로 | 404 |
| 두 경로에 GET이 아닌 요청(HEAD 포함) | 405, `allow: GET` |

200과 204에는 늘 `expo-protocol-version: 1`, `expo-sfv-version: 0`, `cache-control: private, max-age=0`이 붙습니다.

응답은 multipart가 아닌 JSON 하나입니다. expo-updates는 이 형식도 받고, `expo-signature`를 본문의 UTF-8 바이트에 대한 SHA256withRSA 서명으로 확인합니다. 지시문(directive)과 `rollBackToEmbedded`는 쓰지 않습니다.

"깨짐"은 이런 경우입니다: JSON이 아님, `format`이 `mighty-phone-update-v1`이 아님, `runtimeVersion`이 요청한 런타임과 다름, `signature`가 `sig="<base64>", keyid="main"[, alg="rsa-v1_5-sha256"]` 꼴의 사전(RFC 8941)이 아님, `manifest`가 문자열이 아니거나 비었음, `manifest`를 풀어 본 `runtimeVersion`이 요청한 런타임과 다름.

## R2 구성

버킷은 데스크톱 릴리스와 같은 `mightycode`입니다(공개 주소 `https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode`). 아래는 버킷 안의 전체 키입니다. Worker의 R2 바인딩(`UPDATES`)도 버킷 기준이라 키가 `mightycode/`로 시작합니다.

- `mightycode/phone/android/<runtime>/update.json`: 그 런타임의 현재 업데이트 하나. 객체 하나라서 바꿀 때 한 번에 바뀝니다. `Cache-Control: no-cache`.

  ```json
  {"format": "mighty-phone-update-v1",
   "runtimeVersion": "<runtime>",
   "signature": "sig=\"…\", keyid=\"main\", alg=\"rsa-v1_5-sha256\"",
   "manifest": "<서명한 매니페스트 본문 그대로, JSON 문자열>"}
  ```

- `mightycode/phone/android/<runtime>/<updateId>/<sha256 hex><.ext>`: 번들을 포함한 모든 애셋. 바뀌지 않으므로 `public, max-age=31536000, immutable`. 매니페스트의 애셋 `url`은 `<공개 주소>/phone/android/<runtime>/<updateId>/<sha256 hex><.ext>`입니다. 앱은 애셋 `hash`가 없으면 확인하지 않으므로, 매니페스트의 모든 애셋(번들 포함)에 `hash`(파일 SHA-256의 base64url, 패딩 없음)가 있어야 합니다. 애셋 `key`는 파일의 MD5 hex입니다: Metro가 `dist/assets`의 파일을 그 이름으로 내보내고, 번들은 애셋을 그 값으로 찾으며, APK에 든 애셋도 같은 값으로 묶여 있습니다(SHA-256으로 두면 업데이트에서 새로 생기거나 바뀐 이미지·글꼴을 찾지 못합니다). `make-phone-update.py`는 `metadata.json`의 경로가 `dist` 밖(절대 경로, `..`, 링크)을 가리키면 거부합니다: 서명 작업에서 키 파일이 바로 옆에 있기 때문입니다.
- `mightycode/android/fingerprint.json`(이미 있음): 다운로드 페이지 APK의 런타임입니다. `release.py manifest --apk`가 APK와 함께 올립니다.

앱은 자기 런타임과 같은 `runtimeVersion`이고, 지금 돌고 있는 것보다 `createdAt`이 새로운 업데이트만 띄웁니다.

## 처음 한 번 설정

```bash
cd phone-updates
npm install
npx wrangler login     # 처음 한 번, 브라우저
npx wrangler deploy    # https://mighty-phone-updates.athens96.workers.dev
curl https://mighty-phone-updates.athens96.workers.dev/healthz   # ok
```

- `wrangler.toml`이 R2 버킷 `mightycode`를 `UPDATES`로 묶습니다. 같은 Cloudflare 계정에 그 버킷이 있어야 합니다(데스크톱 릴리스가 쓰는 버킷).
- 비밀값은 없습니다. `wrangler secret put`도 필요 없습니다.
- 코드를 바꿨을 때만 다시 배포합니다. 릴리스는 이 Worker를 배포하지 않고, 업데이트를 올릴 때도 배포할 필요가 없습니다(R2만 바뀝니다).

## 시험

```bash
cd phone-updates
npm run typecheck
npm test     # 가짜 R2 바인딩으로 Worker를 바로 부릅니다. 네트워크와 wrangler dev가 필요 없습니다
```

시험에는 시험 때마다 만드는 RSA 키로 서명한 봉투를 내려받아, 앱처럼 공개 키로 서명을 확인하는 끝까지 시험도 있습니다. CI는 `.github/workflows/mobile-relay-scripts.yml`의 `phone-updates` 작업입니다.

## 살아 있는지 보기

런타임은 다운로드 페이지 APK의 것을 쓰면 됩니다.

```bash
RUNTIME=$(curl -s https://pub-b705901d18c940159d40f58683d758ad.r2.dev/mightycode/android/fingerprint.json | python3 -c 'import json,sys; print(json.load(sys.stdin)["runtimeVersion"])')
curl -sS -D - -o /tmp/phone-manifest.json \
  -H 'expo-platform: android' \
  -H 'expo-protocol-version: 1' \
  -H "expo-runtime-version: $RUNTIME" \
  https://mighty-phone-updates.athens96.workers.dev/android/manifest
```

- `HTTP/2 204`: 그 런타임에 올린 업데이트가 없습니다. 오류가 아닙니다. 앱은 지금 쓰는 번들을 그대로 씁니다.
- `HTTP/2 200`: `expo-signature: sig="…", keyid="main", alg="rsa-v1_5-sha256"`이 있어야 하고, `/tmp/phone-manifest.json`의 `runtimeVersion`이 `$RUNTIME`과 같아야 합니다. `extra.mighty.version`이 업데이트의 버전입니다.
- `400`: 헤더가 틀렸습니다(런타임은 40자리 소문자 16진수).
- `500`: R2의 `update.json`이 깨졌습니다. 다시 올려야 합니다. 그동안 앱은 업데이트를 받지 못할 뿐 지금 번들로 계속 돕니다.
- `503`: R2를 읽지 못했습니다. 잠시 뒤 다시 봅니다.

Worker 로그는 Cloudflare 대시보드의 Workers › `mighty-phone-updates` › Observability에서 봅니다.

## 업데이트 멈추기

`mightycode/phone/android/<runtime>/update.json`을 지우면 그 런타임에는 바로 204가 나갑니다. 새로 앱을 켜는 폰은 더는 업데이트를 받지 않습니다. 이미 받은 폰은 받은 번들을 그대로 씁니다(되돌리려면 이전 번들을 새 `createdAt`으로 다시 만들어 올립니다). 애셋 파일은 지우지 않아도 됩니다.

```bash
npx wrangler r2 object delete mightycode/mightycode/phone/android/<runtime>/update.json --remote
```

`wrangler r2 object`의 첫 마디는 버킷 이름이라 `mightycode/`가 두 번 들어갑니다.
