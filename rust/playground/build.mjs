// Writes the page to `target/playground-site` (#253). Run in `rust/` after
//   cargo build -p moldette-playground --profile playground --target wasm32-unknown-unknown

import { cpSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const path = (relative) => fileURLToPath(new URL(relative, import.meta.url));
const SITE = path("../target/playground-site");
const MODULE = "moldette_playground.wasm";

const version = readFileSync(path("../Cargo.toml"), "utf8").match(/^version = "(.+)"$/m)[1];

rmSync(SITE, { recursive: true, force: true });
cpSync(path("web"), SITE, { recursive: true });
cpSync(path("../../examples/configs"), `${SITE}/examples`, { recursive: true });
cpSync(path(`../target/wasm32-unknown-unknown/playground/${MODULE}`), `${SITE}/${MODULE}`);
const page = `${SITE}/index.html`;
writeFileSync(page, readFileSync(page, "utf8").replace("{{version}}", version));
console.log(`${SITE}: version ${version}`);
