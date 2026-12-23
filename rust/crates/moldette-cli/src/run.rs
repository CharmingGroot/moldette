use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, ErrorKind, Read, Write};
use std::mem;
use std::num::NonZeroUsize;
use std::path::Path;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::thread;

use flate2::bufread::MultiGzDecoder;
use moldette::framing::Framer;
use moldette::parser::Format;
use moldette::{Context, Pipeline, Response};
use moldette_spec::json::JsonResponse;

use crate::fields::FieldCounts;
use crate::load;
use crate::unknown::UnknownFields;

const BATCH_RECORDS: usize = 256;
const BATCH_BYTES: usize = 1 << 20;
const READ_BYTES: usize = 64 << 10;
const RECORDS_NOT_OK: u8 = 3;

pub(crate) enum Mode {
    Run,
    Explain,
}

pub(crate) struct Options {
    pub(crate) mode: Mode,
    pub(crate) threads: NonZeroUsize,
    pub(crate) context: Context,
    pub(crate) report_replacements: bool,
    pub(crate) require_ok: bool,
    pub(crate) report_unknown: bool,
    pub(crate) report_fields: bool,
    pub(crate) splits_lines: bool,
}

struct Batch {
    sequence: usize,
    first_record: usize,
    text: String,
    ends: Vec<usize>,
}

impl Batch {
    fn records(&self) -> impl Iterator<Item = &str> {
        self.ends.iter().scan(0, |start, &end| {
            let record = &self.text[*start..end];
            *start = end;
            Some(record)
        })
    }
}

struct Processed {
    sequence: usize,
    output: Vec<u8>,
    counts: Counts,
    unknown: UnknownFields,
    fields: Option<FieldCounts>,
    error: Option<InputError>,
}

struct InputError {
    record: usize,
    message: String,
}

pub(crate) fn run(
    config: &Path,
    input: Option<&Path>,
    mut framer: Framer,
    options: Options,
) -> ExitCode {
    let Options {
        mode,
        threads,
        context,
        report_replacements,
        require_ok,
        report_unknown,
        report_fields,
        splits_lines,
    } = options;
    let specs = match load::specs(config) {
        Ok(specs) => specs,
        Err(code) => return code,
    };
    let pipeline = match Pipeline::from_specs(&specs) {
        Ok(pipeline) => pipeline,
        Err(err) => {
            eprintln!("error: {}: {err}", config.display());
            return ExitCode::FAILURE;
        }
    };
    let fields = report_fields
        .then(|| specs.resp())
        .flatten()
        .map(|resp| FieldCounts::new(resp.schema()));
    let (reader, name): (Box<dyn Read + Send>, String) = match input {
        Some(path) => match File::open(path) {
            Ok(file) if path.extension().is_some_and(|extension| extension == "gz") => (
                Box::new(MultiGzDecoder::new(BufReader::new(file))),
                path.display().to_string(),
            ),
            Ok(file) => (Box::new(file), path.display().to_string()),
            Err(err) => {
                eprintln!("error: {}: {err}", path.display());
                return ExitCode::FAILURE;
            }
        },
        None => (Box::new(io::stdin()), "standard input".to_owned()),
    };
    let mut output = BufWriter::new(io::stdout().lock());
    let (written, read) = thread::scope(|scope| {
        let (batch_sender, batch_receiver) = sync_channel(threads.get() * 2);
        let (processed_sender, processed_receiver) = sync_channel(threads.get() * 2);
        let batch_receiver = Arc::new(Mutex::new(batch_receiver));
        let (header, input) = (pipeline.has_header().then_some(&pipeline), &name);
        let reader = scope.spawn(move || {
            let batcher = Batcher::new(&batch_sender, header);
            let (error, starts_with_array) = read_batches(reader, &mut framer, batcher, input);
            (error, framer.replacements(), starts_with_array)
        });
        for _ in 0..threads.get() {
            let batch_receiver = Arc::clone(&batch_receiver);
            let processed_sender = processed_sender.clone();
            let (pipeline, mode, fields) = (pipeline.clone(), &mode, &fields);
            scope.spawn(move || {
                process_batches(
                    &pipeline,
                    mode,
                    report_unknown,
                    fields.as_ref(),
                    &context,
                    &batch_receiver,
                    &processed_sender,
                );
            });
        }
        drop((batch_receiver, processed_sender));
        let written = write_in_order(&mut output, processed_receiver, fields.clone());
        (written, reader.join())
    });
    let (counts, unknown, fields, processing_error) = match written {
        Ok(written) => written,
        Err(err) => return write_failure(&err, require_ok),
    };
    let (error, replacements, starts_with_array) = match read {
        Ok((read_error, replacements, starts_with_array)) => (
            processing_error.or(read_error),
            replacements,
            starts_with_array,
        ),
        Err(_) => {
            eprintln!("error: {name}: the reading thread stopped");
            return ExitCode::FAILURE;
        }
    };
    if let Some(InputError { record, message }) = error {
        eprintln!("error: {name}: record {record}: {message}");
        return ExitCode::FAILURE;
    }
    if report_replacements {
        eprintln!("{counts}; {replacements} invalid byte sequences replaced");
    } else {
        eprintln!("{counts}");
    }
    let reads_json = specs
        .parser()
        .is_some_and(|parser| *parser.format() == Format::Json);
    if splits_lines && reads_json && starts_with_array {
        eprintln!(
            "hint: the first line starts a JSON array; `--records json` reads its elements as records"
        );
    }
    for line in fields.iter().flat_map(FieldCounts::lines) {
        eprintln!("{line}");
    }
    for line in unknown.lines() {
        eprintln!("{line}");
    }
    if require_ok && counts.failed() > 0 {
        return ExitCode::from(RECORDS_NOT_OK);
    }
    ExitCode::SUCCESS
}

