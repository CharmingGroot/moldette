use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, ChildStderr, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use moldette::Pipeline;
use moldette::config::{Config, Registry, Specs};
use moldette_spec::json::JsonResponse;

const CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moldette-config/tests/fixtures/order_api.yaml"
);
const DATA: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moldette/tests/data/order_api.ndjson"
);
const EXPORT_CONFIG: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moldette-config/tests/fixtures/order_export.yaml"
);
const EXPORT_DATA: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../moldette/tests/data/order_export.csv"
);

struct Sidecar {
    child: Child,
    stderr: BufReader<ChildStderr>,
    address: String,
}

impl Sidecar {
    fn start(options: &[&str]) -> Self {
        Self::start_with([options, &[CONFIG]].concat().as_slice())
    }

    /// Starts the sidecar with `args`, the configurations included.
    fn start_with(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_moldette-sidecar"))
            .args(["--listen", "127.0.0.1:0"])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the sidecar starts");
        let mut stderr = BufReader::new(child.stderr.take().expect("piped standard error"));
        let mut line = String::new();
        stderr.read_line(&mut line).expect("start line");
        let address = line
            .trim_end()
            .rsplit_once("listening on ")
            .map(|(_, address)| address.to_owned())
            .unwrap_or_else(|| panic!("no address in {line:?}"));
        Self {
            child,
            stderr,
            address,
        }
    }

    /// Reads the address from the next line of standard error that holds
    /// `label`.
    fn next_address(&mut self, label: &str) -> String {
        let mut line = String::new();
        self.stderr.read_line(&mut line).expect("address line");
        line.trim_end()
            .rsplit_once(label)
            .map(|(_, address)| address.to_owned())
            .unwrap_or_else(|| panic!("no {label:?} in {line:?}"))
    }

    fn connect(&self) -> TcpStream {
        connect(&self.address)
    }

    fn send(&self, request: &[u8]) -> Reply {
        send(&self.address, request)
    }

    fn get(&self, path: &str) -> Reply {
        self.send(
            format!("GET {path} HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n").as_bytes(),
        )
    }

    fn post(&self, body: &[u8]) -> Reply {
        self.post_to("/v1/process", body)
    }

