//! The `moldette` command, which checks a configuration and runs it over
//! records.

mod check;
mod lineage;
mod load;
mod run;

use std::env;
use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::ExitCode;
use std::thread;

use moldette::Context;
use moldette::framing::FramerBuilder;
use run::Mode;

// The static Linux binaries link musl, whose allocator serializes threads.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const USAGE: &str = "\
Usage: moldette check <config>
       moldette run [options] <config> [input]
       moldette explain [options] <config> [input]

Commands:
  check  Report what the configuration gets wrong, then print its digest and
         lineage as JSON
  run    Process each record of the input file, or of standard input, and
         print one JSON response per line; status counts follow on standard
         error
  explain  Same as run, with how each output field was filled added to every
           response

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
  --reference-time <time> An RFC 3339 time, such as when the input was
                          received; a timestamp whose format reads no year
                          and that has no `year` argument takes the year
                          that puts it closest to this time

A configuration file whose name ends in `.json` is read as JSON, any other as
YAML. Only built-in formats and ops are available. An input file whose name
ends in `.gz` is decompressed. With `lines`, a CSV header row is a record too.";

const USAGE_ERROR: u8 = 2;

fn main() -> ExitCode {
    let mut args: Vec<OsString> = env::args_os().skip(1).collect();
    let (Ok(threads), Ok(records), Ok(record_start), Ok(reference_time)) = (
        take_option(&mut args, "--threads"),
        take_option(&mut args, "--records"),
        take_option(&mut args, "--record-start"),
        take_option(&mut args, "--reference-time"),
    ) else {
        return usage_error();
    };
    let options = threads.is_some()
        || records.is_some()
        || record_start.is_some()
        || reference_time.is_some();
    match args.as_slice() {
        [command, config] if command == "check" && !options => check::run(Path::new(config)),
        [command, config, input @ ..] if input.len() <= 1 => {
            let (Some(mode), Ok(threads)) = (mode(command), parse_threads(threads)) else {
                return usage_error();
            };
            let framer = match framer(records, record_start) {
                Ok(framer) => framer.build(),
                Err(code) => return code,
            };
            let context = match context(reference_time) {
                Ok(context) => context,
                Err(code) => return code,
            };
            run::run(
                Path::new(config),
                input.first().map(Path::new),
                framer,
                mode,
                threads,
                context,
            )
        }
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        [flag] if flag == "--version" || flag == "-V" => {
            println!("moldette {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => usage_error(),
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
    records: Option<String>,
    record_start: Option<String>,
) -> Result<FramerBuilder, ExitCode> {
    match (records.as_deref(), record_start) {
        (None | Some("lines"), None) => Ok(FramerBuilder::lines()),
        (Some("json"), None) => Ok(FramerBuilder::json()),
        (Some("multiline"), Some(start)) => FramerBuilder::multiline(&start).map_err(|err| {
            eprintln!("error: --record-start: {err}");
            ExitCode::from(USAGE_ERROR)
        }),
        _ => Err(usage_error()),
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
