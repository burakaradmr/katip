// Small Markdown -> HTML for summaries: headings, bullet lists, bold, paragraphs.
// Everything is HTML-escaped first: summaries come from an LLM reading untrusted transcripts,
// and the webview can call app commands, so no raw HTML may pass through.

const escape = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;").replace(/'/g, "&#39;");

const bold = (s: string) => s.replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>");

// Chat answers cite their source as [text](katip:<meeting id>) or [text](katip:<id>@mm:ss).
// Only this form becomes a link, with the id limited to id characters and no href to follow.
const CITE = /\[([^\]\n]+?)\]\(katip:([0-9A-Za-z-]{1,64})(?:@(\d{1,4}):([0-5]\d))?\)/g;
const cites = (s: string) =>
  s.replace(CITE, (_, text, id, min, sec) => {
    const at = min === undefined ? "" : ` data-at="${(Number(min) * 60 + Number(sec)) * 1000}"`;
    return `<a href="#" class="cite" data-meeting="${id}"${at}>${text}</a>`;
  });

export function renderMarkdown(md: string, opts: { cites?: boolean } = {}): string {
  const inline = (s: string) => (opts.cites ? cites(bold(escape(s))) : bold(escape(s)));
  const out: string[] = [];
  let inList = false;
  const closeList = () => {
    if (inList) out.push("</ul>");
    inList = false;
  };
  for (const raw of md.split(/\r?\n/)) {
    const line = raw.trimEnd();
    const h = /^(#{1,4})\s+(.*)$/.exec(line);
    const li = /^\s*[-*]\s+(.*)$/.exec(line);
    if (h) {
      closeList();
      const level = Math.min(h[1].length + 1, 4);
      out.push(`<h${level}>${inline(h[2])}</h${level}>`);
    } else if (li) {
      if (!inList) out.push("<ul>");
      inList = true;
      out.push(`<li>${inline(li[1])}</li>`);
    } else if (line.trim() === "") {
      closeList();
    } else {
      closeList();
      out.push(`<p>${inline(line)}</p>`);
    }
  }
  closeList();
  return out.join("");
}