    fn post_to(&self, path: &str, body: &[u8]) -> Reply {
        let mut request = format!(
            "POST {path} HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        request.extend_from_slice(body);
        self.send(&request)
    }

    /// Posts `body` from another thread while reading the reply.
    fn post_reading_while_sending(&self, body: &[u8]) -> Reply {
        let mut stream = self.connect();
        let mut writer = stream.try_clone().expect("stream clone");
        let mut request = format!(
            "POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .into_bytes();
        request.extend_from_slice(body);
        let sending = thread::spawn(move || writer.write_all(&request));
        let reply = Reply::read(&mut stream);
        sending
            .join()
            .expect("the sending thread ends")
            .expect("request is written");
        reply
    }

    fn post_chunked(&self, chunks: &[&[u8]]) -> Reply {
        let mut request = b"POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
        for chunk in chunks {
            request.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
            request.extend_from_slice(chunk);
            request.extend_from_slice(b"\r\n");
        }
        request.extend_from_slice(b"0\r\n\r\n");
        self.send(&request)
    }

    #[cfg(unix)]
    fn terminate(&mut self) {
        let status = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .expect("kill runs");
        assert!(status.success());
    }

    fn wait(&mut self) -> std::process::ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(status) = self.child.try_wait().expect("sidecar status") {
                return status;
            }
            assert!(Instant::now() < deadline, "the sidecar did not stop");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

fn connect(address: &str) -> TcpStream {
    let stream = TcpStream::connect(address).expect("connected");
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .expect("read timeout");
    stream
}

fn send(address: &str, request: &[u8]) -> Reply {
    let mut stream = connect(address);
    stream.write_all(request).expect("request is written");
    Reply::read(&mut stream)
}

impl Drop for Sidecar {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
struct Reply {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

impl Reply {
    fn read(stream: &mut TcpStream) -> Self {
        let mut reader = BufReader::new(stream);
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).expect("header line");
            if line == "\r\n" || line.is_empty() {
                break;
            }
            headers.push_str(&line.to_ascii_lowercase());
        }
        let status = headers
            .split(' ')
            .nth(1)
            .and_then(|status| status.parse().ok())
            .unwrap_or_else(|| panic!("no status in {headers:?}"));
        let mut body = Vec::new();
        if headers.contains("transfer-encoding: chunked") {
            loop {
                let mut size = String::new();
                reader.read_line(&mut size).expect("chunk size");
                let size = usize::from_str_radix(size.trim_end(), 16).expect("hex chunk size");
                let mut chunk = vec![0; size + 2];
                reader.read_exact(&mut chunk).expect("chunk");
                if size == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..size]);
            }
        } else if let Some(length) = headers
            .lines()
            .find_map(|line| line.strip_prefix("content-length: "))
        {
            body = vec![0; length.trim_end().parse().expect("content length")];
            reader.read_exact(&mut body).expect("body");
        }
        Self {
            status,
            headers,
            body,
        }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    }

    fn text(&self) -> String {
        String::from_utf8(self.body.clone()).expect("UTF-8 body")
    }

    fn lines(&self) -> Vec<serde_json::Value> {
        self.text()
            .lines()
            .map(|line| serde_json::from_str(line).expect("one JSON value per line"))
            .collect()
    }
}

fn orders() -> String {
    fs::read_to_string(DATA).expect("order API data")
}

/// The well-formed orders of the data as one JSON array, and the same records
/// one per line.
fn orders_json() -> (String, String) {
    let lines: Vec<String> = orders().lines().take(6).map(str::to_owned).collect();
    (format!("[{}]", lines.join(",\n")), lines.join("\n") + "\n")
}

fn specs(config: &str) -> Specs {
    let yaml = fs::read_to_string(config).expect("configuration");
    Config::from_yaml(&yaml)
        .expect("configuration parses")
        .build(&Registry::new())
        .expect("configuration builds")
}

fn expected(input: &str) -> String {
    expected_with(CONFIG, input)
}

fn expected_with(config: &str, input: &str) -> String {
    let specs = specs(config);
    let pipeline = Pipeline::from_specs(&specs).expect("pipeline");
    input
        .lines()
        .zip(1..)
        .map(|(line, record)| {
            let response = pipeline.process(line);
            serde_json::to_string(&JsonResponse::new(&response).record(record)).expect("JSON")
                + "\n"
        })
        .collect()
}

fn error(record: usize, message: &str) -> serde_json::Value {
    serde_json::json!({ "error": { "record": record, "message": message } })
}

#[test]
fn health_and_readiness_answer_while_running() {
    let sidecar = Sidecar::start(&[]);
    let health = sidecar.get("/healthz");
    assert_eq!((health.status, health.text().as_str()), (200, "ok\n"));
    let ready = sidecar.get("/readyz");
    assert_eq!((ready.status, ready.text().as_str()), (200, "ready\n"));
}

#[test]
fn responses_match_the_library_in_input_order() {
    let sidecar = Sidecar::start(&["--threads", "3"]);
    let input = orders().repeat(400);
    let reply = sidecar.post(input.as_bytes());
    assert_eq!(reply.status, 200);
    assert!(reply.headers.contains("content-type: application/x-ndjson"));
    assert_eq!(reply.text(), expected(&input));
}

#[test]
fn chunks_may_split_records_anywhere() {
    let sidecar = Sidecar::start(&[]);
    let input = orders();
    let chunks: Vec<&[u8]> = input.as_bytes().chunks(7).collect();
    let reply = sidecar.post_chunked(&chunks);
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), expected(&input));
}

#[test]
fn json_records_read_the_elements_of_an_array() {
    let sidecar = Sidecar::start(&["--records", "json"]);
    let orders = orders();
    let lines: Vec<&str> = orders.lines().take(6).collect();
    let array = format!("[\n{}\n]", lines.join(",\n"));
    let reply = sidecar.post(array.as_bytes());
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), expected(&lines.join("\n")));
}

#[test]
fn a_declared_body_over_the_limit_is_rejected_before_reading() {
    let sidecar = Sidecar::start(&["--max-body-bytes", "10"]);
    let reply = sidecar.post(b"{\"id\":\"A-1\"}\n");
    assert_eq!(reply.status, 413);
    assert_eq!(
        reply.lines(),
        [serde_json::json!({ "error": { "message": "the request body is larger than 10 bytes" } })]
    );
}

#[test]
fn a_streamed_body_over_the_limit_ends_with_an_error_after_the_records_before_it() {
    let sidecar = Sidecar::start(&["--max-body-bytes", "100"]);
    let first = "{\"id\":\"A-1\"}\n".repeat(3);
    let second = "{\"id\":\"A-2\"}\n".repeat(8);
    let reply = sidecar.post_chunked(&[first.as_bytes(), second.as_bytes()]);
    assert_eq!(reply.status, 200);
    let lines = reply.lines();
    assert_eq!(lines.len(), 4);
    assert_eq!(
        lines[3],
        error(4, "the request body is larger than 100 bytes")
    );
}

#[test]
fn a_record_that_is_not_utf8_ends_the_output_with_its_number() {
    let sidecar = Sidecar::start(&[]);
    let reply = sidecar.post(b"{\"id\":\"A-1\"}\n\xff\n{\"id\":\"A-3\"}\n");
    let lines = reply.lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1], error(2, "not valid UTF-8"));
}

