/** The directories of `examples/configs`, with the options their README gives. */
export const examples = [
  { name: "access-log", input: "input.log", records: "lines", reference_time: "" },
  { name: "csv-export", input: "input.csv", records: "lines", reference_time: "" },
  { name: "json-api", input: "input.json", records: "json", reference_time: "" },
  { name: "payment-events", input: "input.ndjson", records: "lines", reference_time: "" },
  { name: "syslog", input: "input.log", records: "lines", reference_time: "2026-11-20T00:00:00+09:00" },
];
