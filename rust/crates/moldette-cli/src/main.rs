//! The `moldette` command, which checks a configuration and runs it over
//! records.

mod check;
mod examples;
mod fields;
mod lineage;
mod load;
mod run;
mod unknown;

use std::env;
use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::ExitCode;
use std::thread;

use moldette::Context;
use moldette::framing::{FramerBuilder, InvalidBytes};
use run::{Mode, Options};

// The static Linux binaries link musl, whose allocator serializes threads.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const USAGE: &str = "\
Usage: moldette check <config>
       moldette run [options] <config> [input]
       moldette explain [options] <config> [input]
       moldette test [options] <config> <examples>

Commands:
  check  Report what the configuration gets wrong, then print its digest and
         lineage as JSON
  run    Process each record of the input file, or of standard input, and
         print one JSON response per line, with the number of the record
         unless it is `ok`; status counts follow on standard error
  explain  Same as run, with how each output field was filled added to every
           response
  test   Process each record of the examples file, print the values that
         differ from the ones expected and the classifier rules that applied
         to no example, and exit with status 3 when a value differs

Options (an option and its value may also be joined with `=`, as in
`--threads=4`):
  --threads <n>           Threads that parse and map records; the default is
                          the number of available cores. Output keeps the
                          input order.
  --records <how>         How the input splits into records: `lines`, one per
                          line (the default); `multiline`, see
                          --record-start; `json`, one per JSON value, or per
                          element of a top-level array
  --record-start <regex>  For `multiline`, the pattern of a line that starts a
                          record; each following line that does not match
                          joins it
  --encoding <label>      The encoding of the input, by a label of the WHATWG
                          Encoding Standard such as `euc-kr` or `shift_jis`;
                          the default is UTF-8. A byte order mark of the
                          encoding at the start is dropped
  --invalid-bytes <what>  What a byte sequence the encoding cannot decode
                          does: `error` stops at its record (the default);
                          `replace` puts U+FFFD in its place and adds the
                          number replaced to the status counts
  --reference-time <time> An RFC 3339 time, such as when the input was
                          received; a timestamp whose format reads no year
                          and that has no `year` argument takes the year
                          that puts it closest to this time
  --require-ok            Exit with status 3 when a response is not `ok`; the
                          output is the same
  --report-unknown        After the status counts, list the fields of the
                          records that the configuration neither reads nor
                          names in `parser.ignored`; `json` and `kv` only
  --report-fields         After the status counts, list the fields of the
                          output schema with the number of `ok` records that
                          have a value for them
  --require-all-rules     For `test`, exit with status 3 when a classifier
                          rule applied to no example
`test` takes --reference-time and --require-all-rules only.

Exit status: 0 when every record was processed, 1 on an error in the
configuration, the examples, the input or the output, 2 on an invalid command
line.

A configuration or examples file whose name ends in `.json` is read as JSON,
any other as YAML. Only built-in formats and ops are available. An input file whose name
ends in `.gz` is decompressed. A CSV header row needs `header: true` in the
parser section.";

const USAGE_ERROR: u8 = 2;