#[test]
fn records_longer_than_the_limit_fail() {
    let sidecar = Sidecar::start(&["--max-record-bytes", "16"]);
    let reply = sidecar.post(b"{\"id\":\"A-1\"}\n{\"id\":\"A-1002-long\"}\n");
    let lines = reply.lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1], error(2, "longer than 16 bytes"));
}

#[test]
fn a_request_that_outlasts_the_time_limit_ends_with_an_error() {
    let sidecar = Sidecar::start(&["--timeout", "1"]);
    let mut stream = sidecar.connect();
    stream
        .write_all(b"POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nContent-Length: 1000\r\n\r\n{\"id\":\"A-1\"}\n")
        .expect("partial request");
    let started = Instant::now();
    let reply = Reply::read(&mut stream);
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(reply.status, 200);
    let lines = reply.lines();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1], error(2, "the request took longer than 1 seconds"));
}

#[test]
fn requests_over_the_limit_at_once_get_503() {
    let sidecar = Sidecar::start(&["--max-requests", "1", "--timeout", "5"]);
    let mut first = sidecar.connect();
    first
        .write_all(b"POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nContent-Length: 1000\r\n\r\n")
        .expect("partial request");
    thread::sleep(Duration::from_millis(300));
    let second = sidecar.post(b"{\"id\":\"A-1\"}\n");
    assert_eq!(second.status, 503);
    assert!(second.headers.contains("retry-after: 1"));
}

#[test]
fn the_health_address_answers_only_probes() {
    let mut sidecar = Sidecar::start(&["--health-listen", "127.0.0.1:0"]);
    let health = sidecar.next_address("health checks on ");
    let get = |path: &str| {
        send(
            &health,
            format!("GET {path} HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n").as_bytes(),
        )
    };
    assert_eq!(get("/healthz").status, 200);
    assert_eq!(get("/readyz").text(), "ready\n");
    let process = send(
        &health,
        b"POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nContent-Length: 2\r\n\r\n{}",
    );
    assert_eq!(process.status, 404);
    assert_eq!(sidecar.post(b"{}").status, 200);
}

#[test]
fn named_configurations_answer_at_their_paths_with_their_framing() {
    let orders = format!("orders={CONFIG}");
    let export = format!("export={EXPORT_CONFIG}");
    let sidecar = Sidecar::start_with(&["--records", "orders=json", &orders, &export]);
    let (array, lines) = orders_json();
    let reply = sidecar.post_to("/v1/process/orders", array.as_bytes());
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), expected(&lines));
    assert_eq!(
        reply.header("moldette-config-digest"),
        Some(specs(CONFIG).digest())
    );
    let csv = fs::read_to_string(EXPORT_DATA).expect("export data");
    let reply = sidecar.post_to("/v1/process/export", csv.as_bytes());
    assert_eq!(reply.text(), expected_with(EXPORT_CONFIG, &csv));
    assert_eq!(
        reply.header("moldette-config-digest"),
        Some(specs(EXPORT_CONFIG).digest())
    );
    let unnamed = sidecar.post_to("/v1/process", b"{}");
    assert_eq!(unnamed.status, 404);
    assert!(
        unnamed.text().contains("/v1/process/{name}"),
        "{}",
        unnamed.text()
    );
    let ghost = sidecar.post_to("/v1/process/ghost", b"{}");
    assert_eq!(ghost.status, 404);
    assert!(ghost.text().contains("`ghost`"), "{}", ghost.text());
    let get = sidecar.get("/v1/process/orders");
    assert_eq!(get.status, 405);
}

#[test]
fn a_record_start_prefixed_by_a_name_is_for_that_configuration() {
    let orders = format!("orders={CONFIG}");
    let export = format!("export={EXPORT_CONFIG}");
    let sidecar = Sidecar::start_with(&[
        "--records",
        "orders=multiline",
        "--record-start",
        "orders=^\\{",
        &orders,
        &export,
    ]);
    let (_, lines) = orders_json();
    let reply = sidecar.post_to("/v1/process/orders", lines.as_bytes());
    assert_eq!(reply.text(), expected(&lines));
}

#[test]
fn a_record_start_without_a_name_is_for_the_multiline_configurations() {
    let orders = format!("orders={CONFIG}");
    let export = format!("export={EXPORT_CONFIG}");
    let sidecar = Sidecar::start_with(&[
        "--records",
        "orders=multiline",
        "--record-start",
        "^\\{",
        &orders,
        &export,
    ]);
    let (_, lines) = orders_json();
    let reply = sidecar.post_to("/v1/process/orders", lines.as_bytes());
    assert_eq!(reply.text(), expected(&lines));
    let csv = fs::read_to_string(EXPORT_DATA).expect("export data");
    let reply = sidecar.post_to("/v1/process/export", csv.as_bytes());
    assert_eq!(reply.text(), expected_with(EXPORT_CONFIG, &csv));
}

