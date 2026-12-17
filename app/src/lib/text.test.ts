import { test } from "node:test";
import assert from "node:assert/strict";
import { daysUntil, dueLabel, hits } from "./text.ts";

test("hits: case-insensitive the Turkish way, indices into the original text", () => {
  assert.deepEqual(hits("Kurşun hafif kaldı. kurşun", "KURŞUN"), [
    [0, 6],
    [20, 26],
  ]);
  assert.deepEqual(hits("İstanbul'a gittik", "istanbul"), [[0, 8]]);
  assert.deepEqual(hits("IŞIK yandı", "ışık"), [[0, 4]]);
  assert.deepEqual(hits("bir şey", "  "), []);
});

test("daysUntil and dueLabel count calendar days from today", () => {
  const today = new Date(2026, 11, 17, 23, 30); // Thursday, late evening
  assert.equal(daysUntil("2026-12-17", today), 0);
  assert.equal(daysUntil("2026-12-18", today), 1);
  assert.equal(daysUntil("2026-12-15", today), -2);
  assert.equal(daysUntil("2027-01-01", today), 15);
  assert.equal(dueLabel("2026-12-17", today), "Bugün");
  assert.equal(dueLabel("2026-12-18", today), "Yarın");
  assert.equal(dueLabel("2026-12-22", today), "Salı");
  assert.match(dueLabel("2026-12-15", today), /^Gecikti · 15 Ara/);
});
