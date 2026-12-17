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
