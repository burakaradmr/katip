import { test } from "node:test";
import assert from "node:assert/strict";
import { newer, pickRelease } from "./update.ts";

test("versions compare by number, not text", () => {
  assert.ok(newer("v0.1.10", "0.1.9"));
  assert.ok(newer("0.2.0", "0.1.12"));
  assert.ok(!newer("v0.1.2", "0.1.2"));
  assert.ok(!newer("0.1.1", "0.1.2"));
});

test("a release is offered only when newer, final, and on this repo's page", () => {
  const rel = (tag: string, url = `https://github.com/perseusdredd/katip/releases/tag/${tag}`, extra = {}) => ({ tag_name: tag, html_url: url, ...extra });
  assert.deepEqual(pickRelease(rel("v0.1.3"), "0.1.2"), { version: "0.1.3", url: "https://github.com/perseusdredd/katip/releases/tag/v0.1.3" });
  assert.equal(pickRelease(rel("v0.1.2"), "0.1.2"), null);
  assert.equal(pickRelease(rel("v0.2.0", "https://evil.example/katip"), "0.1.2"), null);
  assert.equal(pickRelease(rel("v0.2.0", undefined, { prerelease: true }), "0.1.2"), null);
  assert.equal(pickRelease({ message: "rate limited" }, "0.1.2"), null);
});
