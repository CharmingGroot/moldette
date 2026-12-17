<p align="center"><img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/icon.png" width="128" height="128" alt=""></p>

# moldette

[English](https://github.com/CharmingGroot/moldette/blob/main/README.md) | 한국어

이 문서는 `README.md`의 번역이다. 내용이 다르면 영어판을 따른다.

moldette는 입력 레코드를 선언한 스키마로 검증하고, 적합 여부와 부적합 사유를
레코드 단위로 보고한다.

원본 데이터의 형식이 변경되면 테이블의 빈 필드로 뒤늦게 발견되는 경우가 많다.
이 시점에는 원인이 된 레코드를 특정하기 어렵다. moldette는 데이터를 수집하는
시점에 레코드별 결과를 보고한다.

## 동작 방식

![입력 레코드 4건을 parser, mapper, resp 순서로 처리한 결과. 첫째는 ok, 둘째는 paid_at의 변환에 실패한 ok, 셋째는 필수 필드 total이 없는 missing_required, 넷째는 JSON 파싱에 실패한 malformed이다. 동일한 파이프라인을 CLI, HTTP 사이드카, Rust와 Kotlin 라이브러리, 브라우저에서 실행한다.](https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/architecture.ko.svg)

- **parser**: 레코드에서 필드별 텍스트를 추출한다.
- **mapper**: 추출한 텍스트를 스키마의 필드에 매핑하고 선언한 타입으로 변환한다.
  변환에 실패한 필드는 값이 없는 상태로 처리한다.
- **resp**: 변환 결과를 스키마로 검증하고 레코드의 상태를 결정한다.

세 단계는 하나의 설정 파일로 정의하며, 설정은 레코드를 처리하기 전에 검증한다.

## 예시

입력 형식과 필드별 추출 경로를 선언한다.

```yaml
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: status, type: string}
      - {name: total, type: float, required: true}
      - {name: paid_at, type: timestamp}

parser:
  format: json
  fields: {id: /id, status: /status, total: /total, paid_at: /paid_at}

mapper:
  schema: {name: order, version: 1}

resp:
  schema: {name: order, version: 1}
```

입력 레코드는 다음과 같다.

```text input
{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","status":"paid","total":12,"paid_at":"yesterday"}
{"id":"A-3","status":"open","total":"n/a"}
not json
```

`moldette run order.yaml orders.ndjson`은 레코드별 결과를 출력한다.

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","status":"paid","total":12.0},"emptied":["paid_at"]}
{"status":"missing_required","fields":["total"],"emptied":["total"],"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

| 결과 | 의미 |
|---|---|
| `ok` | 레코드가 스키마에 적합하고, 각 필드의 값이 선언한 타입이다 |
| `ok`, `emptied`에 필드 포함 | 레코드는 적합하지만 선택 필드의 타입 변환에 실패했다. 예시에서는 `"yesterday"`이다 |
| `missing_required` | 값이 없는 필수 필드의 목록. `emptied`에도 포함된 필드는 타입 변환에 실패한 것이고, 나머지는 입력에 텍스트가 없는 것이다 |
| `malformed` | 레코드를 파싱하지 못한 사유 |

`record`는 입력에서 레코드의 순번이다.

설정은 레코드를 처리하기 전에 검증한다. parser 절에 `total` 대신 `totl`을
입력하면 `moldette check order.yaml`은 다음 오류를 출력하고 종료한다.

```text
error: order.yaml: schemas[0].fields[2]: required field `total` has no source in any record at line 7, column 9
warning: order.yaml: parser.fields.totl: no rule reads field `totl` at line 12, column 44
```

## 적용 대상

다음과 같은 경우에 적합하다.

- 동일한 대상을 서로 다른 형식으로 전송하는 여러 출처를 하나의 스키마로 통합하는
  경우
- 거부된 레코드의 사유를 저장, 집계하거나 전송 측에 회신해야 하는 경우
- 규칙을 코드가 아닌, 검토와 검증이 가능한 파일로 관리하는 경우

다음과 같은 경우에는 적합하지 않다.

- 규칙에 조건문이나 연산이 필요한 경우. 설정은 정해진 op만 제공하며, 그 외의
  처리는 Rust 또는 Kotlin 타입으로 구현한다
- 레코드의 조인, 집계, 중복 제거, 분할이 필요한 경우. 레코드 1건의 결과는
  1건이다
- 데이터의 수집과 저장까지 하나의 도구로 처리하는 경우. moldette의 입력은 파일,
  표준 입력, HTTP 요청이며, 출력은 중첩이 없는 JSON Lines이다

## 시작하기

[playground](https://charminggroot.github.io/moldette/)에서는 설치 없이 예시를
편집하고 실행할 수 있다. 브라우저에서만 실행되며 데이터를 전송하지 않는다.

[GitHub Release](https://github.com/CharmingGroot/moldette/releases)에서
`moldette` 명령을 다운로드하거나 Cargo로 설치한다.

```bash
cargo install moldette-cli
```

위의 설정을 `order.yaml`로, 레코드를 `orders.ndjson`으로 저장한 뒤 실행한다.

```bash
moldette check order.yaml
moldette run order.yaml orders.ndjson
moldette explain order.yaml orders.ndjson
```

`moldette run`은 다음 옵션을 제공한다.

| 옵션 | 동작 |
|---|---|
| `--require-ok` | 부적합 레코드가 있으면 종료 코드 3을 반환한다 |
| `--report-unknown` | 설정에 없는 입력 필드를 출력한다. 원본에 추가된 필드를 확인할 수 있다 |
| `--report-fields` | 출력 필드별로 값이 있는 레코드 수를 출력한다. 수신이 중단된 필드를 확인할 수 있다 |

`explain`은 필드별로 추출한 텍스트, op별 출력, 변환한 값을 결과에 추가한다.
nginx access log, syslog, JSON API 응답, CSV 내보내기의 설정 예시는
[`examples/configs`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs)에 있다.

## 지원 범위

| | |
|---|---|
| 입력 | JSON, 헤더 행이 있거나 없는 CSV와 그 밖의 구분자 텍스트, `key=value` 쌍, 정규식으로 추출하는 텍스트. 필드에 포함된 다른 형식의 본문도 처리한다 |
| op | trim, split, extract, replace, 대소문자 변환, 표 조회, 패턴에 따른 분류, timestamp 파싱, template으로 필드 조합 |
| 필드 채우기 | 단일 필드, 여러 필드 중 첫 번째 값, fallback, 기본값, 상수 |
| 출력 타입 | string, int, float, bool, timestamp, IP 주소와 각 타입의 목록 |
| 정규식 | Rust `regex` crate의 문법. 처리 시간이 텍스트 길이에 비례한다. [`limits.backtrack_steps`](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#backtrack_steps)를 지정하면 전후방 탐색과 역참조도 허용하며, 처리 단계 수를 제한한다 |
| 인코딩 | UTF-8과 EUC-KR, Shift_JIS 등 WHATWG Encoding Standard의 인코딩 |

## 실행 방법

모든 실행 방법에서 동일한 설정을 사용한다. Kotlin 라이브러리는 일부 정규식을
지원하지 않으며, 목록은 Kotlin README에 있다.

| | 용도 | 설치 |
|---|---|---|
| `moldette` 명령 | 파일과 표준 입력 처리. 모든 코어를 사용하며 입력 순서를 유지한다 | Linux, macOS, Windows용 [릴리스 바이너리](https://github.com/CharmingGroot/moldette/releases) 또는 `cargo install moldette-cli` |
| `moldette-sidecar` | 언어와 관계없이 애플리케이션에서 HTTP로 호출한다. [사이드카 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md) 참고 | 이미지 `ghcr.io/charminggroot/moldette-sidecar` 또는 `cargo install moldette-sidecar` |
| Rust 라이브러리 | Rust 프로그램에서 호출한다 | `cargo add moldette` |
| Kotlin 라이브러리 | Java 17 이상의 JVM에서 호출한다. [Kotlin README](https://github.com/CharmingGroot/moldette/blob/main/kotlin/README.md) 참고 | Maven Central의 `io.github.charminggroot:moldette` |

Rust에서는 다음과 같이 사용한다.

```rust
use moldette::{Context, Pipeline};
use moldette::config::{Config, Registry};

let specs = Config::from_yaml(yaml)?.build(&Registry::new())?;
let pipeline = Pipeline::from_specs(&specs)?;
for response in pipeline.process_iter(records, &Context::default()) {
    // Ok, Malformed, MissingRequired or Emptied
}
```

빌드한 파이프라인은 불변이며 여러 스레드에서 공유할 수 있다. musl
대상으로 빌드해 여러 스레드에서 레코드를 처리하는 프로그램은 전역 할당기를
지정해야 한다. 이유는 [crate 문서](https://docs.rs/moldette)에 있다.

릴리스 바이너리와 이미지에는 빌드 출처 증명이 있다.

    gh attestation verify moldette-cli-0.16.1-x86_64-unknown-linux-musl.tar.gz -R CharmingGroot/moldette

## 저장소 구성

| 디렉터리 | 내용 |
|---|---|
| [`specification/`](https://github.com/CharmingGroot/moldette/tree/main/specification) | 설정의 의미와 두 구현이 공통으로 통과해야 하는 적합성 사례 |
| [`rust/`](https://github.com/CharmingGroot/moldette/tree/main/rust) | 기준 구현. 라이브러리 crate, 명령, 사이드카, playground |
| [`kotlin/`](https://github.com/CharmingGroot/moldette/tree/main/kotlin) | JVM용 구현. 모듈 구성과 처리 결과가 Rust 구현과 동일하다 |
| [`examples/configs/`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) | 설정 예시 |
| [`plugins/`](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette) | Claude Code 플러그인 |

`parser`, `mapper`, `resp`는 `moldette-core`의 공통 타입에만 의존하는 별도
crate이므로 개별적으로 사용할 수 있다.

## 문서

README 외의 문서는 영어로 제공한다.

- [설정 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md): 형식과 op별 예시
- [문제 해결](https://github.com/CharmingGroot/moldette/blob/main/docs/TROUBLESHOOTING.md): 필드 값이 없는 원인과
  `moldette check` 메시지의 의미
- [사이드카 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md): 여러 설정, 상한, 메트릭, Kubernetes
- [명세](https://github.com/CharmingGroot/moldette/tree/main/specification): 모든 설정 키와 정확한 동작, 각 구현이 통과해야 하는
  사례
- [Claude Code 플러그인](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette): 설정의 작성과 검증을 지원한다.
  `/plugin marketplace add CharmingGroot/moldette`를 실행한 뒤
  `/plugin install moldette@moldette`를 실행한다
- [변경 기록](https://github.com/CharmingGroot/moldette/blob/main/rust/CHANGELOG.md)과 [계획](https://github.com/CharmingGroot/moldette/blob/main/docs/PLAN.md)

## 상태

moldette는 0.x 버전이며 1인이 관리한다. minor 릴리스에서는 설정 형식, 출력,
공개 API가 변경될 수 있고, patch 릴리스에서는 변경되지 않는다. Rust crate 0.16과
Kotlin 모듈 0.4는 명세 0.14를 구현한다. crate는 Rust 1.88 이상이
필요하다.

## 기여

이슈는 영어와 한국어로 등록할 수 있다. pull request는 유지자가 배정한 이슈에
대해서만 접수한다. 자세한 내용은 [CONTRIBUTING.md](https://github.com/CharmingGroot/moldette/blob/main/CONTRIBUTING.md)에 있다.
취약점은 [SECURITY.md](https://github.com/CharmingGroot/moldette/blob/main/SECURITY.md)에 따라 신고한다.

## 라이선스

Apache-2.0. [LICENSE](https://github.com/CharmingGroot/moldette/blob/main/LICENSE) 참고.
