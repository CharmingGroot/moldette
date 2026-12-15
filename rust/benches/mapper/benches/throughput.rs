use std::hint::black_box;
use std::iter;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use moldette_bench_mapper::{RULE_RECORDS, Rules, mapper_spec, message_bytes};
use moldette_bench_support::{
    BATCHES, THREADS, Workload, borrowed, cases, on_threads, thread_case,
};

fn map(c: &mut Criterion) {
    let (label, _) = BATCHES[0];
    for workload in Workload::ALL {
        let spec = mapper_spec(workload);
        let mut group = c.benchmark_group(format!("mapper/{}", workload.format()));
        let cases = cases(workload, &BATCHES, |i, size| workload.fields(i, size));
        for case in &cases {
            let records: Vec<_> = case.inputs.iter().map(borrowed).collect();
            group.throughput(Throughput::Elements(case.inputs.len() as u64));
            group.sample_size(if case.raw_bytes > 1 << 20 { 10 } else { 50 });
            group.bench_function(&case.name, |b| {
                b.iter(|| {
                    for record in &records {
                        black_box(spec.map(black_box(record)));
                    }
                })
            });
        }
        let case = thread_case(&cases);
        let records: Vec<_> = case.inputs.iter().map(borrowed).collect();
        group.sample_size(10);
        for threads in THREADS {
            group.throughput(Throughput::Elements((records.len() * threads) as u64));
            group.bench_with_input(
                BenchmarkId::new(format!("threads/{label}_each"), threads),
                &threads,
                |b, &threads| {
                    b.iter(|| {
                        on_threads(iter::repeat_n(&records, threads), |records| {
                            for record in records {
                                black_box(spec.map(black_box(record)));
                            }
                        })
                    })
                },
            );
        }
        group.finish();
    }
}

fn map_rules(c: &mut Criterion) {
    let mut group = c.benchmark_group("mapper/rules");
    for rules in Rules::ALL {
        let spec = rules.spec();
        let owned = rules.records(RULE_RECORDS);
        let records: Vec<_> = owned.iter().map(borrowed).collect();
        let bytes = message_bytes(&records);
        group.throughput(Throughput::ElementsAndBytes {
            elements: records.len() as u64,
            bytes,
        });
        group.sample_size(30);
        group.bench_function(rules.name(), |b| {
            b.iter(|| {
                for record in &records {
                    black_box(spec.map(black_box(record)));
                }
            })
        });
        group.bench_function(format!("{}/owned", rules.name()), |b| {
            b.iter(|| {
                for record in &owned {
                    black_box(spec.map(black_box(record)));
                }
            })
        });
        group.sample_size(10);
        for threads in THREADS {
            group.throughput(Throughput::ElementsAndBytes {
                elements: (records.len() * threads) as u64,
                bytes: bytes * threads as u64,
            });
            group.bench_with_input(
                BenchmarkId::new(format!("{}/threads", rules.name()), threads),
                &threads,
                |b, &threads| {
                    b.iter(|| {
                        on_threads(iter::repeat_n(&records, threads), |records| {
                            for record in records {
                                black_box(spec.map(black_box(record)));
                            }
                        })
                    })
                },
            );
        }
    }
    group.finish();
}

criterion_group!(benches, map, map_rules);
criterion_main!(benches);
