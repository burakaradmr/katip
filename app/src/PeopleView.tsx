import { useEffect, useRef, useState } from "react";
import { ArrowLeftIcon, CheckIcon, ContactRoundIcon, CopyIcon, PencilIcon, SparklesIcon } from "lucide-react";
import { api, formatClock, formatDate, MeetingRow, PersonRow, TaskWithMeeting } from "@/api";
import { Card } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, PageTitle } from "@/components/app-ui";
import { DueDate } from "./DueDate";
import { nameKey, taskLines } from "@/lib/text";

const Initial = ({ name }: { name: string }) => (
  <span className="grid size-8 shrink-0 place-items-center rounded-full bg-muted text-sm font-semibold">{name.slice(0, 1).toLocaleUpperCase("tr")}</span>
);

/** Everyone named in the library; one person's meetings and open tasks. */
export function PeopleView(props: { onOpenMeeting: (id: string) => void; onAsk: (question: string) => void; onChanged: () => void }) {
  const [people, setPeople] = useState<PersonRow[] | null>(null);
  const [sel, setSel] = useState<string | null>(null);
  const load = () => api.peopleOverview().then(setPeople, () => setPeople([]));
  useEffect(() => {
    load();
  }, [sel]);
  // Names kept apart before Turkish case rules ("irem" and "İrem"): offer to make them one person.
  const groups = new Map<string, PersonRow[]>();
  for (const p of people ?? []) groups.set(nameKey(p.name), [...(groups.get(nameKey(p.name)) ?? []), p]);
  const twins = [...groups.values()].filter((g) => g.length > 1);
  async function merge(g: PersonRow[]) {
    const [keep, ...rest] = [...g].sort((a, b) => b.meetings - a.meetings);
    for (const p of rest) await api.renamePerson(p.name, keep.name).catch(() => {});
    await load();
    props.onChanged();
  }

  if (sel)
    return (
      <Person
        name={sel}
        onBack={() => setSel(null)}
        onRenamed={(name) => (setSel(name), props.onChanged())}
        onOpenMeeting={props.onOpenMeeting}
        onAsk={props.onAsk}
        onChanged={props.onChanged}
      />
    );
  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <PageTitle title="Kişiler" description="Toplantılarda isim verdiğin herkes." />
      {twins.map((g) => (
        <div key={nameKey(g[0].name)} className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg border px-4 py-2.5 text-sm">
          <span className="min-w-0 flex-1">{g.map((p) => `“${p.name}”`).join(", ")} aynı kişi gibi görünüyor.</span>
          <Button size="sm" variant="outline" onClick={() => merge(g)}>
            Birleştir
          </Button>
        </div>
      ))}
      {people && people.length === 0 ? (
        <EmptyState icon={<ContactRoundIcon />} title="Henüz kimse yok">
          Bir toplantıda konuşmacıya isim verince burada görünür.
        </EmptyState>
      ) : (
        <Card className="gap-0 py-1 shadow-none dark:ring-0">
          <ul>
            {(people ?? []).map((p) => (
              <li key={p.name} className="border-b last:border-b-0">
                <button className="flex w-full items-center gap-3 px-4 py-2.5 text-left hover:bg-muted/40" onClick={() => setSel(p.name)}>
                  <Initial name={p.name} />
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-sm font-medium">{p.name}</span>
                    <span className="block text-xs text-muted-foreground">
                      {p.meetings} toplantı{p.last_met ? ` · son ${formatDate(p.last_met)}` : ""}
                    </span>
                  </span>
                  {p.open_tasks > 0 && <Badge variant="outline">{p.open_tasks} açık görev</Badge>}
                </button>
              </li>
            ))}
          </ul>
        </Card>
      )}
    </div>
  );
}