fn read_batches(
    mut reader: Box<dyn Read + Send>,
    framer: &mut Framer,
    mut batcher: Batcher<'_>,
    input: &str,
) -> (Option<InputError>, bool) {
    let error = fill_batches(&mut reader, framer, &mut batcher);
    for column in &batcher.added_columns {
        eprintln!("warning: {input}: header column `{column}` is not in `parser.columns`");
    }
    (error, batcher.starts_with_array)
}

fn fill_batches(
    reader: &mut impl Read,
    framer: &mut Framer,
    batcher: &mut Batcher<'_>,
) -> Option<InputError> {
    let mut chunk = vec![0; READ_BYTES];
    loop {
        let read = match reader.read(&mut chunk) {
            Ok(read) => read,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(err) => return batcher.fail(None, err.to_string()),
        };
        let framed = if read == 0 {
            framer.finish(&mut |record| batcher.add(record))
        } else {
            framer.push(&chunk[..read], &mut |record| batcher.add(record))
        };
        if let Some(reason) = batcher.header_error.take() {
            return batcher.fail(Some(1), reason);
        }
        if batcher.closed {
            return None;
        }
        if let Err(err) = framed {
            return batcher.fail(Some(err.record()), err.kind().to_string());
        }
        if read == 0 {
            batcher.send();
            return None;
        }
    }
}

struct Batcher<'a> {
    sender: &'a SyncSender<Batch>,
    /// The pipeline that checks the header until the header has been read.
    header: Option<&'a Pipeline>,
    header_error: Option<String>,
    added_columns: Vec<String>,
    sequence: usize,
    next_record: usize,
    text: String,
    ends: Vec<usize>,
    closed: bool,
    starts_with_array: bool,
}

impl<'a> Batcher<'a> {
    fn new(sender: &'a SyncSender<Batch>, header: Option<&'a Pipeline>) -> Self {
        Self {
            sender,
            header,
            header_error: None,
            added_columns: Vec::new(),
            sequence: 0,
            next_record: 1,
            text: String::new(),
            ends: Vec::new(),
            closed: false,
            starts_with_array: false,
        }
    }

    fn add(&mut self, record: &str) {
        if self.closed || self.header_error.is_some() {
            return;
        }
        if let Some(pipeline) = self.header.take() {
            self.next_record += 1;
            match pipeline.check_header(record) {
                Ok(added) => self.added_columns = added,
                Err(err) => self.header_error = Some(err.reason().to_owned()),
            }
            return;
        }
        if self.next_record == 1 && self.ends.is_empty() {
            self.starts_with_array = record.trim_start().starts_with('[');
        }
        self.text.push_str(record);
        self.ends.push(self.text.len());
        if self.ends.len() >= BATCH_RECORDS || self.text.len() >= BATCH_BYTES {
            self.send();
        }
    }

    fn send(&mut self) {
        if self.ends.is_empty() || self.closed {
            return;
        }
        let batch = Batch {
            sequence: self.sequence,
            first_record: self.next_record,
            text: mem::take(&mut self.text),
            ends: mem::take(&mut self.ends),
        };
        self.sequence += 1;
        self.next_record += batch.ends.len();
        self.closed = self.sender.send(batch).is_err();
    }

    fn fail(&mut self, record: Option<usize>, message: String) -> Option<InputError> {
        self.send();
        Some(InputError {
            record: record.unwrap_or(self.next_record),
            message,
        })
    }
}

fn process_batches(
    pipeline: &Pipeline,
    mode: &Mode,
    report_unknown: bool,
    fields: Option<&FieldCounts>,
    context: &Context,
    receiver: &Mutex<Receiver<Batch>>,
    sender: &SyncSender<Processed>,
) {
    loop {
        let batch = match receiver.lock() {
            Ok(receiver) => receiver.recv(),
            Err(_) => return,
        };
        let Ok(batch) = batch else {
            return;
        };
        let mut processed = process_batch(pipeline, mode, fields.cloned(), context, &batch);
        if report_unknown {
            for (raw, record) in batch.records().zip(batch.first_record..) {
                processed.unknown.add(record, pipeline.unknown_fields(raw));
            }
        }
        if sender.send(processed).is_err() {
            return;
        }
    }
}

