<p align="center"><img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/icon.png" width="128" height="128" alt=""></p>

# moldette

[English](https://github.com/CharmingGroot/moldette/blob/main/README.md) | 한국어

이 문서는 `README.md`의 번역이다. 내용이 다르면 영어판을 따른다.

moldette는 들어오는 레코드를 사용자가 선언한 스키마와 대조하고, 레코드마다
스키마에 맞는지와 무엇이 잘못됐는지 알려 준다.

데이터가 약속한 형식과 다르게 들어오기 시작해도, 한참 뒤 테이블의 빈 필드로
드러나는 경우가 많다. 그때는 어느 레코드가 잘못됐는지 찾기 어렵다. moldette는
데이터가 들어오는 지점에서 레코드마다 결과를 알려 준다.

## 동작 방식

![레코드 네 개가 설정 파일 하나로 정한 parser, mapper, resp를 지나 결과를 하나씩 낸다. ok, paid_at을 비운 ok, total이 숫자가 아니어서 missing_required, JSON이 아니어서 malformed이다. 같은 파이프라인을 명령, HTTP 사이드카, Rust와 Kotlin 라이브러리, 브라우저에서 실행한다.](https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/architecture.ko.svg)

- **parser**는 레코드를 이름이 있는 텍스트로 읽는다.
- **mapper**는 그 텍스트로 스키마의 필드를 채우고 선언한 타입으로 변환한다.
  변환할 수 없는 텍스트이면 필드를 비운다.
- **resp**는 결과를 스키마와 비교해 레코드의 상태를 정한다.

세 단계를 설정 파일 하나로 정하고, 레코드를 읽기 전에 설정을 검사한다.

## 예시

받으려는 형식과, 필드마다 값을 읽을 위치를 선언한다.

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

다음 레코드가 들어온다고 하자.

```text input
{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","status":"paid","total":12,"paid_at":"yesterday"}
{"id":"A-3","status":"open","total":"n/a"}
not json
```

`moldette run order.yaml orders.ndjson`은 레코드마다 결과를 하나씩 낸다.

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","status":"paid","total":12.0},"emptied":["paid_at"]}
{"status":"missing_required","fields":["total"],"emptied":["total"],"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

| 결과 | 알 수 있는 것 |
|---|---|
| `ok` | 레코드가 스키마에 맞고, 필드가 선언한 타입을 갖는다 |
| `ok`이고 `emptied`에 필드가 있음 | 레코드는 맞지만, 선택 필드에 변환할 수 없는 텍스트가 있었다. 예시에서는 `"yesterday"`다 |
| `missing_required` | 값이 없는 필수 필드. `emptied`에도 있으면 변환할 수 없는 텍스트가 있었고, 없으면 읽을 텍스트가 없었다 |
| `malformed` | 레코드를 읽지 못한 이유 |

`record`는 입력에서 몇 번째 레코드인지 나타낸다.

설정은 레코드를 읽기 전에 검사한다. parser 절에 `total` 대신 `totl`을 쓰면
`moldette check order.yaml`은 다음 오류를 내고 멈춘다.

```text
error: order.yaml: schemas[0].fields[2]: required field `total` has no source in any record at line 7, column 9
warning: order.yaml: parser.fields.totl: no rule reads field `totl` at line 12, column 44
```

## 맞는 경우와 맞지 않는 경우

다음과 같은 경우에 맞는다.

- 여러 출처가 같은 대상을 서로 다른 형식으로 보내고, 하나의 스키마로 맞춰야
  한다
- 거부한 레코드마다 저장하거나, 세거나, 보낸 쪽에 돌려줄 이유가 필요하다
- 규칙을 코드가 아니라 검토하고 검사할 수 있는 파일로 관리하려 한다

다음과 같은 경우에는 맞지 않는다.

- 규칙에 조건문이나 계산이 필요하다. 설정에는 정해진 op만 있고, 그 밖의 처리는
  Rust나 Kotlin 타입으로 작성한다
- 레코드를 조인, 집계, 중복 제거하거나 나눠야 한다. 레코드 하나에 결과 하나가
  나온다
- 데이터를 가져오고 저장하는 일까지 한 도구로 하려 한다. moldette는 파일, 표준
  입력, HTTP 요청을 읽고 필드가 평평한 JSON Lines를 쓴다

## 시작하기

설치하지 않고 시험하려면 [playground](https://charminggroot.github.io/moldette/)에서
예시를 편집한다. 브라우저 안에서만 실행되며 아무것도 전송하지 않는다.

[GitHub Release](https://github.com/CharmingGroot/moldette/releases)에서
`moldette` 명령을 내려받거나 Cargo로 설치한다.

```bash
cargo install moldette-cli
```

위의 설정을 `order.yaml`로, 레코드를 `orders.ndjson`으로 저장한 뒤 실행한다.

```bash
moldette check order.yaml
moldette run order.yaml orders.ndjson
moldette explain order.yaml orders.ndjson
```

스크립트에서는 `moldette run --require-ok`를 사용한다. 스키마에 맞지 않는
레코드가 있으면 종료 코드 3을 반환한다. `moldette run --report-unknown`은
설정에 없는 필드를 나열하므로, 원본이 새 필드를 보내기 시작하면 알 수 있다.
`--report-fields`는 출력 필드마다 값이 있는 레코드 수를 표시하므로, 필드가 더
이상 들어오지 않으면 알 수 있다.

`explain`은 필드마다 읽은 텍스트, op별 출력, 변환한 값을 결과에 추가한다.
nginx access log, syslog, JSON API 응답, CSV 내보내기의 설정 예시는
[`examples/configs`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs)에 있다.

## 지원 범위

| | |
|---|---|
| 입력 | JSON, 헤더 행이 있거나 없는 CSV와 그 밖의 구분자 텍스트, `key=value` 쌍, 정규식으로 읽는 텍스트. 필드 안에 다른 형식의 본문이 있어도 된다 |
| op | trim, split, extract, replace, 대소문자 변환, 표 조회, 패턴에 따른 분류, timestamp 파싱, template으로 필드 조합 |
| 필드 채우기 | 필드 하나 또는 여러 필드 중 처음 나오는 값, fallback, 기본값, 상수 |
| 출력 타입 | string, int, float, bool, timestamp, IP 주소와 각 타입의 목록 |
| 정규식 | Rust `regex` crate의 문법. 처리 시간이 텍스트 길이에 비례한다. [`limits.backtrack_steps`](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#backtrack_steps)를 지정하면 전후방 탐색과 역참조도 사용할 수 있고, 단계 수에 상한이 있다 |
| 인코딩 | UTF-8과 EUC-KR, Shift_JIS 등 WHATWG Encoding Standard의 인코딩 |

## 실행 방법

같은 설정을 어느 방법에서나 사용한다. Kotlin 라이브러리는 다른 방법에서
사용할 수 있는 정규식 일부를 거부하며, 목록은 Kotlin README에 있다.

| | 용도 | 설치 |
|---|---|---|
| `moldette` 명령 | 파일과 표준 입력. 모든 코어를 사용하고 입력 순서를 유지한다 | Linux, macOS, Windows용 [릴리스 바이너리](https://github.com/CharmingGroot/moldette/releases) 또는 `cargo install moldette-cli` |
| `moldette-sidecar` | 어떤 언어의 애플리케이션이든 HTTP로 사용한다. [사이드카 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md) 참고 | 이미지 `ghcr.io/charminggroot/moldette-sidecar` 또는 `cargo install moldette-sidecar` |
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

빌드한 파이프라인은 변경되지 않으며 여러 스레드가 공유할 수 있다. musl
대상으로 빌드해 여러 스레드에서 레코드를 처리하는 프로그램은 전역 할당기를
지정해야 한다. 이유는 [crate 문서](https://docs.rs/moldette)에 있다.

릴리스 바이너리와 이미지에는 빌드 출처 증명이 있다.

    gh attestation verify moldette-cli-0.16.1-x86_64-unknown-linux-musl.tar.gz -R CharmingGroot/moldette

## 저장소 구성

| 디렉터리 | 내용 |
|---|---|
| [`specification/`](https://github.com/CharmingGroot/moldette/tree/main/specification) | 설정의 의미와, 두 구현이 통과해야 하는 사례 |
| [`rust/`](https://github.com/CharmingGroot/moldette/tree/main/rust) | 기준 구현. 라이브러리 crate, 명령, 사이드카, playground |
| [`kotlin/`](https://github.com/CharmingGroot/moldette/tree/main/kotlin) | JVM용 구현. 모듈 구성과 결과가 같다 |
| [`examples/configs/`](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) | 시작할 때 참고할 설정 |
| [`plugins/`](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette) | Claude Code 플러그인 |

`parser`, `mapper`, `resp`는 `moldette-core`의 공통 타입에만 의존하는 별도
crate이므로 하나씩 따로 사용할 수도 있다.

## 문서

README 외의 문서는 영어로 되어 있다.

- [설정 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md): 형식과 op별 예시
- [문제 해결](https://github.com/CharmingGroot/moldette/blob/main/docs/TROUBLESHOOTING.md): 필드가 비어 있는 이유와
  `moldette check` 메시지의 의미
- [사이드카 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md): 여러 설정, 상한, 메트릭, Kubernetes
- [명세](https://github.com/CharmingGroot/moldette/tree/main/specification): 모든 설정 키와 정확한 동작, 각 구현이 통과해야 하는
  사례
- [Claude Code 플러그인](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette): 설정 작성과 검사를 돕는다.
  `/plugin marketplace add CharmingGroot/moldette`를 실행한 뒤
  `/plugin install moldette@moldette`를 실행한다
- [변경 기록](https://github.com/CharmingGroot/moldette/blob/main/rust/CHANGELOG.md)과 [계획](https://github.com/CharmingGroot/moldette/blob/main/docs/PLAN.md)

## 상태

moldette는 0.x 버전이고 한 사람이 관리한다. minor 릴리스에서는 설정 형식, 출력,
공개 API가 바뀔 수 있고, patch 릴리스에서는 바뀌지 않는다. Rust crate 0.16과
Kotlin 모듈 0.4는 명세 0.14를 구현한다. crate는 Rust 1.88 이상이
필요하다.

## 기여

이슈는 영어와 한국어로 등록할 수 있다. pull request는 유지자가 배정한 이슈에
대해서만 받는다. 자세한 내용은 [CONTRIBUTING.md](https://github.com/CharmingGroot/moldette/blob/main/CONTRIBUTING.md)에 있다.
취약점은 [SECURITY.md](https://github.com/CharmingGroot/moldette/blob/main/SECURITY.md)에 따라 알린다.

## 라이선스

Apache-2.0. [LICENSE](https://github.com/CharmingGroot/moldette/blob/main/LICENSE) 참고.
