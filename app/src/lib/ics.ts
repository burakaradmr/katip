// Tasks with deadlines as an iCalendar file (RFC 5545): one all-day event per task.

export interface IcsTask {
  id: string;
  text: string;
  due: string; // YYYY-MM-DD
  meeting?: string | null;
  assignee?: string | null;
}

const esc = (s: string) => s.replace(/\\/g, "\\\\").replace(/;/g, "\\;").replace(/,/g, "\\,").replace(/\r?\n/g, "\\n");

/** Lines longer than 75 bytes continue on the next line after a space (counted in UTF-8). */
function fold(line: string) {
  const out: string[] = [];
  let cur = "";
  let bytes = 0;
  for (const ch of line) {
    const n = new TextEncoder().encode(ch).length;
    if (bytes + n > (out.length ? 74 : 75)) {
      out.push(cur);
      cur = "";
      bytes = 0;
    }
    cur += ch;
    bytes += n;
  }
  out.push(cur);
  return out.join("\r\n ");
}

const day = (due: string) => due.replace(/-/g, "");
const nextDay = (due: string) => {
  const [y, m, d] = due.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1, d + 1)).toISOString().slice(0, 10).replace(/-/g, "");
};

export function tasksIcs(tasks: IcsTask[], now = new Date()) {
  const stamp = now.toISOString().replace(/[-:]/g, "").replace(/\.\d+/, "");
  const lines = ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Katip//Gorevler//TR", "CALSCALE:GREGORIAN"];
  for (const t of tasks) {
    // One impossible date (saved before dates were checked) would make strict calendars reject the file.
    const [y, m, d] = t.due.split("-").map(Number);
    if (new Date(Date.UTC(y, m - 1, d)).toISOString().slice(0, 10) !== t.due) continue;
    const about = [t.meeting && `Toplantı: ${t.meeting}`, t.assignee && `Kişi: ${t.assignee}`].filter(Boolean).join("\n");
    lines.push(
      "BEGIN:VEVENT",
      `UID:${t.id}@katip`,
      `DTSTAMP:${stamp}`,
      `DTSTART;VALUE=DATE:${day(t.due)}`,
      `DTEND;VALUE=DATE:${nextDay(t.due)}`,
      `SUMMARY:${esc(t.text)}`,
      ...(about ? [`DESCRIPTION:${esc(about)}`] : []),
      "END:VEVENT",
    );
  }
  lines.push("END:VCALENDAR");
  return lines.map(fold).join("\r\n") + "\r\n";
}
