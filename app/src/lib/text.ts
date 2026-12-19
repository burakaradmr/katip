// Pure text and date helpers, kept free of React so `npm test` (node --test) can run them.

/** Where `find` occurs in `text` ([start, end) pairs), ignoring case the Turkish way. */
export function hits(text: string, find: string): [number, number][] {
  const t = text.toLocaleLowerCase("tr");
  const f = find.trim().toLocaleLowerCase("tr");
  // Turkish lower-casing keeps lengths (İ→i, I→ı), so indices map back to `text`.
  if (!f || t.length !== text.length) return [];
  const out: [number, number][] = [];
  for (let i = t.indexOf(f); i >= 0; i = t.indexOf(f, i + f.length)) out.push([i, i + f.length]);
  return out;
}

const DAYS = ["Pazar", "Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi"];

export const localDate = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;

/** Days from today to a YYYY-MM-DD date (negative: past). */
export function daysUntil(due: string, today = new Date()) {
  const [y, m, d] = due.split("-").map(Number);
  return Math.round((Date.UTC(y, m - 1, d) - Date.UTC(today.getFullYear(), today.getMonth(), today.getDate())) / 86_400_000);
}

export function dueLabel(due: string, today = new Date()) {
  const n = daysUntil(due, today);
  const [y, m, d] = due.split("-").map(Number);
  const date = new Date(y, m - 1, d);
  const short = date.toLocaleDateString("tr-TR", { day: "numeric", month: "short" });
  if (n < 0) return `Gecikti · ${short}`;
  if (n === 0) return "Bugün";
  if (n === 1) return "Yarın";
  if (n < 7) return DAYS[date.getDay()];
  return short;
}

const MONTHS = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];

/** Sidebar heading for a meeting's date: "Bugün", "Dün", "Bu hafta" (weeks start on Monday),
 * else the month, with the year when it is not this one. */
export function dayGroup(ms: number, now = new Date()) {
  const d = new Date(ms);
  const day = (x: Date) => Date.UTC(x.getFullYear(), x.getMonth(), x.getDate()) / 86_400_000;
  const ago = day(now) - day(d);
  if (ago <= 0) return "Bugün";
  if (ago === 1) return "Dün";
  if (ago < ((now.getDay() + 6) % 7) + 1) return "Bu hafta"; // days since Monday, today included
  return d.getFullYear() === now.getFullYear() ? MONTHS[d.getMonth()] : `${MONTHS[d.getMonth()]} ${d.getFullYear()}`;
}

/** Tasks page heading for a task, in the order the list is sorted (done last, undated after dated). */
export function dueGroup(due: string | null, done: boolean, today = new Date()) {
  if (done) return "Tamamlandı";
  if (!due) return "Tarihsiz";
  const n = daysUntil(due, today);
  if (n < 0) return "Gecikmiş";
  if (n === 0) return "Bugün";
  if (n === 1) return "Yarın";
  return n < 7 ? "7 gün içinde" : "Daha sonra";
}

/** A name's comparison key, like the database's COLLATE TR: case-blind, and I/İ/ı/i are one letter. */
export const nameKey = (s: string) => s.replace(/[İIı]/g, "i").toLocaleLowerCase("tr");

/** Tasks as plain text to paste into a message, one line each: "☐ Teklifi gönder (Cuma, Ayşe)". */
export function taskLines(
  tasks: { text: string; done: boolean; due: string | null; assignee: string | null }[],
  withPerson = true,
  today = new Date(),
) {
  return tasks
    .map((t) => {
      const about = [t.due && !t.done && dueLabel(t.due, today), withPerson && t.assignee].filter(Boolean).join(", ");
      return `${t.done ? "☑" : "☐"} ${t.text}${about ? ` (${about})` : ""}`;
    })
    .join("\n");
}