#[test]
fn options_may_join_their_values_with_an_equals_sign() {
    let orders = format!("orders={CONFIG}");
    let mut sidecar = Sidecar::start_with(&[
        "--health-listen=127.0.0.1:0",
        "--records=orders=json",
        "--max-buffer-bytes=1048576",
        &orders,
    ]);
    let health = sidecar.next_address("health checks on ");
    let get = send(
        &health,
        b"GET /readyz HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(get.status, 200);
    let (array, lines) = orders_json();
    let reply = sidecar.post_to("/v1/process/orders", array.as_bytes());
    assert_eq!(reply.text(), expected(&lines));
}

#[test]
fn one_configuration_without_a_name_sends_its_digest() {
    let sidecar = Sidecar::start(&[]);
    let reply = sidecar.post(orders().as_bytes());
    assert_eq!(
        reply.header("moldette-config-digest"),
        Some(specs(CONFIG).digest())
    );
    assert_eq!(sidecar.post_to("/v1/process/orders", b"{}").status, 404);
}

/// The orders with the city of the first written as `city`.
fn orders_in(city: &[u8]) -> Vec<u8> {
    let text = orders();
    let (before, after) = text.split_once("Springfield").expect("a city to replace");
    [before.as_bytes(), city, after.as_bytes()].concat()
}

#[test]
fn a_named_encoding_decodes_and_replaced_sequences_are_counted() {
    let orders = format!("orders={CONFIG}");
    let export = format!("export={EXPORT_CONFIG}");
    let mut sidecar = Sidecar::start_with(&[
        "--metrics-listen",
        "127.0.0.1:0",
        "--encoding",
        "orders=euc-kr",
        "--invalid-bytes",
        "replace",
        &orders,
        &export,
    ]);
    let metrics = sidecar.next_address("metrics on ");
    let reply = sidecar.post_to("/v1/process/orders", &orders_in(b"\x8c\x63\xb9\xe6\x80"));
    let decoded = String::from_utf8(orders_in("똠방\u{FFFD}".as_bytes())).expect("UTF-8");
    assert_eq!(reply.text(), expected(&decoded));
    let csv = fs::read_to_string(EXPORT_DATA).expect("export data");
    let reply = sidecar.post_to("/v1/process/export", csv.as_bytes());
    assert_eq!(reply.text(), expected_with(EXPORT_CONFIG, &csv));
    let text = send(
        &metrics,
        b"GET /metrics HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n",
    )
    .text();
    for line in [
        "moldette_invalid_sequences_replaced_total{config=\"orders\"} 1",
        "moldette_invalid_sequences_replaced_total{config=\"export\"} 0",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} in\n{text}");
    }
}

