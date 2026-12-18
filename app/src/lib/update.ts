// The desktop app learns of a newer release (once a day) and links to its download page.
// The web app needs none: the server always serves its current version.

const REPO = "https://github.com/perseusdredd/katip/";
const LATEST = "https://api.github.com/repos/perseusdredd/katip/releases/latest";

/** Whether version `a` ("0.1.10", "v0.1.10") is newer than `b`. */
export function newer(a: string, b: string): boolean {
  const parse = (v: string) => v.replace(/^v/, "").split(/[.-]/).slice(0, 3).map((x) => parseInt(x, 10) || 0);
  const [x, y] = [parse(a), parse(b)];
  for (let i = 0; i < 3; i++) if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

export interface Release {
  version: string;
  url: string;
}

/** The latest release when it is newer than `current`; only ever a page of this repo. */
export function pickRelease(json: unknown, current: string): Release | null {
  const j = json as { tag_name?: unknown; html_url?: unknown; draft?: boolean; prerelease?: boolean };
  if (j.draft || j.prerelease || typeof j.tag_name !== "string" || typeof j.html_url !== "string") return null;
  if (!j.html_url.startsWith(REPO) || !newer(j.tag_name, current)) return null;
  return { version: j.tag_name.replace(/^v/, ""), url: j.html_url };
}

export async function latestRelease(current: string): Promise<Release | null> {
  const r = await fetch(LATEST, { headers: { Accept: "application/vnd.github+json" } });
  return r.ok ? pickRelease(await r.json(), current) : null;
}
