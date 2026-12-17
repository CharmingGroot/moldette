import { examples } from "./examples.js";
import { load } from "./moldette.js";

const FIRST_EXAMPLE = "csv-export";
const DELAY_MS = 150;
const SHOWN_UNKNOWN_FIELDS = 20;

const element = (id) => document.getElementById(id);
const [example, reset, summary, problems, responses] =
  ["example", "reset", "summary", "problems", "responses"].map(element);
const fields = {
  config: element("config"),
  input: element("input"),
  records: element("records"),
  reference_time: element("reference-time"),
};

/** Creates an element; text is never read as HTML. */
function create(tag, className, ...children) {
  const node = document.createElement(tag);
  node.className = className;
  node.append(...children);
  return node;
}

const request = async (path) => {
  const response = await fetch(path);
  if (!response.ok) throw new Error(`${path}: ${response.status}`);
  return response;
};

let evaluate;
let current;
/** The original and the edited request of each example that was opened. */
const opened = new Map();
/** Records the reader opened or closed, which an edit leaves as they are. */
let toggled = new Map();

async function open(name) {
  if (!opened.has(name)) {
    const { input, records, reference_time } = examples.find((found) => found.name === name);
    const [config, text] = await Promise.all(
      ["config.yaml", input].map(async (file) => (await request(`examples/${name}/${file}`)).text()),
    );
    const original = { config, input: text, records, reference_time };
    opened.set(name, { original, edited: original });
  }
  current = opened.get(name);
  show(current.edited);
}

function show(edited) {
  toggled = new Map();
  for (const [key, field] of Object.entries(fields)) {
    field.value = edited[key];
    field.scrollTop = 0;
  }
  update();
}

function update() {
  const edited = Object.fromEntries(Object.entries(fields).map(([key, field]) => [key, field.value]));
  current.edited = edited;
  reset.disabled = Object.keys(fields).every((key) => edited[key] === current.original[key]);
  let result;
  try {
    result = evaluate({ ...edited, reference_time: edited.reference_time.trim() });
  } catch (error) {
    summary.replaceChildren(create("span", "bad", `The page stopped working: ${error.message}. Reload it to continue.`));
    return;
  }
  render(result);
}

function render({ diagnostics, added_columns, records, output, error }) {
  const lines = output.split("\n").slice(0, records.length).map(parse);
  number("config", diagnostics);
  number("input", []);
  const stopped = diagnostics.some(({ severity }) => severity === "error");
  summary.replaceChildren(...(stopped ? [create("span", "bad", "The configuration has an error, so no record was read.")] : counts(lines)));
  problems.replaceChildren(
    ...diagnostics.map(problem),
    ...added_columns.map((column) => create("li", "warn", `The header column ${column} is not in parser.columns.`)),
    ...unknownFields(records),
    ...(error ? [create("li", "bad", error.record === null ? `Stopped: ${error.message}.` : `Stopped at record ${error.record}: ${error.message}.`)] : []),
  );
  const firstFailed = lines.findIndex(({ status, emptied }) => status !== "ok" || emptied.length > 0);
  responses.replaceChildren(
    ...lines.map((response, i) => row(response, records[i], i === Math.max(firstFailed, 0))),
  );
}

/** The fields no part of the configuration names, such as one the source renamed. */
function unknownFields(records) {
  const seen = new Map();
  for (const { record, unknown } of records) {
    for (const name of unknown) {
      const found = seen.get(name) ?? { count: 0, first: record };
      seen.set(name, { ...found, count: found.count + 1 });
    }
  }
  const items = [...seen].slice(0, SHOWN_UNKNOWN_FIELDS).map(([name, { count, first }]) =>
    create("li", "warn", `The configuration does not know the field ${name}, which is in ${count} ${count === 1 ? "record" : "records"}, first in record ${first}.`));
  const more = seen.size - items.length;
  return more > 0 ? [...items, create("li", "warn", `It does not know ${more} more.`)] : items;
}

/** Keeps the digits of a number, which a JavaScript number can lose. */
class Digits {
  constructor(text) {
    this.text = text;
  }
}

function parse(line) {
  return JSON.parse(line, (_, value, context) =>
    typeof value === "number" ? new Digits(context?.source ?? String(value)) : value);
}

const print = (value) =>
  value instanceof Digits ? value.text
    : Array.isArray(value) ? `[${value.map(print).join(", ")}]`
      : JSON.stringify(value);

function number(name, diagnostics) {
  const severities = new Map();
  for (const { line, severity } of diagnostics) {
    if (severities.get(line) !== "error") severities.set(line, severity);
  }
  const count = fields[name].value.split("\n").length;
  element(`${name}-lines`).replaceChildren(
    ...Array.from({ length: count }, (_, i) => create("span", severities.get(i + 1) ?? "", String(i + 1))),
  );
  element(`${name}-lines`).scrollTop = fields[name].scrollTop;
}

const CLASSES = { ok: "ok", malformed: "bad", missing_required: "bad", emptied: "bad" };

