use moldette_bench_mapper::allocations_per_record;
use moldette_bench_support::CountingAllocator;

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const EXPECTED: &str = "\
mapper/regex/record/100B 3.00
mapper/regex/record/10KiB 3.00
mapper/regex/record/1MiB 3.00
mapper/regex/batch/1MiB 3.00
mapper/delimited/record/100B 1.00
mapper/delimited/record/10KiB 1.00
mapper/delimited/record/1MiB 1.00
mapper/delimited/batch/1MiB 1.00
mapper/json/record/100B 1.00
mapper/json/record/10KiB 1.00
mapper/json/record/1MiB 1.00
mapper/json/batch/1MiB 1.00
mapper/kv/record/100B 1.00
mapper/kv/record/10KiB 1.00
mapper/kv/record/1MiB 1.00
mapper/kv/batch/1MiB 1.00
mapper/classify/ascii/10 1.07
mapper/classify/ascii/10/owned 2.00
mapper/classify/ascii/100 1.70
mapper/classify/ascii/100/owned 2.00
mapper/classify/unicode/10 1.07
mapper/classify/unicode/10/owned 2.00
mapper/classify/unicode/100 1.70
mapper/classify/unicode/100/owned 2.00
mapper/extract/1 2.00
mapper/extract/1/owned 3.00
mapper/extract/5 6.00
mapper/extract/5/owned 11.00
mapper/extract/20 21.00
mapper/extract/20/owned 41.00
mapper/combine/20 3.24
mapper/combine/20/owned 6.00
mapper/combine/200 3.25
mapper/combine/200/owned 6.00";

#[test]
fn allocations_per_record_match_the_recorded_counts() {
    assert_eq!(allocations_per_record().join("\n"), EXPECTED);
}
