# 적합성 코퍼스

마이티 스타일 매니페스트(schema v1)의 판정을 고정한 시험 벡터 모음입니다.
`native/tauri/crates/mighty-styles/tests/styles.rs` 의 `styles_conformance` 가 이 폴더를 읽어 고정된 엔진으로 인증합니다.

- 기준 엔진 태그: `mighty-style-engine-v1`
- 기준 엔진 커밋: `b767328c5e47654fffbde224488e5865a139ed8f`

## 폴더

| 경로 | 뜻 |
| --- | --- |
| `valid/` | 엔진이 오류 없이 받아들여야 하는 매니페스트 |
| `invalid/` | 엔진이 거절해야 하는 매니페스트. 파일 이름 줄기가 곧 기대 오류 코드입니다 |

`invalid/E_RESERVED_ID.json` 처럼 파일 이름이 기대 오류 코드가 되므로,
벡터를 더할 때 파일 이름과 실제 판정이 어긋나면 테스트가 바로 잡아냅니다.

기대 오류 코드는 사람이 추측해 적은 값이 아니라, 위 태그로 고정된 Swift 엔진에
벡터를 넣어 나온 실제 판정을 그대로 기록한 값입니다. Swift 앱은 MC-125 에서 지웠고,
지금은 그 판정을 옮긴 Rust 엔진(`mighty-styles`)이 같은 값을 내야 합니다.

## 코퍼스가 다루지 않는 오류 코드

오류 코드는 모두 54개이고, 그중 51개가 `invalid/` 에 파일로 들어 있습니다.
남은 셋은 정적 파일로 다룰 수 없어 빠졌으며 사유는 다음과 같습니다.

| 코드 | 빠진 사유 | 대신 확인하는 곳 |
| --- | --- | --- |
| `E_TOO_LARGE` | 256 KB 를 넘는 파일이라야 나오는 판정입니다. 그만한 파일을 저장소에 두면 clone 과 diff 가 무거워집니다 | `styles_conformance` 가 테스트 안에서 `MAXIMUM_BYTES + 1` 바이트를 만들어 확인합니다 |
| `E_ID_COLLISION` | 매니페스트 한 장을 읽어서는 나올 수 없는 판정입니다. 이미 등록된 다른 스타일과 id 가 겹칠 때 앱 등록 단계에서 레지스트리가 내리는 판정이라 디코더로는 닿지 않습니다 | 레지스트리(`crates/mighty-styles/src/registry.rs`)의 등록 단계 판정이라 코퍼스 검사에서 뺍니다 |
| `E_CAPABILITY_MAP` | `mighty-style-engine-v7` 부터 앱의 내장 기능 어휘가 비어 있어 어떤 매니페스트로도 나오지 않습니다. 선언한 기능 이름은 상태 맵을 보기 전에 `E_UNKNOWN_CAPABILITY` 로 먼저 거절됩니다. v6 까지 있던 `E_CAPABILITY_MAP.json` 은 v7 에서 지웠습니다 | `tests/styles.rs` 의 `styles_the_app_knows_no_built_in_feature_and_the_rules_that_name_one_are_refused_in_a_fixed_order` 가 시험용 어휘를 넣어 확인합니다 |

`styles_conformance` 는 위 셋을 제외한 51개 코드 전부가
코퍼스에 있는지, 그리고 코퍼스에 알 수 없는 코드나 위 셋이 섞이지 않았는지를 검사합니다.
엔진에 코드가 늘면 이 검사가 먼저 실패하므로 코퍼스가 조용히 뒤처지지 않습니다.

## 실행 방법

```
cd native/tauri
cargo test -p mighty-styles --test styles styles_conformance
```

`--test styles` 만 주면 같은 파일의 다른 스타일 검사도 함께 돕니다.
코퍼스가 복사본 없이 이 자리에 있는지는 `cargo test -p mighty-styles --test skeleton` 이 확인합니다.