#[test]
fn the_metrics_address_counts_requests_records_and_bytes() {
    let named = format!("orders={CONFIG}");
    let mut sidecar = Sidecar::start_with(&[
        "--metrics-listen",
        "127.0.0.1:0",
        "--max-body-bytes",
        "100000",
        &named,
    ]);
    let metrics = sidecar.next_address("metrics on ");
    let input = orders();
    let reply = sidecar.post_to("/v1/process/orders", input.as_bytes());
    assert_eq!(reply.status, 200);
    let too_large = vec![b'{'; 200_000];
    assert_eq!(
        sidecar.post_to("/v1/process/orders", &too_large).status,
        413
    );
    assert_eq!(sidecar.get("/v1/process/orders").status, 405);
    assert_eq!(sidecar.post_to("/v1/process/ghost", b"{}").status, 404);
    let mut statuses = std::collections::BTreeMap::new();
    for line in reply.lines() {
        let status = line["status"].as_str().expect("status").to_owned();
        *statuses.entry(status).or_insert(0) += 1;
    }
    let scrape = send(
        &metrics,
        b"GET /metrics HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(scrape.status, 200);
    assert!(
        scrape
            .header("content-type")
            .is_some_and(|value| value.starts_with("application/openmetrics-text"))
    );
    let text = scrape.text();
    let mut lines = vec![
        "moldette_requests_total{config=\"orders\",code=\"200\"} 1".to_owned(),
        "moldette_requests_total{config=\"orders\",code=\"413\"} 1".to_owned(),
        "moldette_requests_total{config=\"orders\",code=\"405\"} 1".to_owned(),
        format!(
            "moldette_received_bytes_total{{config=\"orders\"}} {}",
            input.len()
        ),
        "moldette_request_duration_seconds_count{config=\"orders\"} 1".to_owned(),
        "moldette_requests_in_progress 0".to_owned(),
    ];
    for (status, count) in statuses {
        lines.push(format!(
            "moldette_records_total{{config=\"orders\",status=\"{status}\"}} {count}"
        ));
    }
    for line in lines {
        assert!(text.lines().any(|l| l == line), "{line} in\n{text}");
    }
    assert!(!text.contains("ghost"), "{text}");
    let other = send(
        &metrics,
        b"GET /v1/process/orders HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(other.status, 404);
    assert_eq!(sidecar.get("/metrics").status, 404);
}

#[test]
fn unknown_paths_and_methods_are_refused() {
    let sidecar = Sidecar::start(&[]);
    assert_eq!(sidecar.get("/v1/explain").status, 404);
    let get = sidecar.get("/v1/process");
    assert_eq!(get.status, 405);
    assert!(get.headers.contains("allow: post"));
    let post = sidecar.send(b"POST /healthz HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
    assert_eq!(post.status, 405);
    assert!(post.headers.contains("allow: get"));
}

#[cfg(unix)]
#[test]
fn sigterm_lets_the_request_in_progress_finish() {
    let mut sidecar = Sidecar::start(&[]);
    let body = b"{\"id\":\"A-1\"}\n{\"id\":\"A-2\"}\n";
    let mut stream = sidecar.connect();
    stream
        .write_all(format!("POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len()).as_bytes())
        .expect("request head");
    stream.write_all(&body[..13]).expect("first record");
    thread::sleep(Duration::from_millis(200));
    sidecar.terminate();
    thread::sleep(Duration::from_millis(200));
    stream.write_all(&body[13..]).expect("second record");
    let reply = Reply::read(&mut stream);
    assert_eq!(reply.lines().len(), 2);
    assert!(sidecar.wait().success());
    let mut rest = String::new();
    sidecar
        .stderr
        .read_to_string(&mut rest)
        .expect("standard error");
    assert_eq!(rest, "moldette-sidecar stopped\n");
}

#[test]
fn fails_on_bad_arguments_and_configuration_before_listening() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_moldette-sidecar"))
            .args(args)
            .output()
            .expect("the sidecar runs")
    };
    for args in [
        &[][..],
        &["--threads", "0", CONFIG],
        &["--timeout", "0", CONFIG],
        &["--listen", "localhost", CONFIG],
        &["--records", "multiline", CONFIG],
        &["--max-requests", "0", CONFIG],
        &["--max-buffer-bytes", "0", CONFIG],
        &["--health-listen", "localhost", CONFIG],
        &["--record-start", "^x", CONFIG],
        &[CONFIG, CONFIG],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("Usage: moldette-sidecar"),
            "{args:?}"
        );
    }
    let missing = run(&["missing.yaml"]);
    assert_eq!(missing.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(stderr.starts_with("error: missing.yaml: "), "{stderr}");
    assert!(!stderr.contains("listening"));
}

#[test]
fn named_configurations_are_checked_before_listening() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_moldette-sidecar"))
            .args(args)
            .output()
            .expect("the sidecar runs")
    };
    let orders = format!("orders={CONFIG}");
    let export = format!("export={EXPORT_CONFIG}");
    for (args, message) in [
        (
            vec![orders.as_str(), orders.as_str()],
            "configuration `orders` is given twice",
        ),
        (
            vec!["--records", "ghost=json", orders.as_str()],
            "--records: no configuration is named `ghost`",
        ),
        (
            vec![
                "--records",
                "orders=json",
                "--records",
                "orders=lines",
                orders.as_str(),
            ],
            "--records is given twice for `orders`",
        ),
        (
            vec!["--encoding", "ghost=euc-kr", orders.as_str()],
            "--encoding: no configuration is named `ghost`",
        ),
        (
            vec!["--encoding", "replacement", orders.as_str()],
            "--encoding: `replacement` is not a supported encoding label",
        ),
        (
            vec!["--invalid-bytes", "orders=skip", orders.as_str()],
            "--invalid-bytes: `skip` is not `error` or `replace`",
        ),
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(stderr.trim_end(), format!("error: {message}"), "{args:?}");
    }
    for args in [
        vec!["bad/name=x.yaml"],
        vec![orders.as_str(), CONFIG],
        vec!["--record-start", "^x", orders.as_str(), export.as_str()],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("Usage: moldette-sidecar"),
            "{args:?}"
        );
    }
}

#[test]
fn the_last_record_needs_no_line_end() {
    let sidecar = Sidecar::start(&[]);
    let reply = sidecar.post(b"{\"id\":\"A-1\"}\n{\"id\":\"A-2\"}");
    assert_eq!(reply.text(), expected("{\"id\":\"A-1\"}\n{\"id\":\"A-2\"}"));
}

#[test]
fn a_client_reading_while_sending_is_served_with_a_small_buffer() {
    let sidecar = Sidecar::start(&["--max-buffer-bytes", "1"]);
    let input = orders().repeat(4000);
    let reply = sidecar.post_reading_while_sending(input.as_bytes());
    assert_eq!(reply.status, 200);
    assert_eq!(reply.text(), expected(&input));
}