function counts(lines) {
  if (lines.length === 0) return ["No records."];
  const parts = Object.keys(CLASSES)
    .map((status) => [status, lines.filter((line) => line.status === status).length])
    .filter(([, count]) => count > 0)
    .flatMap(([status, count], i) => [i > 0 ? ", " : "", create("span", CLASSES[status], `${count} ${status}`)]);
  return [`${lines.length} ${lines.length === 1 ? "record" : "records"}: `, ...parts];
}

function problem({ severity, message, line, column }) {
  const item = create("li", severity === "error" ? "bad" : "warn", `${severity}: ${message}`);
  if (line !== null) {
    const button = create("button", "", `Go to line ${line}`);
    button.type = "button";
    button.addEventListener("click", () => goTo(line, column));
    item.append(button);
  }
  return item;
}

function goTo(line, column) {
  const { config } = fields;
  const lines = config.value.split("\n");
  const start = lines.slice(0, line - 1).reduce((length, text) => length + text.length + 1, 0);
  const text = lines[line - 1] ?? "";
  config.focus();
  config.setSelectionRange(start + Math.min(column - 1, text.length), start + text.length);
  config.scrollTop = Math.max(0, line - 4) * parseFloat(getComputedStyle(config).lineHeight);
}

function row(response, { record, text, unknown }, first) {
  const { status } = response;
  const emptied = status === "ok" && response.emptied.length > 0;
  const details = create("details", "",
    create("summary", "",
      create("span", "number", String(record)),
      create("span", `status ${emptied ? "warn" : CLASSES[status]}`, status),
      create("span", "gist", gist(response))));
  const fill = () => {
    if (details.open && details.childElementCount === 1) details.append(detail(response, text, unknown));
  };
  details.open = toggled.get(record) ?? first;
  fill();
  details.firstChild.addEventListener("click", () => toggled.set(record, !details.open));
  details.addEventListener("toggle", fill);
  return create("li", "", details);
}

function gist({ status, fields, emptied, reason }) {
  if (status === "malformed") return reason;
  if (status === "missing_required") return `no value for ${fields.join(", ")}`;
  if (status === "emptied") return `rejected text in ${fields.join(", ")}`;
  if (emptied.length > 0) return `rejected text in ${emptied.join(", ")}`;
  return Object.entries(fields).map(([name, value]) => `${name} ${print(value)}`).join("  ");
}

function detail(response, text, unknown) {
  const { explain, status } = response;
  const node = create("div", "detail", create("pre", "", text));
  if (unknown.length > 0) {
    node.append(create("p", "warn", `Not in the configuration: ${unknown.join(", ")}`));
  }
  if (explain === null) return node;
  const missing = new Set(status === "missing_required" ? response.fields : []);
  node.append(create("table", "",
    create("thead", "", create("tr", "", ...["Field", "Value", "How it was filled"].map((title) => create("th", "", title)))),
    create("tbody", "", ...explain.fields.map((field) => {
      const value = status === "ok" ? response.fields[field.name] : undefined;
      return create("tr", "",
        create("th", "", field.name),
        create("td", "", result(field, value, missing)),
        create("td", "", ...field.reads.map(read)));
    }))));
  return node;
}

function result({ name, reads }, value, missing) {
  if (value !== undefined) return print(value);
  if (missing.has(name)) return create("span", "bad", "required, no value");
  const filled = reads.find((found) => found.value !== null);
  return filled ? print(filled.value) : create("span", "note", "no value");
}

/** One line: where the text came from, what each op made of it, and where it stopped. */
function read({ source, element: index, text, steps, value }) {
  const from = source?.field ?? (source?.template ? `template ${source.template}` : source ?? "");
  const line = create("div", "", create("span", "op", index ? `${from}[${index.text}] ` : `${from} `));
  if (text === null) {
    line.append(create("span", "note", "has no text in the record"));
    return line;
  }
  line.append(print(text));
  for (const { op, output } of steps) {
    line.append(create("span", "op", ` → ${op} `));
    line.append(output === null ? create("span", "warn", "gives no value") : print(output));
  }
  if (value === null && steps.every(({ output }) => output !== null)) {
    line.append(" ", create("span", "warn", "does not fit the field type"));
  }
  return line;
}

async function start() {
  example.append(...examples.map(({ name }) => new Option(name)));
  example.value = FIRST_EXAMPLE;
  evaluate = await load(await (await request("moldette_playground.wasm")).arrayBuffer());
  await open(FIRST_EXAMPLE);

  let timer;
  for (const field of Object.values(fields)) {
    field.addEventListener("input", () => {
      clearTimeout(timer);
      timer = setTimeout(update, DELAY_MS);
    });
  }
  for (const name of ["config", "input"]) {
    fields[name].addEventListener("scroll", () => {
      element(`${name}-lines`).scrollTop = fields[name].scrollTop;
    });
  }
  example.addEventListener("change", () => {
    clearTimeout(timer);
    open(example.value).catch(fail);
  });
  reset.addEventListener("click", () => {
    clearTimeout(timer);
    show(current.original);
  });
}

function fail(error) {
  summary.replaceChildren(create("span", "bad", `The page could not load: ${error.message}`));
}

start().catch(fail);