function Person(props: {
  name: string;
  onBack: () => void;
  onRenamed: (to: string) => void;
  onOpenMeeting: (id: string) => void;
  onAsk: (question: string) => void;
  onChanged: () => void;
}) {
  const [meetings, setMeetings] = useState<MeetingRow[]>([]);
  const [editing, setEditing] = useState<string | null>(null);
  // Escape removes the input, and the browser then fires blur: that must not rename (a merge can't be undone).
  const cancelled = useRef(false);
  const [error, setError] = useState<string | null>(null);
  async function rename() {
    const to = editing?.trim();
    setEditing(null);
    if (cancelled.current) return;
    if (!to || to === props.name) return;
    setError(null);
    // An existing name merges the two (meetings, tasks and voice go to that person).
    await api.renamePerson(props.name, to).then(props.onRenamed, (e) => setError(String(e)));
  }
  const [tasks, setTasks] = useState<TaskWithMeeting[]>([]);
  const [copied, setCopied] = useState(false);
  const load = () => {
    api.personMeetings(props.name).then(setMeetings, () => {});
    // Same match as the database (NOCASE folds ASCII letters only), so this list and the count agree.
    const fold = (s: string) => s.replace(/[A-Z]/g, (c) => c.toLowerCase());
    api.allTasks(false).then((t) => setTasks(t.filter((x) => x.assignee != null && fold(x.assignee) === fold(props.name))), () => {});
  };
  useEffect(load, [props.name]);

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <div className="flex items-center gap-3">
        <Button size="icon-sm" variant="ghost" aria-label="Kişiler" onClick={props.onBack}>
          <ArrowLeftIcon />
        </Button>
        <Initial name={props.name} />
        {editing !== null ? (
          <input
            autoFocus
            aria-label="Yeni ad"
            className="min-w-0 flex-1 bg-transparent font-heading text-xl font-semibold tracking-tight outline-none"
            value={editing}
            onChange={(e) => setEditing(e.target.value)}
            onBlur={rename}
            onKeyDown={(e) => {
              if (e.key === "Enter") e.currentTarget.blur();
              if (e.key === "Escape") {
                cancelled.current = true;
                setEditing(null);
              }
            }}
          />
        ) : (
          <h1 className="flex min-w-0 flex-1 items-center gap-1 font-heading text-xl font-semibold tracking-tight">
            <span className="truncate">{props.name}</span>
            <Button size="icon-sm" variant="ghost" title="Adını değiştir (var olan bir adla birleştirir)" aria-label="Adını değiştir" onClick={() => ((cancelled.current = false), setEditing(props.name))}>
              <PencilIcon />
            </Button>
          </h1>
        )}
        <Button size="sm" variant="outline" onClick={() => props.onAsk(`${props.name} ile en son neler konuştuk? Ondan beklenen ve ona söz verdiğimiz işler neler?`)}>
          <SparklesIcon /> {props.name} hakkında sor
        </Button>
      </div>

      {error && <p className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">{error}</p>}
      <section className="flex flex-col gap-2">
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-medium">Açık görevleri</h2>
          {tasks.length > 0 && (
            <Button
              size="sm"
              variant="ghost"
              className="h-7 text-xs text-muted-foreground"
              title="Görevlerini ona gönderilecek metin olarak kopyalar"
              onClick={() =>
                navigator.clipboard.writeText(taskLines(tasks, false)).then(() => (setCopied(true), setTimeout(() => setCopied(false), 1500)), () => {})
              }
            >
              {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Kopyalandı" : "Kopyala"}
            </Button>
          )}
        </div>
        {tasks.length === 0 ? (
          <p className="text-sm text-muted-foreground">Açık görevi yok.</p>
        ) : (
          <Card className="gap-0 py-1 shadow-none dark:ring-0">
            <ul>
              {tasks.map((t) => (
                <li key={t.id} className="group flex items-center gap-3 border-b px-4 py-2.5 last:border-b-0">
                  <input
                    type="checkbox"
                    className="size-4 accent-foreground"
                    checked={t.done}
                    aria-label="Tamamlandı"
                    onChange={(e) => api.setTaskDone(t.id, e.target.checked).then(() => (load(), props.onChanged()))}
                  />
                  <span className="flex-1 text-sm">{t.text}</span>
                  <DueDate due={t.due} done={t.done} onChange={(due) => api.setTaskDue(t.id, due).then(load)} />
                  {t.meeting_id && (
                    <Button variant="link" size="sm" className="h-auto px-0 text-xs text-muted-foreground" onClick={() => props.onOpenMeeting(t.meeting_id!)}>
                      {t.meeting_title}
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </Card>
        )}
      </section>

      <section className="flex flex-col gap-2">
        <h2 className="text-sm font-medium">Toplantılar</h2>
        <Card className="gap-0 py-1 shadow-none dark:ring-0">
          <ul>
            {meetings.map((m) => (
              <li key={m.id} className="border-b last:border-b-0">
                <button className="flex w-full items-baseline gap-3 px-4 py-2.5 text-left hover:bg-muted/40" onClick={() => props.onOpenMeeting(m.id)}>
                  <span className="min-w-0 flex-1 truncate text-sm font-medium">{m.title}</span>
                  <span className="shrink-0 text-xs text-muted-foreground tabular-nums">
                    {formatDate(m.started_at)}
                    {m.ended_at && ` · ${formatClock(m.ended_at - m.started_at)}`}
                  </span>
                </button>
              </li>
            ))}
            {meetings.length === 0 && <li className="px-4 py-2.5 text-sm text-muted-foreground">Toplantı yok.</li>}
          </ul>
        </Card>
      </section>
    </div>
  );
}
