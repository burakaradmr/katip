import { useEffect, useState } from "react";
import { CheckIcon } from "lucide-react";
import { formatClock, formatDate } from "@/api";
import { renderMarkdown } from "@/markdown";
import { Card, CardContent } from "@/components/ui/card";
import { dueLabel } from "./DueDate";

interface Shared {
  title: string;
  started_at: number;
  ended_at: number | null;
  summary_md: string | null;
  speakers: string[];
  tasks: { text: string; done: boolean; assignee: string | null; due: string | null }[];
}

/** A meeting's notes opened from a share link (/s/<token>): read-only, no sign-in. */
export function ShareView({ token }: { token: string }) {
  const [m, setM] = useState<Shared | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    fetch(`/api/share/${encodeURIComponent(token)}`)
      .then(async (r) => (r.ok ? setM(await r.json()) : setError((await r.json().catch(() => null))?.error ?? "Bağlantı açılamadı")))
      .catch(() => setError("Bağlantı açılamadı"));
  }, [token]);
  useEffect(() => {
    if (m) document.title = `${m.title} · Katip`;
  }, [m]);

  return (
    <div className="h-full overflow-y-auto px-5 py-10 pt-[max(2.5rem,env(safe-area-inset-top))]">
      <div className="mx-auto flex w-full max-w-3xl flex-col gap-6">
        {error && <p className="text-sm text-muted-foreground">{error}</p>}
        {!m && !error && <p className="text-sm text-muted-foreground">Yükleniyor…</p>}
        {m && (
          <>
            <div className="flex flex-col gap-2">
              <h1 className="font-heading text-2xl font-semibold tracking-tight">{m.title}</h1>
              <p className="text-sm text-muted-foreground">
                {formatDate(m.started_at)}
                {m.ended_at && ` · ${formatClock(m.ended_at - m.started_at)}`}
                {m.speakers.length > 0 && ` · ${m.speakers.join(", ")}`}
              </p>
            </div>
            {m.summary_md && (
              <Card className="shadow-none">
                <CardContent>
                  <article className="prose text-sm" dangerouslySetInnerHTML={{ __html: renderMarkdown(m.summary_md) }} />
                </CardContent>
              </Card>
            )}
            {m.tasks.length > 0 && (
              <div className="flex flex-col gap-2">
                <h2 className="text-sm font-medium">Görevler</h2>
                <ul className="flex flex-col gap-1.5">
                  {m.tasks.map((t, i) => (
                    <li key={i} className="flex items-start gap-2 text-sm">
                      <span className="mt-0.5 grid size-4 shrink-0 place-items-center rounded border">{t.done && <CheckIcon className="size-3" />}</span>
                      <span className={t.done ? "text-muted-foreground line-through" : ""}>
                        {t.text}
                        {t.assignee && <span className="text-muted-foreground"> · {t.assignee}</span>}
                        {t.due && <span className="text-muted-foreground"> · {dueLabel(t.due)}</span>}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </>
        )}
        <a href="/" className="flex items-center gap-2 pt-4 text-xs text-muted-foreground">
          <img src="/katip.svg" alt="" className="size-4" /> Katip ile kaydedildi
        </a>
      </div>
    </div>
  );
}