fn process_batch(
    pipeline: &Pipeline,
    mode: &Mode,
    mut fields: Option<FieldCounts>,
    context: &Context,
    batch: &Batch,
) -> Processed {
    let mut output = Vec::with_capacity(batch.text.len() * 2);
    let mut counts = Counts::default();
    let mut count = |record, response: &Response<'_>| {
        counts.add(response);
        if let Some(fields) = &mut fields {
            fields.add(record, response);
        }
    };
    let written = match mode {
        Mode::Run => pipeline
            .process_iter(batch.records(), context)
            .zip(batch.first_record..)
            .find_map(|(response, record)| {
                count(record, &response);
                let written = write_line(&mut output, JsonResponse::new(&response).record(record));
                written.err().map(|err| (record, err))
            }),
        Mode::Explain => batch
            .records()
            .zip(batch.first_record..)
            .find_map(|(raw, record)| {
                let (response, explain) = pipeline.explain_with(raw, context);
                count(record, &response);
                let json = JsonResponse::with_explain(&response, explain.as_ref()).record(record);
                let written = write_line(&mut output, json);
                written.err().map(|err| (record, err))
            }),
    };
    let error = written.map(|(record, err)| InputError {
        record,
        message: err.to_string(),
    });
    Processed {
        sequence: batch.sequence,
        output,
        counts,
        unknown: UnknownFields::default(),
        fields,
        error,
    }
}

fn write_line(output: &mut Vec<u8>, response: JsonResponse<'_, '_>) -> serde_json::Result<()> {
    serde_json::to_writer(&mut *output, &response)?;
    output.push(b'\n');
    Ok(())
}

fn write_in_order(
    output: &mut impl Write,
    receiver: Receiver<Processed>,
    mut fields: Option<FieldCounts>,
) -> io::Result<(
    Counts,
    UnknownFields,
    Option<FieldCounts>,
    Option<InputError>,
)> {
    let mut pending = BTreeMap::new();
    let mut next = 0;
    let mut counts = Counts::default();
    let mut unknown = UnknownFields::default();
    for processed in receiver {
        pending.insert(processed.sequence, processed);
        while let Some(mut processed) = pending.remove(&next) {
            output.write_all(&processed.output)?;
            counts.merge(&processed.counts);
            unknown.merge(processed.unknown);
            if let (Some(fields), Some(later)) = (&mut fields, &processed.fields) {
                fields.merge(later);
            }
            next += 1;
            if let Some(error) = processed.error.take() {
                output.flush()?;
                return Ok((counts, unknown, fields, Some(error)));
            }
        }
    }
    output.flush()?;
    Ok((counts, unknown, fields, None))
}

pub(crate) fn write_failure(err: &io::Error, require_ok: bool) -> ExitCode {
    if err.kind() == ErrorKind::BrokenPipe && !require_ok {
        return ExitCode::SUCCESS;
    }
    eprintln!("error: standard output: {err}");
    ExitCode::FAILURE
}

#[derive(Default)]
struct Counts {
    ok: u64,
    malformed: u64,
    missing_required: u64,
    emptied: u64,
}

impl Counts {
    fn add(&mut self, response: &Response<'_>) {
        match response {
            Response::Ok(_) => self.ok += 1,
            Response::Malformed(_) => self.malformed += 1,
            Response::MissingRequired { .. } => self.missing_required += 1,
            Response::Emptied(_) => self.emptied += 1,
        }
    }

    fn failed(&self) -> u64 {
        self.malformed + self.missing_required + self.emptied
    }

    fn merge(&mut self, other: &Self) {
        self.ok += other.ok;
        self.malformed += other.malformed;
        self.missing_required += other.missing_required;
        self.emptied += other.emptied;
    }
}

impl fmt::Display for Counts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let records = self.ok + self.failed();
        write!(
            f,
            "{records} records: {} ok, {} malformed, {} missing_required, {} emptied",
            self.ok, self.malformed, self.missing_required, self.emptied
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch_sizes(records: &[&str]) -> Vec<(usize, usize)> {
        let (sender, receiver) = sync_channel(records.len() + 1);
        let mut batcher = Batcher::new(&sender, None);
        for record in records {
            batcher.add(record);
        }
        batcher.send();
        drop(sender);
        receiver
            .iter()
            .map(|batch| (batch.first_record, batch.ends.len()))
            .collect()
    }

    #[test]
    fn batches_close_at_the_record_limit() {
        let records = vec!["{}"; BATCH_RECORDS * 2 + 1];
        assert_eq!(
            batch_sizes(&records),
            [
                (1, BATCH_RECORDS),
                (BATCH_RECORDS + 1, BATCH_RECORDS),
                (BATCH_RECORDS * 2 + 1, 1)
            ]
        );
    }

    #[test]
    fn batches_close_at_the_byte_limit() {
        let long = "x".repeat(BATCH_BYTES / 2);
        assert_eq!(batch_sizes(&["{}", &long, &long, "{}"]), [(1, 3), (4, 1)]);
    }
}
