<div align="center">

[English](https://github.com/CharmingGroot/moldette/blob/main/README.md) | 한국어

<img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/icon.png" width="128" height="128" alt="">

# moldette

**JSON, CSV, 로그를 원하는 스키마로 변환하는 레코드 매퍼. 규칙은 YAML로 작성합니다.**

[![crates.io](https://img.shields.io/crates/v/moldette-cli?label=crates.io)](https://crates.io/crates/moldette-cli)
[![Maven Central](https://img.shields.io/maven-central/v/io.github.charminggroot/moldette?label=maven%20central)](https://central.sonatype.com/artifact/io.github.charminggroot/moldette)
[![CI](https://github.com/CharmingGroot/moldette/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/CharmingGroot/moldette/actions/workflows/ci.yml)
[![License](https://img.shields.io/github/license/CharmingGroot/moldette)](https://github.com/CharmingGroot/moldette/blob/main/LICENSE)

[체험 페이지](https://charminggroot.github.io/moldette/) • [빠른 시작](#빠른-시작) • [설정 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md) • [예시](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) • [변경 기록](https://github.com/CharmingGroot/moldette/blob/main/rust/CHANGELOG.md)

</div>

<img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/records.gif" width="880" alt="주문이 웹 쇼핑몰의 JSON, 매장 단말기의 CSV 한 줄, 결제 로그 두 줄로 들어옵니다. moldette를 거치면 세 건은 id, status, total, paid_at을 가진 같은 스키마의 레코드가 되고, 마지막 한 건은 total이 &quot;n/a&quot;여서 missing_required가 됩니다.">

## moldette란?

같은 주문 데이터도 보내는 곳에 따라 JSON, CSV, 로그 한 줄로 형식이 다릅니다.
필드 이름과 시각 표기도 제각각입니다.

moldette는 이런 레코드를 읽어 원하는 스키마로 바꿉니다. 값을 어디서 읽고 어떻게
변환할지 YAML 파일에 작성하면 되므로, 형식이 하나 늘 때마다 변환 코드를 새로 짤
필요가 없습니다.

- **다양한 형식을 읽습니다.** JSON, CSV, `key=value`, 로그를 읽고, 로그 안에 JSON이
  들어 있는 경우도 처리합니다.
- **값을 정리하고 변환합니다.** 추출, 치환, 표 조회, 패턴 분류, 시각 파싱, 여러 필드
  합치기를 조합할 수 있습니다.
- **스크립트를 작성할 필요가 없습니다.** 규칙은 YAML 키로 작성하고, 여러 필드로
  계산하는 값만 한 줄 표현식으로 작성합니다. 모든 규칙은 실행하기 전에 검사합니다.
- **필요한 변환을 직접 추가할 수 있습니다.** 기본 변환으로 부족하면 Rust나 Kotlin
  애플리케이션에서 변환이나 입력 형식을 등록하고, YAML에서 이름으로 사용합니다.
- **결과를 스키마로 검증합니다.** 실패한 레코드는 이유와 함께 남기고 나머지는 계속
  처리합니다.
- **설정의 실수를 미리 찾습니다.** 실행하기 전에 잘못된 필드 이름이나 규칙을 줄
  번호와 함께 알려 줍니다.
- **어디서든 같은 설정을 씁니다.** 명령줄, HTTP, Rust, Kotlin에서 같은 파일을 사용할
  수 있습니다.

## 빠른 시작

설치하기 전에 [체험 페이지](https://charminggroot.github.io/moldette/)에서 먼저
써 볼 수 있습니다. 브라우저 안에서만 실행되고 데이터를 외부로 보내지 않습니다.

명령은 Cargo로 설치하거나 Linux, macOS, Windows용
[릴리스 바이너리](https://github.com/CharmingGroot/moldette/releases)를 받으면
됩니다.

```bash
cargo install moldette-cli
```

아래 내용을 `order.yaml`로 저장합니다.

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

입력은 `orders.ndjson`으로 저장합니다.

```text input
{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"}
{"id":"A-2","status":"paid","total":12,"paid_at":"yesterday"}
{"id":"A-3","status":"open","total":"n/a"}
not json
```

이제 실행합니다.

```bash
moldette run order.yaml orders.ndjson
```

```json output
{"status":"ok","fields":{"id":"A-1","status":"paid","total":25.5,"paid_at":"2026-11-18T09:30:00Z"},"emptied":[]}
{"status":"ok","fields":{"id":"A-2","status":"paid","total":12.0},"emptied":["paid_at"],"emptied_by":{"paid_at":"type"}}
{"status":"missing_required","fields":["total"],"emptied":["total"],"emptied_by":{"total":"type"},"record":3}
{"status":"malformed","reason":"invalid JSON: expected ident at line 1 column 2","record":4}
```

| 상태 | 의미 |
|---|---|
| `ok` | 스키마에 맞는 레코드입니다. `emptied`에 필드가 있으면 `"yesterday"`처럼 변환하지 못한 값이 있었지만, 선택 필드라서 통과한 것입니다. `emptied_by`는 값을 거부한 곳을 알려 줍니다. op이면 그 이름, 필드 타입에 맞지 않으면 `type`입니다. |
| `missing_required` | 필수 필드에 값이 없습니다. 같은 필드가 `emptied`에도 있으면 값은 있었지만 변환하지 못한 것입니다. |
| `malformed` | 레코드 자체를 읽지 못했습니다. |

`moldette check`는 YAML 파일의 실수를 찾습니다. `parser`에 `total` 대신 `totl`을
쓰면 이렇게 알려 줍니다.

```text
error: order.yaml: schemas[0].fields[2]: required field `total` has no source in any record at line 7, column 9
warning: order.yaml: parser.fields.totl: no rule reads field `totl` at line 12, column 44
```

`moldette test`는 예시 레코드의 결과가 적어 둔 값과 같은지 확인합니다. 규칙을
바꿔서 다른 레코드의 값이 달라지면 알 수 있습니다. 자세한 내용은
[예시 레코드](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#example-records)에
있습니다.

주기적으로 실행할 때는 다음 옵션이 유용합니다.

| 옵션 | 동작 |
|---|---|
| `--require-ok` | 실패한 레코드가 하나라도 있으면 종료 코드 3으로 끝납니다 |
| `--report-unknown` | 설정에 없는 입력 필드를 보여 줍니다. 새로 생긴 필드를 알아챌 수 있습니다 |
| `--report-fields` | 필드별로 값이 있는 레코드 수를 셉니다. 사라진 필드를 알아챌 수 있습니다 |

## 애플리케이션에서 사용하기

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/runtimes-dark.ko.svg">
  <img src="https://raw.githubusercontent.com/CharmingGroot/moldette/main/docs/images/runtimes.ko.svg" alt="동일한 설정을 moldette 명령, moldette-sidecar HTTP 서버, Rust와 Kotlin 라이브러리, 브라우저 체험 페이지에서 실행해 같은 결과를 얻습니다.">
</picture>

<details open>
<summary><b>HTTP</b> - 어떤 언어에서든 사이드카로</summary>

사이드카를 애플리케이션 옆에 실행하면 어떤 언어에서든 HTTP로 사용할 수 있습니다.

```bash
cargo install moldette-sidecar
moldette-sidecar order.yaml

# 다른 터미널에서
curl --data-binary @orders.ndjson http://127.0.0.1:8095/v1/process
```

컨테이너 이미지 `ghcr.io/charminggroot/moldette-sidecar`도 있습니다. Kubernetes,
메트릭, 여러 설정을 함께 쓰는 방법은 [사이드카 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md)에
있습니다.

</details>

<details>
<summary><b>Rust</b> - 라이브러리로</summary>

`cargo add moldette`로 추가합니다. 파이프라인 하나를 여러 스레드가 함께 쓸 수
있습니다.

```rust
use moldette::{Context, Pipeline};
use moldette::config::{Config, Registry};

let specs = Config::from_yaml(yaml)?.build(&Registry::new())?;
let pipeline = Pipeline::from_specs(&specs)?;
for response in pipeline.process_iter(records, &Context::default()) {
    // Ok, Malformed, MissingRequired or Emptied
}
```

직접 만든 변환이나 입력 형식은 `Registry`에 등록합니다([방법](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#formats-and-ops-registered-by-programs)).

musl로 빌드해 여러 스레드를 쓴다면 전역 할당기를 지정하세요. 이유는
[crate 문서](https://docs.rs/moldette)에 있습니다.

</details>

<details>
<summary><b>Kotlin과 Java</b> - JVM 라이브러리로</summary>

Maven Central의 `io.github.charminggroot:moldette`를 추가합니다. Java 17 이상이
필요합니다.

```kotlin
val specs = Config.fromYaml(yaml).build(Registry())
val pipeline = Pipeline.fromSpecs(specs)
val response = pipeline.process(record)
```

직접 만든 변환이나 입력 형식은 Rust와 마찬가지로 `Registry`에 등록합니다.

결과는 Rust 버전과 같지만 일부 정규식은 지원하지 않습니다. 목록은
[Kotlin README](https://github.com/CharmingGroot/moldette/blob/main/kotlin/README.md)에 있습니다.
표현식은 아직 Rust 버전에서만 사용할 수 있습니다.

</details>

<details>
<summary><b>Claude Code</b> - 설정 작성을 돕는 플러그인</summary>

[플러그인](https://github.com/CharmingGroot/moldette/tree/main/plugins/moldette)을 설치하면 샘플 레코드로 설정을 만들거나 필드가
비어 있는 이유를 찾을 때 도움을 받을 수 있습니다.

```text
/plugin marketplace add CharmingGroot/moldette
/plugin install moldette@moldette
```

</details>

## 지원하는 기능

| | |
|---|---|
| 입력 | JSON, CSV를 비롯한 구분자 텍스트, `key=value`, 정규식으로 읽을 수 있는 텍스트. 필드 안에 다른 형식이 들어 있어도 됩니다. |
| 변환 | 공백 제거, 분리, 추출, 치환, 대소문자 변환, 표 조회, 패턴 분류, 시각 파싱, 여러 필드 합치기 |
| 표현식(실험 기능) | `round(float(price) * int(quantity), 2)`처럼 여러 필드로 값을 계산. 타입은 첫 레코드를 처리하기 전에 검사 |
| 빈 값 처리 | 여러 필드를 순서대로 찾고, 없으면 대체값, 기본값, 상수 사용 |
| 조건 | 다른 필드의 텍스트가 같거나 패턴에 맞을 때, 필드가 있거나 없을 때, 숫자가 기준보다 크거나 작을 때만 규칙 적용 |
| 분류 | 여러 패턴과 조건 중 처음 맞는 규칙을 찾아 코드, 분류, 등급 같은 필드 여러 개를 한 번에 채움 |
| 타입 | string, int, float, bool, timestamp, IP 주소와 각 타입의 목록 |
| 정규식 | Rust `regex` crate의 문법을 선형 시간에 처리합니다. [단계 수 제한](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#backtrack_steps)을 지정하면 전후방 탐색과 역참조도 쓸 수 있습니다. |
| 인코딩 | UTF-8, EUC-KR, Shift_JIS 등 WHATWG Encoding Standard의 모든 인코딩 |

## 성능

`moldette run` 0.17.0을 [예제 설정](https://github.com/CharmingGroot/moldette/tree/main/examples/configs) 세 개로 실행한 결과입니다. 입력은 각각
524 MB이고 출력은 `/dev/null`로 보냈습니다.

| 입력 | 레코드 | 스레드 | 시간 | 처리량 | 초당 레코드 | 최대 메모리 |
|---|---:|---:|---:|---:|---:|---:|
| nginx access log (`access-log`) | 3,859,650 | 10 | 0.99 s | 528 MB/s | 3,889,000 | 56 MiB |
| | | 1 | 8.46 s | 62 MB/s | 456,000 | 11 MiB |
| 주문 JSON 배열 (`json-api`) | 1,950,920 | 10 | 1.23 s | 427 MB/s | 1,588,000 | 12 MiB |
| | | 1 | 4.28 s | 123 MB/s | 456,000 | 8 MiB |
| 주문 항목 CSV (`csv-export`) | 8,091,958 | 10 | 1.16 s | 451 MB/s | 6,955,000 | 28 MiB |
| | | 1 | 9.50 s | 55 MB/s | 852,000 | 6 MiB |

수치는 10코어(성능 코어 4개, 효율 코어 6개) Apple M4, macOS에서 10회 실행한
중앙값입니다. access log는 51,462줄 표본을 반복한 것이고, 주문과 주문 항목은 생성한
데이터입니다. 모든 레코드의 결과는 `ok`입니다. 입력, 규칙, 기계가 다르면 수치도
달라집니다.

## 다른 도구가 나은 경우

- 규칙에 스크립트 언어가 필요할 때. [표현식](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md#expressions)으로
  필드 값을 계산할 수 있지만 반복문과 변수는 없습니다. 그 이상은 Rust나 Kotlin에서
  등록한 변환으로 작성합니다.
- 레코드를 조인, 집계, 중복 제거하거나 나눠야 할 때. moldette는 레코드를 한 건씩만
  봅니다.
- 데이터를 가져와 저장하는 일까지 맡기고 싶을 때. moldette는 파일, 표준 입력, HTTP
  요청을 읽고 JSON Lines를 출력합니다.

## 문서

README 외의 문서는 영어로 되어 있습니다.

- [설정 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/CONFIGURATION.md): 형식과 변환별 예시
- [문제 해결](https://github.com/CharmingGroot/moldette/blob/main/docs/TROUBLESHOOTING.md): 필드가 비어 있는 이유와
  `moldette check` 메시지
- [사이드카 안내](https://github.com/CharmingGroot/moldette/blob/main/docs/SIDECAR.md)
- [설정 예시](https://github.com/CharmingGroot/moldette/tree/main/examples/configs): nginx access log, syslog, JSON API 응답, 유형이 여러 가지인 이벤트, CSV
- [직접 읽은 행 넘기기](https://github.com/CharmingGroot/moldette/tree/main/examples/reader-rows): CSV 파일을 이미 직접 읽는
  프로그램이 mapper와 resp 레이어만 사용하는 예시
- [명세](https://github.com/CharmingGroot/moldette/tree/main/specification): 모든 설정 키의 정확한 동작과 Rust, Kotlin 버전이 함께
  통과하는 테스트 사례
- [계획](https://github.com/CharmingGroot/moldette/blob/main/docs/PLAN.md)

## 프로젝트 상태

moldette는 0.x 버전이고 혼자 관리하고 있습니다. minor 릴리스에서는 설정 형식, 출력,
API가 바뀔 수 있고 patch 릴리스에서는 바뀌지 않습니다. Rust crate는 Rust 1.88
이상이 필요합니다.
1.0부터 유지하는 범위는 [호환성 문서](https://github.com/CharmingGroot/moldette/blob/main/docs/COMPATIBILITY.md)에 있습니다.

릴리스 바이너리와 이미지에는 빌드 출처 증명이 있어 직접 확인할 수 있습니다.

```bash
gh attestation verify moldette-cli-0.23.0-x86_64-unknown-linux-musl.tar.gz -R CharmingGroot/moldette
```

## 기여

버그 제보와 제안은 [이슈](https://github.com/CharmingGroot/moldette/issues)에
한국어나 영어로 남겨 주세요. pull request는 이슈를 배정받은 뒤에 올려 주세요.
자세한 내용은 [CONTRIBUTING.md](https://github.com/CharmingGroot/moldette/blob/main/CONTRIBUTING.md)에 있고, 취약점은
[SECURITY.md](https://github.com/CharmingGroot/moldette/blob/main/SECURITY.md)를 따라 알려 주세요.

## 라이선스

[Apache-2.0](https://github.com/CharmingGroot/moldette/blob/main/LICENSE)
