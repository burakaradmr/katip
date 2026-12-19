import { test } from "node:test";
import assert from "node:assert/strict";
import { dayGroup, daysUntil, dueGroup, dueLabel, hits, nameKey, taskLines } from "./text.ts";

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

test("dayGroup: today, yesterday, this week from Monday, then months", () => {
  const now = new Date(2026, 11, 19, 3, 0); // Saturday 19 Dec, 03:00
  const at = (m: number, d: number, h = 12, y = 2026) => new Date(y, m, d, h).getTime();
  assert.equal(dayGroup(at(11, 19, 1), now), "Bugün");
  assert.equal(dayGroup(at(11, 18, 23), now), "Dün");
  assert.equal(dayGroup(at(11, 14), now), "Bu hafta"); // Monday
  assert.equal(dayGroup(at(11, 13), now), "Aralık"); // Sunday before
  assert.equal(dayGroup(at(10, 30), now), "Kasım");
  assert.equal(dayGroup(at(11, 30, 12, 2025), now), "Aralık 2025");
  // On a Monday only today and yesterday (Sunday, last week) are close.
  const monday = new Date(2026, 11, 14, 9);
  assert.equal(dayGroup(at(11, 13), monday), "Dün");
  assert.equal(dayGroup(at(11, 12), monday), "Aralık");
});

test("dueGroup: late, today, tomorrow, this week, later, undated, done", () => {
  const today = new Date(2026, 11, 19, 3, 0);
  assert.deepEqual(
    ["2026-12-18", "2026-12-19", "2026-12-20", "2026-12-25", "2026-12-26", null].map((d) => dueGroup(d, false, today)),
    ["Gecikmiş", "Bugün", "Yarın", "7 gün içinde", "Daha sonra", "Tarihsiz"],
  );
  assert.equal(dueGroup("2026-12-18", true, today), "Tamamlandı");
});

test("nameKey: one key for a name however it is cased or typed", () => {
  for (const [a, b] of [["İrem", "irem"], ["Işıl", "ışıl"], ["İsmail", "Ismail"], ["ÇAĞLA", "çağla"]]) assert.equal(nameKey(a), nameKey(b));
  assert.notEqual(nameKey("Ayşe"), nameKey("Ayse"));
});

test("taskLines: one line per task with deadline and person", () => {
  const today = new Date(2026, 11, 19, 3, 0);
  const tasks = [
    { text: "Teklifi gönder", done: false, due: "2026-12-18", assignee: "Ayşe" },
    { text: "Planı güncelle", done: true, due: "2026-12-21", assignee: null },
  ];
  assert.equal(taskLines(tasks, true, today), "☐ Teklifi gönder (Gecikti · 18 Ara, Ayşe)\n☑ Planı güncelle");
  assert.equal(taskLines(tasks.slice(0, 1), false, today), "☐ Teklifi gönder (Gecikti · 18 Ara)");
});
