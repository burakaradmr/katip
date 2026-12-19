// Versions and "Yenilikler": what changed since the version this browser or app last showed.

/** Whether version `a` ("0.1.10", "v0.1.10") is newer than `b`. */
export function newer(a: string, b: string): boolean {
  const parse = (v: string) => v.replace(/^v/, "").split(/[.-]/).slice(0, 3).map((x) => parseInt(x, 10) || 0);
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

export interface Notes {
  version: string;
  md: string;
}

/** CHANGELOG.md's "## 0.1.4" sections, in file order (newest first). */
export function parseChangelog(md: string): Notes[] {
  return md
    .split(/^## /m)
    .slice(1)
    .map((s) => {
      const nl = s.indexOf("\n");
      return { version: s.slice(0, nl < 0 ? s.length : nl).trim(), md: nl < 0 ? "" : s.slice(nl + 1).trim() };
    })
    .filter((n) => n.md);
}

/** The sections to show someone who last saw `seen` and now runs `current`; with no `seen`
 * (first time this is asked), only `current`'s own. */
export function whatsNew(all: Notes[], seen: string | null, current: string): Notes[] {
  return all.filter((n) => !newer(n.version, current) && (seen ? newer(n.version, seen) : n.version === current));
}