#[test]
fn a_client_reading_after_sending_is_served_while_the_responses_fit_the_buffer() {
    let sidecar = Sidecar::start(&["--max-buffer-bytes", "268435456"]);
    let input = orders().repeat(8000);
    let mut stream = sidecar.connect();
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .expect("write timeout");
    let reply = {
        let mut request = format!(
            "POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
            input.len()
        )
        .into_bytes();
        request.extend_from_slice(input.as_bytes());
        stream.write_all(&request).expect("the whole body is read");
        Reply::read(&mut stream)
    };
    assert_eq!(reply.text(), expected(&input));
}

#[test]
fn stops_reading_the_body_while_the_response_is_not_read() {
    let sidecar = Sidecar::start(&["--threads", "1", "--max-buffer-bytes", "1048576"]);
    let total = 48 << 20;
    let mut stream = sidecar.connect();
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .expect("write timeout");
    stream
        .write_all(
            format!(
                "POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nContent-Length: {total}\r\n\r\n"
            )
            .as_bytes(),
        )
        .expect("request head");
    let chunk = "{\"id\":\"A-1\",\"total\":1}\n".repeat(4096);
    let mut sent = 0;
    while sent < total {
        let end = chunk.len().min(total - sent);
        match stream.write(&chunk.as_bytes()[..end]) {
            Ok(written) => sent += written,
            Err(_) => break,
        }
    }
    assert!(sent < total / 2, "{sent} of {total} bytes were read");
}

/// A configuration source: an HTTP server that answers every request with
/// its list, or 304 to a request that names the list's ETag.
struct ConfigSource {
    url: String,
    state: Arc<Mutex<SourceState>>,
}

struct SourceState {
    /// The list, or `None` to answer 500.
    list: Option<String>,
    version: usize,
    requests: usize,
    not_modified: usize,
}

impl ConfigSource {
    fn start(list: Option<serde_json::Value>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("source listens");
        let url = format!("http://{}/configs", listener.local_addr().expect("address"));
        let state = Arc::new(Mutex::new(SourceState {
            list: list.map(|list| list.to_string()),
            version: 1,
            requests: 0,
            not_modified: 0,
        }));
        let serving = Arc::clone(&state);
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let mut reader = BufReader::new(stream.try_clone().expect("stream clone"));
                let mut if_none_match = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("if-none-match:") {
                        if_none_match = Some(value.trim().to_owned());
                    }
                }
                let mut state = serving.lock().expect("source state");
                state.requests += 1;
                let etag = format!("\"v{}\"", state.version);
                let reply = match &state.list {
                    None => "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                    Some(_) if if_none_match.as_deref() == Some(etag.as_str()) => {
                        state.not_modified += 1;
                        "HTTP/1.1 304 Not Modified\r\nConnection: close\r\n\r\n".to_owned()
                    }
                    Some(list) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: {etag}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{list}",
                        list.len()
                    ),
                };
                drop(state);
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        Self { url, state }
    }

    fn set(&self, list: serde_json::Value) {
        let mut state = self.state.lock().expect("source state");
        state.list = Some(list.to_string());
        state.version += 1;
    }

    /// Waits for `reads` more requests to the source.
    fn wait_for_reads(&self, reads: usize) {
        let start = self.state.lock().expect("source state").requests;
        eventually("reads of the source", || {
            self.state.lock().expect("source state").requests >= start + reads
        });
    }
}

fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "no {what}");
        thread::sleep(Duration::from_millis(50));
    }
}

fn source_entry(name: &str, config: &str, records: Option<&str>) -> serde_json::Value {
    let mut entry = serde_json::json!({
        "name": name,
        "format": "yaml",
        "body": fs::read_to_string(config).expect("configuration"),
    });
    if let Some(records) = records {
        entry["records"] = records.into();
    }
    entry
}

fn start_with_source(source: &ConfigSource, args: &[&str]) -> Sidecar {
    let args = [
        &["--config-source", source.url.as_str(), "--config-poll", "1"][..],
        args,
    ]
    .concat();
    Sidecar::start_with(&args)
}

