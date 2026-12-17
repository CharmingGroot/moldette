use moldette::config::{Config, LoadError, Position, Registry, Severity};
use moldette::framing::FramerBuilder;
use moldette::{Context, Pipeline};
use moldette_spec::json::JsonResponse;
use moldette_spec::rfc3339;
use serde_json::{Value, json};

const MAX_INPUT_BYTES: usize = 1 << 20;
const MAX_RECORDS: usize = 1_000;

/// Evaluates a request with the string keys `config` (YAML), `input`,
/// `records` (`lines` or `json`) and `reference_time` (RFC 3339, or empty).
///
/// The result has the keys `diagnostics`, the problems of the configuration;
/// `added_columns`, the header columns missing from `parser.columns`;
/// `records`, the number and text of each processed record and the fields the
/// configuration does not know; `output`, what `moldette explain` prints, one
/// line per record; and `error`, the problem that stopped the run, or `null`.
pub(crate) fn evaluate(request: &[u8]) -> Value {
    let mut result = Evaluation::default();
    let error = match serde_json::from_slice(request) {
        Ok(request) => run(&request, &mut result).err(),
        Err(err) => Some(Failure::new(format!("the request is not valid: {err}"))),
    };
    json!({
        "diagnostics": result.diagnostics,
        "added_columns": result.added_columns,
        "records": result.records,
        "output": result.output,
        "error": error.map(|error| json!({ "record": error.record, "message": error.message })),
    })
}

#[derive(Default)]
struct Evaluation {
    diagnostics: Vec<Value>,
    added_columns: Vec<String>,
    records: Vec<Value>,
    output: String,
}

struct Failure {
    record: Option<usize>,
    message: String,
}

impl Failure {
    fn new(message: String) -> Self {
        Self {
            record: None,
            message,
        }
    }

    fn at(record: usize, message: String) -> Self {
        Self {
            record: Some(record),
            message,
        }
    }
}

fn run(request: &Value, result: &mut Evaluation) -> Result<(), Failure> {
    let text = |key: &str| {
        request[key]
            .as_str()
            .ok_or_else(|| Failure::new(format!("the request has no text `{key}`")))
    };
    let (input, reference_time) = (text("input")?, text("reference_time")?);
    let framer = match text("records")? {
        "lines" => FramerBuilder::lines(),
        "json" => FramerBuilder::json(),
        other => return Err(Failure::new(format!("unknown records `{other}`"))),
    };
    let Some(pipeline) = pipeline(text("config")?, &mut result.diagnostics) else {
        return Ok(());
    };
    let context = match reference_time {
        "" => Context::default(),
        time => rfc3339::parse(time)
            .map(Context::with_reference)
            .ok_or_else(|| Failure::new(format!("`{time}` is not an RFC 3339 time")))?,
    };
    if input.len() > MAX_INPUT_BYTES {
        return Err(Failure::new(format!(
            "the input is longer than {MAX_INPUT_BYTES} bytes"
        )));
    }
    let mut record = 0;
    let mut stopped = None;
    let mut add = |raw: &str| {
        record += 1;
        if stopped.is_some() {
            return;
        }
        if record > MAX_RECORDS {
            stopped = Some(Failure::at(
                record,
                format!("the page reads at most {MAX_RECORDS} records"),
            ));
        } else if record == 1 && pipeline.has_header() {
            match pipeline.check_header(raw) {
                Ok(added) => result.added_columns = added,
                Err(err) => stopped = Some(Failure::at(record, err.reason().to_owned())),
            }
        } else {
            let (response, explain) = pipeline.explain_with(raw, &context);
            let response = JsonResponse::with_explain(&response, explain.as_ref()).record(record);
            match serde_json::to_string(&response) {
                Ok(line) => {
                    result.records.push(json!({
                        "record": record,
                        "text": raw,
                        "unknown": pipeline.unknown_fields(raw),
                    }));
                    result.output.push_str(&line);
                    result.output.push('\n');
                }
                Err(err) => stopped = Some(Failure::at(record, err.to_string())),
            }
        }
    };
    let mut framer = framer.build();
    let framed = framer
        .push(input.as_bytes(), &mut add)
        .and_then(|()| framer.finish(&mut add));
    match (stopped, framed) {
        (Some(failure), _) => Err(failure),
        (None, Err(err)) => Err(Failure::at(err.record(), err.kind().to_string())),
        (None, Ok(())) => Ok(()),
    }
}

/// Builds the pipeline, or reports why the configuration gives none.
fn pipeline(config: &str, diagnostics: &mut Vec<Value>) -> Option<Pipeline> {
    let load_error = |err: &LoadError| diagnostic("error", err.to_string(), err.position());
    let config = match Config::from_yaml(config) {
        Ok(config) => config,
        Err(err) => {
            diagnostics.push(load_error(&err));
            return None;
        }
    };
    let report = config.check();
    diagnostics.extend(report.diagnostics().iter().map(|found| {
        let severity = match found.severity() {
            Severity::Error => "error",
            _ => "warning",
        };
        diagnostic(severity, found.to_string(), found.position())
    }));
    if report.has_errors() {
        return None;
    }
    let specs = match config.build(&Registry::new()) {
        Ok(specs) => specs,
        Err(err) => {
            diagnostics.push(load_error(&err));
            return None;
        }
    };
    match Pipeline::from_specs(&specs) {
        Ok(pipeline) => Some(pipeline),
        Err(err) => {
            diagnostics.push(diagnostic("error", err.to_string(), None));
            None
        }
    }
}

