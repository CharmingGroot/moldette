use std::any::Any;
use std::mem;
use std::num::NonZeroUsize;
use std::panic::{self, AssertUnwindSafe};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;

use moldette::{Context, Pipeline};
use moldette_spec::json::JsonResponse;
use tokio::sync::OwnedSemaphorePermit;
use tokio::sync::mpsc::UnboundedSender;

use crate::budget::Budget;
use crate::metrics::RecordCounts;
use crate::targets::Target;

const BATCH_RECORDS: usize = 256;
const BATCH_BYTES: usize = 1 << 20;

/// Records of one request, processed together by one worker thread.
pub(crate) struct Batch {
    sequence: usize,
    first_record: usize,
    text: String,
    ends: Vec<usize>,
}

pub(crate) struct Job {
    pub(crate) target: Arc<Target>,
    pub(crate) context: Context,
    pub(crate) batch: Batch,
    pub(crate) permit: OwnedSemaphorePermit,
    pub(crate) budget: Arc<Budget>,
    pub(crate) results: UnboundedSender<Message>,
}

pub(crate) enum Message {
    Processed(Processed),
    /// The request body ended after `batches` batches, or failed at `error`.
    End {
        batches: usize,
        error: Option<RecordError>,
    },
}

pub(crate) struct Processed {
    pub(crate) sequence: usize,
    pub(crate) output: Vec<u8>,
    pub(crate) records: usize,
    pub(crate) error: Option<RecordError>,
    /// Held until the output is written, which bounds the batches of a
    /// request in memory.
    _permit: OwnedSemaphorePermit,
}

pub(crate) struct RecordError {
    pub(crate) record: usize,
    pub(crate) message: String,
}

/// Worker threads shared by all requests; the async runtime only moves bytes.
pub(crate) struct Pool {
    sender: Sender<Job>,
}

impl Pool {
    pub(crate) fn new(threads: NonZeroUsize) -> Self {
        let (sender, receiver) = channel::<Job>();
        let receiver = Arc::new(Mutex::new(receiver));
        for _ in 0..threads.get() {
            let receiver = Arc::clone(&receiver);
            thread::spawn(move || work(&receiver));
        }
        Self { sender }
    }

    pub(crate) fn submit(&self, job: Job) -> bool {
        self.sender.send(job).is_ok()
    }
}

fn work(receiver: &Mutex<Receiver<Job>>) {
    loop {
        let job = match receiver.lock() {
            Ok(receiver) => receiver.recv(),
            Err(_) => return,
        };
        let Ok(Job {
            target,
            context,
            batch,
            permit,
            budget,
            results,
        }) = job
        else {
            return;
        };
        let mut counts = RecordCounts::default();
        let (output, error) = process(&target.pipeline, &context, &batch, &mut counts);
        target.metrics.add_records(&counts);
        budget.hold(output.len());
        budget.release(batch.len());
        let _ = results.send(Message::Processed(Processed {
            sequence: batch.sequence,
            output,
            records: batch.ends.len(),
            error,
            _permit: permit,
        }));
    }
}

/// Writes one response line per record. A record whose processing panics
/// ends the batch with an error, and the worker thread goes on with the next
/// batch.
fn process(
    pipeline: &Pipeline,
    context: &Context,
    batch: &Batch,
    counts: &mut RecordCounts,
) -> (Vec<u8>, Option<RecordError>) {
    let mut output = Vec::with_capacity(batch.text.len() * 2);
    let mut record = batch.first_record;
    let mut complete = 0;
    let processed = panic::catch_unwind(AssertUnwindSafe(|| {
        for response in pipeline.process_iter(batch.records(), context) {
            counts.count(&response);
            serde_json::to_writer(&mut output, &JsonResponse::new(&response).record(record))?;
            output.push(b'\n');
            complete = output.len();
            record += 1;
        }
        Ok::<(), serde_json::Error>(())
    }));
    let message = match processed {
        Ok(Ok(())) => None,
        Ok(Err(err)) => Some(err.to_string()),
        Err(payload) => Some(format!(
            "processing the record panicked: {}",
            panic_message(&*payload)
        )),
    };
    let error = message.map(|message| {
        output.truncate(complete);
        RecordError { record, message }
    });
    // The budget counts lengths, and the output waits for the client.
    output.shrink_to_fit();
    (output, error)
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .unwrap_or("no message")
}

impl Batch {
    /// The bytes of its records.
    pub(crate) fn len(&self) -> usize {
        self.text.len()
    }

    fn records(&self) -> impl Iterator<Item = &str> {
        self.ends.iter().scan(0, |start, &end| {
            let record = &self.text[*start..end];
            *start = end;
            Some(record)
        })
    }
}

/// Collects framed records of one request into batches.
pub(crate) struct Batcher {
    /// The pipeline that checks the header until the header has been read.
    header: Option<Arc<Pipeline>>,
    header_error: Option<String>,
    sequence: usize,
    next_record: usize,
    text: String,
    ends: Vec<usize>,
    full: Vec<Batch>,
}

