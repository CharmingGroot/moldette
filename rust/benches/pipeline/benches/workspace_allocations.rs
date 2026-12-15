//! #223 prototype: allocations per record of the `workspace` cases.

use std::hint::black_box;

use moldette::mapper::{MapperSpec, Rule};
use moldette::{Field, FieldRecord, OutputSchema, Type};
use moldette_bench_pipeline::pipeline;
use moldette_bench_support::{CountingAllocator, Workload, allocations, borrowed, cases};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn main() {
    for workload in [Workload::AccessLog, Workload::OrderApi] {
        let pipeline = pipeline(workload);
        let case = cases(workload, &[("1MiB", 1 << 20)], |i, size| {
            workload.raw(i, size)
        })
        .into_iter()
        .find(|case| case.name == "batch/1MiB")
        .expect("batch case");
        let raws: Vec<&str> = case.inputs.iter().map(String::as_str).collect();
        let n = raws.len() as f64;
        black_box(pipeline.process(raws[0]));
        let ((), a) = allocations(|| {
            raws.iter().for_each(|raw| {
                black_box(pipeline.process(raw));
            })
        });
        let ((), b) = allocations(|| {
            raws.chunks(1024).for_each(|chunk| {
                black_box(pipeline.process_batch(chunk.iter().copied()));
            })
        });
        println!(
            "workspace/{}/per_record {:.2}",
            workload.format(),
            a as f64 / n
        );
        println!("workspace/{}/batch {:.2}", workload.format(), b as f64 / n);
        #[cfg(feature = "proto")]
        {
            let mut workspace = pipeline.workspace();
            let context = moldette::Context::default();
            black_box(pipeline.process_in(raws[0], &context, &mut workspace));
            let ((), c) = allocations(|| {
                raws.iter().for_each(|raw| {
                    black_box(pipeline.process_in(raw, &context, &mut workspace));
                })
            });
            println!(
                "workspace/{}/workspace {:.2}",
                workload.format(),
                c as f64 / n
            );
        }
    }
    let schema = (0..5)
        .fold(OutputSchema::builder("owned", 1), |b, k| {
            b.field(Field::new(format!("part{k}"), Type::String))
        })
        .build()
        .expect("schema");
    let spec = (0..5)
        .fold(MapperSpec::builder(schema), |b, k| {
            b.rule(Rule::new(format!("part{k}"), "message").extract(format!(r"key{k}=(\w+)")))
        })
        .build()
        .expect("spec");
    for size in [256, 8 << 10] {
        let mut record = FieldRecord::new();
        record.insert(
            "message",
            (0..5).map(|k| format!("key{k}=v{k} ")).collect::<String>() + &"x".repeat(size),
        );
        let view = borrowed(&record);
        black_box(spec.map(&record));
        let (_, o) = allocations(|| black_box(spec.map(&record)));
        let (_, v) = allocations(|| black_box(spec.map(&view)));
        println!("workspace/owned/{size}B owned {o} borrowed {v}");
    }
}