#[test]
fn configurations_from_the_source_are_loaded_replaced_and_removed() {
    let source = ConfigSource::start(Some(serde_json::json!({
        "configs": [source_entry("orders", CONFIG, Some("json"))]
    })));
    let sidecar = start_with_source(&source, &[]);
    eventually("readiness", || sidecar.get("/readyz").status == 200);
    let (array, lines) = orders_json();
    let reply = sidecar.post_to("/v1/process/orders", array.as_bytes());
    assert_eq!(reply.text(), expected(&lines));
    assert_eq!(
        reply.header("moldette-config-digest"),
        Some(specs(CONFIG).digest())
    );
    source.wait_for_reads(1);
    assert!(source.state.lock().expect("source state").not_modified > 0);

    source.set(serde_json::json!({
        "configs": [source_entry("orders", EXPORT_CONFIG, None)]
    }));
    let csv = fs::read_to_string(EXPORT_DATA).expect("export data");
    eventually("the replaced configuration", || {
        sidecar
            .post_to("/v1/process/orders", csv.as_bytes())
            .header("moldette-config-digest")
            == Some(specs(EXPORT_CONFIG).digest())
    });
    let reply = sidecar.post_to("/v1/process/orders", csv.as_bytes());
    assert_eq!(reply.text(), expected_with(EXPORT_CONFIG, &csv));

    source.set(serde_json::json!({ "configs": [] }));
    eventually("the removal", || {
        sidecar.post_to("/v1/process/orders", b"{}").status == 404
    });
}

#[test]
fn a_configuration_that_fails_to_build_keeps_the_previous_one() {
    let source = ConfigSource::start(Some(serde_json::json!({
        "configs": [source_entry("orders", CONFIG, None)]
    })));
    let mut sidecar = start_with_source(&source, &["--metrics-listen", "127.0.0.1:0"]);
    let metrics = sidecar.next_address("metrics on ");
    eventually("readiness", || sidecar.get("/readyz").status == 200);
    source.set(serde_json::json!({
        "configs": [{"name": "orders", "format": "yaml", "body": "schemas: [}"}]
    }));
    let scrape = || {
        send(
            &metrics,
            b"GET /metrics HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n\r\n",
        )
        .text()
    };
    eventually("the failed build", || {
        scrape().lines().any(|line| {
            line == "moldette_config_builds_total{config=\"orders\",result=\"error\"} 1"
        })
    });
    let input = orders();
    let reply = sidecar.post_to("/v1/process/orders", input.as_bytes());
    assert_eq!(reply.text(), expected(&input));
    let text = scrape();
    for line in [
        "moldette_config_builds_total{config=\"orders\",result=\"ok\"} 1",
        "moldette_config_source_requests_total{result=\"ok\"} 2",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} in\n{text}");
    }
}

#[test]
fn source_entries_may_set_the_decoding() {
    let mut orders = source_entry("orders", CONFIG, None);
    orders["encoding"] = "euc-kr".into();
    let mut bad = source_entry("bad", CONFIG, None);
    bad["invalid_bytes"] = "skip".into();
    let source = ConfigSource::start(Some(serde_json::json!({ "configs": [orders, bad] })));
    let sidecar = start_with_source(&source, &[]);
    eventually("readiness", || sidecar.get("/readyz").status == 200);
    let reply = sidecar.post_to("/v1/process/orders", &orders_in(b"\x8c\x63\xb9\xe6"));
    let decoded = String::from_utf8(orders_in("똠방".as_bytes())).expect("UTF-8");
    assert_eq!(reply.text(), expected(&decoded));
    assert_eq!(sidecar.post_to("/v1/process/bad", b"{}").status, 404);
}

#[test]
fn readiness_waits_for_the_first_list() {
    let source = ConfigSource::start(None);
    let sidecar = start_with_source(&source, &[]);
    source.wait_for_reads(1);
    let ready = sidecar.get("/readyz");
    assert_eq!((ready.status, ready.text().as_str()), (503, "not ready\n"));
    assert_eq!(sidecar.get("/healthz").status, 200);
    source.set(serde_json::json!({
        "configs": [source_entry("orders", CONFIG, None)]
    }));
    eventually("readiness", || sidecar.get("/readyz").status == 200);
    let input = orders();
    let reply = sidecar.post_to("/v1/process/orders", input.as_bytes());
    assert_eq!(reply.text(), expected(&input));
}

#[test]
fn files_given_at_start_are_not_replaced_by_the_source() {
    let source = ConfigSource::start(Some(serde_json::json!({
        "configs": [
            source_entry("orders", EXPORT_CONFIG, None),
            source_entry("export", EXPORT_CONFIG, None),
        ]
    })));
    let orders = format!("orders={CONFIG}");
    let sidecar = start_with_source(&source, &[&orders]);
    eventually("readiness", || sidecar.get("/readyz").status == 200);
    let input = orders_json().1;
    let reply = sidecar.post_to("/v1/process/orders", input.as_bytes());
    assert_eq!(
        reply.header("moldette-config-digest"),
        Some(specs(CONFIG).digest())
    );
    let csv = fs::read_to_string(EXPORT_DATA).expect("export data");
    let reply = sidecar.post_to("/v1/process/export", csv.as_bytes());
    assert_eq!(reply.text(), expected_with(EXPORT_CONFIG, &csv));
    source.set(serde_json::json!({ "configs": [] }));
    eventually("the removal", || {
        sidecar.post_to("/v1/process/export", b"{}").status == 404
    });
    let reply = sidecar.post_to("/v1/process/orders", input.as_bytes());
    assert_eq!(reply.status, 200);
}

