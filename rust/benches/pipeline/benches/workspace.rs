//! #223 prototype: per-record buffers against reused buffers, and owned
//! against borrowed input. The `proto` feature adds the cases that need the
//! prototype API; the other cases also build on the commit before it.

use std::hint::black_box;
use std::thread;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use moldette::mapper::{MapperSpec, Rule};
use moldette::{Field, FieldRecord, OutputSchema, Pipeline, Type};
use moldette_bench_pipeline::pipeline;
use moldette_bench_support::{Workload, borrowed, cases};

#[cfg(feature = "mimalloc")]
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

const THREADS: [usize; 3] = [1, 4, 8];
const CHUNK: usize = 1024;

/// Runs `work` on `threads` scoped threads over the same input. Each thread
/// handles 4 MiB, so spawning is under 0.1% of the measured time.
fn on_threads(threads: usize, work: impl Fn() + Sync) {
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(&work);
        }
    });
}

fn light(c: &mut Criterion) {
    for workload in [Workload::AccessLog, Workload::OrderApi] {
        let pipeline = pipeline(workload);
        let case = cases(workload, &[("4MiB", 4 << 20)], |i, size| {
            workload.raw(i, size)
        })
        .into_iter()
        .find(|case| case.name == "batch/4MiB")
        .expect("batch case");
        let raws: Vec<&str> = case.inputs.iter().map(String::as_str).collect();
        let mut group = c.benchmark_group(format!("workspace/{}", workload.format()));
        group.sample_size(10);
        for threads in THREADS {
            group.throughput(Throughput::ElementsAndBytes {
                elements: (raws.len() * threads) as u64,
                bytes: case.raw_bytes * threads as u64,
            });
            group.bench_with_input(
                BenchmarkId::new("per_record", threads),
                &threads,
                |b, &t| b.iter(|| on_threads(t, || per_record(&pipeline, &raws))),
            );
            group.bench_with_input(BenchmarkId::new("batch", threads), &threads, |b, &t| {
                b.iter(|| on_threads(t, || batch(&pipeline, &raws)))
            });
            #[cfg(feature = "proto")]
            group.bench_with_input(BenchmarkId::new("workspace", threads), &threads, |b, &t| {
                b.iter(|| on_threads(t, || in_workspace(&pipeline, &raws)))
            });
        }
        group.finish();
    }
}

fn per_record(pipeline: &Pipeline, raws: &[&str]) {
    for raw in raws {
        black_box(pipeline.process(black_box(raw)));
    }
}

fn batch(pipeline: &Pipeline, raws: &[&str]) {
    for chunk in raws.chunks(CHUNK) {
        black_box(pipeline.process_batch(chunk.iter().copied()));
    }
}

#[cfg(feature = "proto")]
fn in_workspace(pipeline: &Pipeline, raws: &[&str]) {
    let mut workspace = pipeline.workspace();
    let context = moldette::Context::default();
    for raw in raws {
        black_box(pipeline.process_in(black_box(raw), &context, &mut workspace));
    }
}

/// `extract` rules on one `message` field of `size` bytes, with the record
/// passed owned, as after unescaping, or borrowed, as from a raw record.
fn owned(c: &mut Criterion) {
    const RULES: usize = 5;
    let schema = (0..RULES)
        .fold(OutputSchema::builder("owned", 1), |builder, k| {
            builder.field(Field::new(format!("part{k}"), Type::String))
        })
        .build()
        .expect("schema");
    let spec = (0..RULES)
        .fold(MapperSpec::builder(schema), |builder, k| {
            builder.rule(Rule::new(format!("part{k}"), "message").extract(format!(r"key{k}=(\w+)")))
        })
        .build()
        .expect("spec");
    let mut group = c.benchmark_group("workspace/owned");
    group.sample_size(20);
    for (label, size) in [("256B", 256), ("8KiB", 8 << 10)] {
        let records: Vec<FieldRecord<'static>> = (0..256).map(|i| message(i, size)).collect();
        let views: Vec<FieldRecord<'_>> = records.iter().map(borrowed).collect();
        let bytes: u64 = records
            .iter()
            .map(|r| r.get("message").map_or(0, str::len) as u64)
            .sum();
        for threads in [1, 4] {
            group.throughput(Throughput::Bytes(bytes * threads as u64));
            group.bench_with_input(
                BenchmarkId::new(format!("owned/{label}"), threads),
                &threads,
                |b, &t| {
                    b.iter(|| {
                        on_threads(t, || {
                            records.iter().for_each(|r| {
                                black_box(spec.map(r));
                            })
                        })
                    })
                },
            );
            group.bench_with_input(
                BenchmarkId::new(format!("borrowed/{label}"), threads),
                &threads,
                |b, &t| {
                    b.iter(|| {
                        on_threads(t, || {
                            views.iter().for_each(|r| {
                                black_box(spec.map(r));
                            })
                        })
                    })
                },
            );
        }
    }
    group.finish();
}

/// `key0=..` to `key4=..` spread through filler words up to `size` bytes.
fn message(i: usize, size: usize) -> FieldRecord<'static> {
    let mut text = String::with_capacity(size + 64);
    let mut k = 0;
    while text.len() < size {
        if text.len() >= k * size / 5 && k < 5 {
            text.push_str(&format!("key{k}=v{i}x{k} "));
            k += 1;
        } else {
            text.push_str("lorem ipsum dolor ");
        }
    }
    let mut record = FieldRecord::new();
    record.insert("message", text);
    record
}

criterion_group!(benches, light, owned);
criterion_main!(benches);