fn main() -> ExitCode {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let require_ok = take_flag(&mut args, "--require-ok");
    let report_unknown = take_flag(&mut args, "--report-unknown");
    let report_fields = take_flag(&mut args, "--report-fields");
    let require_all_rules = take_flag(&mut args, "--require-all-rules");
    let mut option = |name| take_option(&mut args, name);
    let (
        Ok(threads),
        Ok(records),
        Ok(record_start),
        Ok(encoding),
        Ok(invalid_bytes),
        Ok(reference_time),
    ) = (
        option("--threads"),
        option("--records"),
        option("--record-start"),
        option("--encoding"),
        option("--invalid-bytes"),
        option("--reference-time"),
    )
    else {
        return usage_error();
    };
    let run_options = threads.is_some()
        || records.is_some()
        || record_start.is_some()
        || encoding.is_some()
        || invalid_bytes.is_some()
        || require_ok
        || report_unknown
        || report_fields;
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if let [_, rest @ ..] = args.as_slice()
        && let Some(option) = rest.iter().find(|arg| is_option(arg))
    {
        eprintln!(
            "error: unexpected option `{}`; `moldette --help` lists the options",
            option.display()
        );
        return ExitCode::from(USAGE_ERROR);
    }
    match args.as_slice() {
        [command, config]
            if command == "check"
                && !run_options
                && !require_all_rules
                && reference_time.is_none() =>
        {
            check::run(Path::new(config))
        }
        [command, config, examples] if command == "test" && !run_options => {
            match context(reference_time) {
                Ok(context) => examples::run(
                    Path::new(config),
                    Path::new(examples),
                    &context,
                    require_all_rules,
                ),
                Err(code) => code,
            }
        }
        [command, config, input @ ..] if input.len() <= 1 && !require_all_rules => {
            let (Some(mode), Ok(threads)) = (mode(command), parse_threads(threads)) else {
                return usage_error();
            };
            let Ok(invalid_bytes) = parse_invalid_bytes(invalid_bytes.as_deref()) else {
                return usage_error();
            };
            let framer = match framer(records.as_deref(), record_start, encoding) {
                Ok(framer) => framer.invalid_bytes(invalid_bytes).build(),
                Err(code) => return code,
            };
            let splits_lines = records.as_deref().is_none_or(|records| records == "lines");
            let context = match context(reference_time) {
                Ok(context) => context,
                Err(code) => return code,
            };
            run::run(
                Path::new(config),
                input.first().map(Path::new),
                framer,
                Options {
                    mode,
                    threads,
                    context,
                    report_replacements: invalid_bytes == InvalidBytes::Replace,
                    require_ok,
                    report_unknown,
                    report_fields,
                    splits_lines,
                },
            )
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("moldette {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage_error(),
    }
}

fn is_option(arg: &OsString) -> bool {
    arg.to_str().is_some_and(|arg| arg.starts_with("--"))
}

fn take_flag(args: &mut Vec<OsString>, name: &str) -> bool {
    match args.iter().position(|arg| arg == name) {
        Some(i) => {
            args.remove(i);
            true
        }
        None => false,
    }
}

/// Takes the first `<name> <value>` or `<name>=<value>` from `args`.
fn take_option(args: &mut Vec<OsString>, name: &str) -> Result<Option<String>, ()> {
    let joined = |arg: &OsString| {
        arg.to_str()
            .and_then(|arg| arg.strip_prefix(name)?.strip_prefix('='))
            .map(str::to_owned)
    };
    let Some(i) = args
        .iter()
        .position(|arg| arg == name || joined(arg).is_some())
    else {
        return Ok(None);
    };
    if let Some(value) = joined(&args[i]) {
        args.remove(i);
        return Ok(Some(value));
    }
    let value = args
        .get(i + 1)
        .and_then(|value| value.to_str())
        .map(str::to_owned);
    args.drain(i..(i + 2).min(args.len()));
    value.map(Some).ok_or(())
}

fn parse_threads(threads: Option<String>) -> Result<NonZeroUsize, ()> {
    match threads {
        Some(threads) => threads.parse().map_err(drop),
        None => Ok(available_threads()),
    }
}

fn framer(
    records: Option<&str>,
    record_start: Option<String>,
    encoding: Option<String>,
) -> Result<FramerBuilder, ExitCode> {
    let framer = match (records, record_start) {
        (None | Some("lines"), None) => FramerBuilder::lines(),
        (Some("json"), None) => FramerBuilder::json(),
        (Some("multiline"), Some(start)) => FramerBuilder::multiline(&start).map_err(|err| {
            eprintln!("error: --record-start: {err}");
            ExitCode::from(USAGE_ERROR)
        })?,
        _ => return Err(usage_error()),
    };
    match encoding {
        None => Ok(framer),
        Some(label) => framer.encoding(&label).map_err(|_| {
            eprintln!("error: --encoding: `{label}` is not a supported encoding label");
            ExitCode::from(USAGE_ERROR)
        }),
    }
}

fn parse_invalid_bytes(value: Option<&str>) -> Result<InvalidBytes, ()> {
    match value {
        None | Some("error") => Ok(InvalidBytes::Error),
        Some("replace") => Ok(InvalidBytes::Replace),
        Some(_) => Err(()),
    }
}

fn context(reference_time: Option<String>) -> Result<Context, ExitCode> {
    match reference_time {
        None => Ok(Context::default()),
        Some(text) => moldette_spec::rfc3339::parse(&text)
            .map(Context::with_reference)
            .ok_or_else(|| {
                eprintln!("error: --reference-time: `{text}` is not an RFC 3339 time");
                ExitCode::from(USAGE_ERROR)
            }),
    }
}

fn available_threads() -> NonZeroUsize {
    thread::available_parallelism().unwrap_or(NonZeroUsize::MIN)
}

fn mode(command: &OsString) -> Option<Mode> {
    match command.to_str()? {
        "run" => Some(Mode::Run),
        "explain" => Some(Mode::Explain),
        _ => None,
    }
}

fn usage_error() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(USAGE_ERROR)
}
