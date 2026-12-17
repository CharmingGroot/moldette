// Compares the built module with the `moldette` command over every example
// and checks its size (#253). Run in `rust/` after
//   cargo build -p moldette-cli
//   cargo build -p moldette-playground --profile playground --target wasm32-unknown-unknown

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readdirSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

import { examples } from "./web/examples.js";
import { load } from "./web/moldette.js";

const MAX_GZIP_BYTES = 700_000;

const path = (relative) => fileURLToPath(new URL(relative, import.meta.url));
const CONFIGS = path("../../examples/configs");
const COMMAND = path("../target/debug/moldette");
const MODULE = path("../target/wasm32-unknown-unknown/playground/moldette_playground.wasm");

const directories = readdirSync(CONFIGS, { withFileTypes: true })
  .filter((entry) => entry.isDirectory())
  .map((entry) => entry.name)
  .sort();
assert.deepEqual(examples.map(({ name }) => name), directories);

const bytes = readFileSync(MODULE);
const evaluate = await load(bytes);

for (const { name, input, records, reference_time } of examples) {
  const files = [`${CONFIGS}/${name}/config.yaml`, `${CONFIGS}/${name}/${input}`];
  const options = ["--records", records, ...(reference_time ? ["--reference-time", reference_time] : [])];
  const command = (mode, ...more) => {
    const { status, stdout, stderr } = spawnSync(COMMAND, [mode, ...options, ...more, ...files], { encoding: "utf8" });
    assert.equal(status, 0, stderr);
    return { stdout, stderr };
  };
  const [config, text] = files.map((file) => readFileSync(file, "utf8"));

  const result = evaluate({ config, input: text, records, reference_time });

  const { diagnostics, added_columns, error } = result;
  assert.deepEqual({ diagnostics, added_columns, error }, { diagnostics: [], added_columns: [], error: null }, name);
  assert.equal(result.output, command("explain").stdout, name);
  const lines = (output) => output.trimEnd().split("\n").map((line) => JSON.parse(line));
  const responses = lines(result.output).map(({ explain, ...response }) => response);
  assert.deepEqual(responses, lines(command("run").stdout), name);
  assert.equal(result.records.length, responses.length, name);
  const reported = command("run", "--report-unknown").stderr.matchAll(/^unknown field: (.+) in \d+ records?, first/gm);
  const unknown = new Set(result.records.flatMap((record) => record.unknown));
  assert.deepEqual([...unknown].sort(), Array.from(reported, ([, field]) => field).sort(), name);
  console.log(`${name}: same as the command`);
}

const size = gzipSync(bytes, { level: 9 }).length;
console.log(`${bytes.length} bytes, ${size} with gzip`);
assert.ok(size <= MAX_GZIP_BYTES, `larger than ${MAX_GZIP_BYTES} bytes with gzip`);
