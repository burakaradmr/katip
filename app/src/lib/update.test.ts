import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { newer, parseChangelog, whatsNew } from "./update.ts";

test("versions compare by number, not text", () => {
  assert.ok(newer("v0.1.10", "0.1.9"));
  assert.ok(newer("0.2.0", "0.1.12"));
  assert.ok(!newer("v0.1.2", "0.1.2"));
  assert.ok(!newer("0.1.1", "0.1.2"));
});

test("what's new: every version after the one last seen, up to the running one", () => {
  const all = parseChangelog("# Katip\n\nintro\n\n## 0.1.5\n\n- e\n\n## 0.1.4\n\n- d\n\n## 0.1.3\n\n- c\n");
  assert.deepEqual(all.map((n) => n.version), ["0.1.5", "0.1.4", "0.1.3"]);
  assert.equal(all[1].md, "- d");
  assert.deepEqual(whatsNew(all, "0.1.2", "0.1.4").map((n) => n.version), ["0.1.4", "0.1.3"]);
  assert.deepEqual(whatsNew(all, "0.1.4", "0.1.4"), []);
  assert.deepEqual(whatsNew(all, null, "0.1.4").map((n) => n.version), ["0.1.4"]);
});

test("the running version has its notes in CHANGELOG.md", () => {
  const read = (p: string) => readFileSync(new URL(p, import.meta.url), "utf8");
  const { version } = JSON.parse(read("../../package.json"));
  assert.ok(parseChangelog(read("../../CHANGELOG.md")).some((n) => n.version === version), `CHANGELOG.md needs a "## ${version}" section`);
});