fn diagnostic(severity: &str, message: String, position: Option<Position>) -> Value {
    json!({
        "severity": severity,
        "message": message,
        "line": position.map(|position| position.line()),
        "column": position.map(|position| position.column()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\
schemas:
  - name: order
    version: 1
    fields:
      - {name: id, type: string, required: true}
      - {name: total, type: float}
parser:
  format: delimited
  delimiter: ','
  header: true
  columns: [id, total]
  fields: {id: id, total: total}
  empty_as_none: true
mapper:
  schema: {name: order, version: 1}
resp:
  schema: {name: order, version: 1}
";

    fn evaluated(config: &str, input: &str, reference_time: &str) -> Value {
        let request = json!({
            "config": config,
            "input": input,
            "records": "lines",
            "reference_time": reference_time,
        });
        evaluate(request.to_string().as_bytes())
    }

    fn failed(record: Option<usize>, message: &str) -> Value {
        json!({ "record": record, "message": message })
    }

    fn numbered(output: &Value) -> Vec<Value> {
        let lines = output.as_str().expect("text").lines();
        lines
            .map(|line| serde_json::from_str(line).expect("JSON"))
            .map(|response: Value| response["record"].clone())
            .collect()
    }

    #[test]
    fn counts_the_header_as_the_first_record() {
        let result = evaluated(CONFIG, "id,total,note\nA-1,12\n,12\n", "");
        assert_eq!(result["error"], Value::Null);
        assert_eq!(result["added_columns"], json!(["note"]));
        assert_eq!(numbered(&result["output"]), [Value::Null, json!(3)]);
        assert_eq!(
            result["records"],
            json!([
                { "record": 2, "text": "A-1,12", "unknown": [] },
                { "record": 3, "text": ",12", "unknown": [] },
            ])
        );
    }

    #[test]
    fn stops_at_a_header_that_does_not_match() {
        let result = evaluated(CONFIG, "total,id\n12,A-1\n", "");
        assert_eq!(result["output"], "");
        assert_eq!(
            result["error"],
            failed(Some(1), "header column 0 is `total`, not `id`")
        );
    }

    #[test]
    fn names_the_fields_the_configuration_does_not_know() {
        let config = CONFIG
            .replace("format: delimited", "format: kv")
            .replace(
                "delimiter: ','",
                "pair_delimiter: ' '\n  key_value_delimiter: '='",
            )
            .replace("  header: true\n  columns: [id, total]\n", "");
        let result = evaluated(&config, "id=A-1 total=12\nid=A-2 amount=12\n", "");
        assert_eq!(result["diagnostics"], json!([]));
        assert_eq!(result["records"][0]["unknown"], json!([]));
        assert_eq!(result["records"][1]["unknown"], json!(["amount"]));
    }

    #[test]
    fn locates_errors_and_warnings_of_the_configuration() {
        let unknown = evaluated(&CONFIG.replace("delimiter", "delimeter"), "", "");
        assert_eq!(unknown["diagnostics"][0]["severity"], "error");
        assert_eq!(unknown["diagnostics"][0]["line"], 9);

        let unread = CONFIG.replace("total: total}", "total: total, extra: total}");
        let unread = evaluated(&unread, "id,total\nA-1,12\n", "");
        assert_eq!(unread["diagnostics"][0]["severity"], "warning");
        assert_eq!(unread["diagnostics"][0]["line"], 12);
        assert_eq!(numbered(&unread["output"]), [Value::Null]);
    }

    #[test]
    fn reports_a_missing_section() {
        let config = CONFIG.split("resp:").next().expect("sections");
        let result = evaluated(config, "id,total\n", "");
        assert_eq!(result["diagnostics"][0]["severity"], "error");
        assert_eq!(result["diagnostics"][0]["line"], Value::Null);
    }

    #[test]
    fn rejects_requests_it_cannot_run() {
        assert_eq!(
            evaluated(CONFIG, "", "yesterday")["error"],
            failed(None, "`yesterday` is not an RFC 3339 time")
        );
        assert_eq!(
            evaluate(b"{}")["error"],
            failed(None, "the request has no text `input`")
        );
        let result = evaluate(b"{");
        assert!(result["error"]["message"].is_string());
    }

    #[test]
    fn limits_the_input() {
        let long = evaluated(CONFIG, &"x".repeat(MAX_INPUT_BYTES + 1), "");
        assert_eq!(
            long["error"],
            failed(None, "the input is longer than 1048576 bytes")
        );

        let records = format!("id,total\n{}", "A-1,12\n".repeat(MAX_RECORDS));
        let many = evaluated(CONFIG, &records, "");
        assert_eq!(
            many["error"],
            failed(Some(1001), "the page reads at most 1000 records")
        );
        assert_eq!(numbered(&many["output"]).len(), MAX_RECORDS - 1);
    }
}