impl Batcher {
    pub(crate) fn new(header: Option<Arc<Pipeline>>) -> Self {
        Self {
            header,
            header_error: None,
            sequence: 0,
            next_record: 1,
            text: String::new(),
            ends: Vec::new(),
            full: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, record: &str) {
        if self.header_error.is_some() {
            return;
        }
        if let Some(pipeline) = self.header.take() {
            self.next_record += 1;
            if let Err(err) = pipeline.check_header(record) {
                self.header_error = Some(err.reason().to_owned());
            }
            return;
        }
        self.text.push_str(record);
        self.ends.push(self.text.len());
        if self.ends.len() >= BATCH_RECORDS || self.text.len() >= BATCH_BYTES {
            self.close();
        }
    }

    /// Closes the batch being filled, if it holds a record.
    pub(crate) fn close(&mut self) {
        if self.ends.is_empty() {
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
        self.full.push(batch);
    }

    /// Why the header, record 1, does not fit the configuration.
    pub(crate) fn take_header_error(&mut self) -> Option<String> {
        self.header_error.take()
    }

    pub(crate) fn take_full(&mut self) -> Vec<Batch> {
        mem::take(&mut self.full)
    }

    /// Batches made so far, the one being filled excluded.
    pub(crate) fn batches(&self) -> usize {
        self.sequence
    }

    /// The number of the next record, counting from 1.
    pub(crate) fn next_record(&self) -> usize {
        self.next_record + self.ends.len()
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use hyper::header::HeaderValue;
    use moldette::framing::FramerBuilder;
    use moldette::mapper::{MapperSpec, Op, Rule};
    use moldette::parser::{Format, ParserSpec};
    use moldette::resp::RespSpec;
    use moldette::{Field, OutputSchema, Type};
    use tokio::sync::Semaphore;
    use tokio::sync::mpsc::unbounded_channel;

    use super::*;
    use crate::metrics::Metrics;

    #[derive(Debug)]
    struct PanicsOnBoom;

    impl Op for PanicsOnBoom {
        fn apply<'a>(&'a self, text: &'a str) -> Option<Cow<'a, str>> {
            assert_ne!(text, "boom", "the op refuses boom");
            Some(Cow::Borrowed(text))
        }

        fn name(&self) -> &str {
            "panics_on_boom"
        }
    }

    fn panicking_pipeline() -> Pipeline {
        let schema = OutputSchema::builder("t", 1)
            .field(Field::new("v", Type::String))
            .build()
            .expect("schema");
        let parser = ParserSpec::builder(Format::Json)
            .field("v", "/v")
            .build()
            .expect("parser");
        let mapper = MapperSpec::builder(schema.clone())
            .rule(Rule::new("v", "v").via(PanicsOnBoom))
            .build()
            .expect("mapper");
        Pipeline::new(parser, mapper, RespSpec::builder(schema).build())
    }

    fn run(pool: &Pool, target: &Arc<Target>, records: &[&str]) -> Processed {
        let mut batcher = Batcher::new(None);
        for record in records {
            batcher.add(record);
        }
        batcher.close();
        let (results, mut received) = unbounded_channel();
        for batch in batcher.take_full() {
            assert!(
                pool.submit(Job {
                    target: Arc::clone(target),
                    context: Context::default(),
                    batch,
                    permit: Arc::new(Semaphore::new(1))
                        .try_acquire_owned()
                        .expect("permit"),
                    budget: Arc::new(Budget::new(1 << 20)),
                    results: results.clone(),
                })
            );
        }
        // A worker that dies drops the job's sender, which ends the channel.
        drop(results);
        match received.blocking_recv() {
            Some(Message::Processed(processed)) => processed,
            _ => panic!("no processed batch"),
        }
    }

    #[test]
    fn a_panicking_record_ends_its_batch_and_the_worker_goes_on() {
        let pool = Pool::new(NonZeroUsize::MIN);
        let metrics = Metrics::new();
        let target = Arc::new(Target {
            pipeline: Arc::new(panicking_pipeline()),
            framer: FramerBuilder::lines(),
            digest: HeaderValue::from_static("sha256:test"),
            metrics: metrics.config("t"),
        });
        let failed = run(
            &pool,
            &target,
            &[r#"{"v":"a"}"#, r#"{"v":"boom"}"#, r#"{"v":"c"}"#],
        );
        let error = failed.error.expect("an error");
        assert_eq!(error.record, 2);
        assert!(
            error.message.contains("the op refuses boom"),
            "{}",
            error.message
        );
        assert_eq!(
            String::from_utf8(failed.output).expect("UTF-8"),
            "{\"status\":\"ok\",\"fields\":{\"v\":\"a\"},\"emptied\":[]}\n"
        );
        let next = run(&pool, &target, &[r#"{"v":"d"}"#]);
        assert!(next.error.is_none());
        let ok = "moldette_records_total{config=\"t\",status=\"ok\"} 2";
        assert!(metrics.text().lines().any(|line| line == ok), "{ok}");
    }

    fn sizes(records: &[&str]) -> Vec<(usize, usize)> {
        let mut batcher = Batcher::new(None);
        for record in records {
            batcher.add(record);
        }
        batcher.close();
        batcher
            .take_full()
            .iter()
            .map(|batch| (batch.first_record, batch.ends.len()))
            .collect()
    }

    #[test]
    fn batches_close_at_the_record_limit() {
        let records = vec!["{}"; BATCH_RECORDS * 2 + 1];
        assert_eq!(
            sizes(&records),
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
        assert_eq!(sizes(&["{}", &long, &long, "{}"]), [(1, 3), (4, 1)]);
    }

    #[test]
    fn the_next_record_counts_the_batch_being_filled() {
        let mut batcher = Batcher::new(None);
        batcher.add("a");
        batcher.add("b");
        assert_eq!((batcher.batches(), batcher.next_record()), (0, 3));
        batcher.close();
        assert_eq!((batcher.batches(), batcher.next_record()), (1, 3));
    }
}