#[test]
fn check_reports_a_configuration_without_running_it() {
    let sidecar = Sidecar::start(&[]);
    let yaml = fs::read_to_string(CONFIG).expect("configuration");
    let valid = sidecar.post_to("/v1/check", yaml.as_bytes());
    assert_eq!(valid.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&valid.body).expect("JSON");
    assert_eq!(body["digest"], specs(CONFIG).digest());
    let invalid = sidecar.post_to("/v1/check", b"parser: {format: json, separator: x}");
    assert_eq!(invalid.status, 422);
    let body: serde_json::Value = serde_json::from_slice(&invalid.body).expect("JSON");
    assert_eq!(body["digest"], serde_json::Value::Null);
    assert_eq!(body["messages"][0]["severity"], "error");
    let json = sidecar.post_to("/v1/check?format=json", b"{\"parser\": 1}");
    assert_eq!(json.status, 422);
    assert_eq!(sidecar.post_to("/v1/check?format=toml", b"").status, 400);
    assert_eq!(sidecar.get("/v1/check").status, 405);
}

#[test]
fn the_configuration_source_options_are_checked_before_listening() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_moldette-sidecar"))
            .args(args)
            .output()
            .expect("the sidecar runs")
    };
    for (args, message) in [
        (
            vec!["--config-source", "https://example.com/configs"],
            "error: --config-source: only http URLs are supported",
        ),
        (
            vec!["--config-source", "http://127.0.0.1:1/configs", CONFIG],
            "error: --config-source runs named configurations: give files as <name>=<config>",
        ),
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(String::from_utf8_lossy(&output.stderr).trim_end(), message);
    }
    for args in [
        vec!["--config-poll", "1", CONFIG],
        vec![
            "--config-source",
            "http://127.0.0.1:1/c",
            "--config-poll",
            "0",
        ],
    ] {
        let output = run(&args);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("Usage: moldette-sidecar"),
            "{args:?}"
        );
    }
}

#[test]
fn the_reference_time_header_or_the_arrival_time_gives_the_year() {
    let config = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../examples/configs/syslog/config.yaml"
    );
    let sidecar = Sidecar::start_with(&[config]);
    let body = "<30>Dec 31 23:59:50 web-1 orders[4721]: order A-1 saved\n\
                <30>Jan  1 00:00:20 web-1 orders[4721]: order A-2 saved\n";
    let post = |header: &str| {
        sidecar.send(
            format!(
                "POST /v1/process HTTP/1.1\r\nHost: sidecar\r\nConnection: close\r\n{header}Content-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
    };
    let times = |reply: &Reply| -> Vec<serde_json::Value> {
        reply
            .lines()
            .iter()
            .map(|line| line["fields"]["time"].clone())
            .collect()
    };

    let reply = post("Moldette-Reference-Time: 2027-01-01T00:00:30+09:00\r\n");
    assert_eq!(reply.status, 200);
    assert_eq!(
        times(&reply),
        [
            serde_json::json!("2026-12-31T23:59:50+09:00"),
            serde_json::json!("2027-01-01T00:00:20+09:00")
        ]
    );

    let arrived = post("");
    assert_eq!(arrived.status, 200);
    assert!(
        arrived.lines().iter().all(|line| line["status"] == "ok"),
        "{}",
        arrived.text()
    );

    let invalid = post("Moldette-Reference-Time: 2027-01-01\r\n");
    assert_eq!(invalid.status, 400);
    assert!(
        invalid.text().contains("moldette-reference-time"),
        "{}",
        invalid.text()
    );
}

#[test]
fn a_header_is_checked_at_the_start_of_every_request() {
    let sidecar = Sidecar::start_with(&[concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../specification/conformance/delimited-header/config.yaml"
    )]);
    for _ in 0..2 {
        // The header arrives in two chunks and without a record.
        let reply =
            sidecar.post_chunked(&[b"item;\"net; ", b"total\";note\n", b"S-1;2;x\nS-2;a;x"]);
        assert_eq!(reply.status, 200);
        let lines = reply.lines();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["status"], "ok");
        assert_eq!(lines[1]["record"], 3);
    }
    let rows = "S-1;x;2\n".repeat(2000);
    let moved = sidecar.post(format!("item;note;\"net; total\"\n{rows}").as_bytes());
    assert_eq!(
        moved.lines(),
        [error(1, "header column 1 is `note`, not `net; total`")]
    );
    assert!(sidecar.post(b"").lines().is_empty());
}
