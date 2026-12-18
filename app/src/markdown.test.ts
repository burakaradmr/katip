import { test } from "node:test";
import assert from "node:assert/strict";
import { renderMarkdown } from "./markdown.ts";

test("chat citations become links only when asked for, and only for katip: ids", () => {
  const md = "- Bütçe [Plan, 12 Ara](katip:0193-ab) ve [an](katip:0193-ab@14:05)";
  assert.equal(
    renderMarkdown(md, { cites: true }),
    '<ul><li>Bütçe <a href="#" class="cite" data-meeting="0193-ab">Plan, 12 Ara</a> ve ' +
      '<a href="#" class="cite" data-meeting="0193-ab" data-at="845000">an</a></li></ul>',
  );
  // Summaries (and the public share page) render the same text without links.
  assert.ok(!renderMarkdown(md).includes("<a "));
  // Other schemes and odd ids stay text; markup in the label is escaped.
  for (const bad of ["[x](javascript:alert(1))", '[x](katip:a"b)', "[x](https://e.com)"]) {
    assert.ok(!renderMarkdown(bad, { cites: true }).includes("<a "), bad);
  }
  assert.ok(renderMarkdown("[<b>](katip:m1)", { cites: true }).includes(">&lt;b&gt;</a>"));
});
