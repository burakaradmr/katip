import { test } from "node:test";
import assert from "node:assert/strict";
import { tasksIcs } from "./ics.ts";

test("tasksIcs: all-day events, escaped text, folded long lines", () => {
  const ics = tasksIcs(
    [
      { id: "t1", text: "Teklifi gönder; fiyat, KDV dahil", due: "2026-12-31", meeting: "Bütçe", assignee: "Ayşe" },
      { id: "t2", text: "Ç".repeat(60), due: "2026-02-28" },
      { id: "t3", text: "olmayan gün", due: "2026-02-30" },
    ],
    new Date(Date.UTC(2026, 11, 19, 3, 4, 5)),
  );
  assert.ok(ics.startsWith("BEGIN:VCALENDAR\r\n") && ics.endsWith("END:VCALENDAR\r\n"));
  assert.match(ics, /DTSTAMP:20261219T030405Z/);
  assert.match(ics, /DTSTART;VALUE=DATE:20261231\r\nDTEND;VALUE=DATE:20270101/); // year end
  assert.match(ics, /DTSTART;VALUE=DATE:20260228\r\nDTEND;VALUE=DATE:20260301/);
  assert.match(ics, /SUMMARY:Teklifi gönder\\; fiyat\\, KDV dahil/);
  assert.match(ics, /DESCRIPTION:Toplantı: Bütçe\\nKişi: Ayşe/);
  // Every physical line fits in 75 bytes; unfolding gives the original back.
  for (const l of ics.split("\r\n")) assert.ok(new TextEncoder().encode(l).length <= 75, l);
  assert.ok(!ics.includes("olmayan gün"));
  assert.ok(ics.replace(/\r\n /g, "").includes(`SUMMARY:${"Ç".repeat(60)}`));
});
