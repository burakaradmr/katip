import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { CalendarPlusIcon, CheckIcon, CheckSquareIcon, CopyIcon, SearchIcon } from "lucide-react";
import { api, formatDate, TaskWithMeeting } from "@/api";
import { cn } from "@/lib/utils";
import { Card } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { DueDate } from "./DueDate";
import { Assignee } from "./Assignee";
import { invoke, isTauri } from "@/bridge";
import { Input } from "@/components/ui/input";
import { dueGroup, dueLabel, hits, localDate, nameKey } from "@/lib/text";
import { tasksIcs } from "@/lib/ics";
import { EmptyState, PageTitle, SELECT, SPRING, Toggle } from "@/components/app-ui";

export function TasksView(props: { onOpenMeeting: (id: string) => void; onChanged: () => void }) {
  const [tasks, setTasks] = useState<TaskWithMeeting[]>([]);
  const [showDone, setShowDone] = useState(false);
  const [people, setPeople] = useState<string[]>([]);
  // "" everyone, "-" nobody yet, else that person.
  const [who, setWho] = useState("");
  const load = () => api.allTasks(showDone).then(setTasks);
  useEffect(() => {
    load();
  }, [showDone]);
  useEffect(() => {
    api.listPeople().then(setPeople, () => {});
  }, []);
  // One entry per person however their name was typed ("İrem", "irem"), spelled as first seen.
  const byKey = new Map<string, string>();
  for (const t of tasks) if (t.assignee && !byKey.has(nameKey(t.assignee))) byKey.set(nameKey(t.assignee), t.assignee);
  const assignees = [...byKey.values()].sort((a, b) => a.localeCompare(b, "tr"));
  // A person with no tasks left (given away, or only done ones) falls back to everyone.
  const active = who === "-" ? who : (assignees.find((a) => nameKey(a) === nameKey(who)) ?? "");
  const [query, setQuery] = useState("");
  const shown = tasks.filter(
    (t) =>
      (!active || (active === "-" ? !t.assignee : !!t.assignee && nameKey(t.assignee) === nameKey(active))) &&
      (!query.trim() || [t.text, t.meeting_title, t.assignee].some((x) => x && hits(x, query).length)),
  );
  const group = (t: TaskWithMeeting) => dueGroup(t.due, t.done);
  const grouped = new Set(shown.map(group)).size > 1;
  // What is shown (so the person filter applies), open and with a deadline.
  const dated = shown.filter((t) => t.due && !t.done);
  const [saved, setSaved] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  // The list as shown, as plain text to paste into a message; the person is left out when filtered by them.
  async function copyList() {
    const line = (t: TaskWithMeeting) => {
      const about = [t.due && !t.done && dueLabel(t.due), !active && t.assignee].filter(Boolean).join(", ");
      return `${t.done ? "☑" : "☐"} ${t.text}${about ? ` (${about})` : ""}`;
    };
    await navigator.clipboard.writeText(shown.map(line).join("\n"));
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  }
  async function exportIcs() {
    const ics = tasksIcs(dated.map((t) => ({ id: t.id, text: t.text, due: t.due!, meeting: t.meeting_title, assignee: t.assignee })));
    const name = `katip-gorevler-${localDate(new Date())}.ics`;
    if (isTauri) return setSaved(`İndirildi: ${await invoke<string>("save_to_downloads", { name, contents: ics })}`);
    const a = document.createElement("a");
    a.href = URL.createObjectURL(new Blob([ics], { type: "text/calendar" }));
    a.download = name;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  }

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <PageTitle
        title="Görevler"
        description="Tüm toplantılardan çıkan işler."
        actions={
          <div className="flex flex-wrap items-center gap-3">
            {assignees.length > 0 && (
              <select aria-label="Kimin görevleri" className={cn(SELECT, "h-8 w-auto")} value={active} onChange={(e) => setWho(e.target.value)}>
                <option value="">Herkes</option>
                {assignees.map((a) => (
                  <option key={a} value={a}>
                    {a}
                  </option>
                ))}
                <option value="-">Kimseye verilmemiş</option>
              </select>
            )}
            {shown.length > 0 && (
              <Button size="sm" variant="outline" onClick={() => copyList().catch(() => {})} title="Görünen görevleri mesaja yapıştırılacak metin olarak kopyalar">
                {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Kopyalandı" : "Kopyala"}
              </Button>
            )}
            {dated.length > 0 && (
              <Button size="sm" variant="outline" onClick={() => exportIcs().catch((e) => setSaved(`Aktarılamadı: ${e}`))} title="Son tarihli görevler, takvim dosyası (.ics) olarak; Outlook, Google ve Apple Takvim açar">
                <CalendarPlusIcon /> Takvime aktar
              </Button>
            )}
            <Toggle checked={showDone} onChange={setShowDone} label="Tamamlananları göster" />
          </div>
        }
      />
      {saved && <p className="-mt-2 text-xs break-all text-muted-foreground">{saved}</p>}
      {tasks.length > 0 && (
        <div className="relative">
          <SearchIcon className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input placeholder="Görevlerde ara: iş, toplantı ya da kişi" value={query} onChange={(e) => setQuery(e.target.value)} className="pl-8" aria-label="Görevlerde ara" />
        </div>
      )}
      {shown.length === 0 ? (
        tasks.length > 0 ? (
          <p className="py-6 text-center text-sm text-muted-foreground">Eşleşen görev yok.</p>
        ) : (
          <EmptyState icon={<CheckSquareIcon />} title="Açık görev yok">
            Toplantılardan çıkan görevler burada toplanır.
          </EmptyState>
        )
      ) : (
        <Card className="gap-0 py-1 shadow-none dark:ring-0">
          <ul>
            <AnimatePresence initial={false}>
              {shown.flatMap((t, i) => [
                ...(grouped && (i === 0 || group(shown[i - 1]) !== group(t))
                  ? [
                      <motion.li key={`h-${group(t)}`} layout className="border-b px-4 pt-3 pb-1.5 text-xs font-medium text-muted-foreground">
                        {group(t)}
                      </motion.li>,
                    ]
                  : []),
                <motion.li
                  key={t.id}
                  layout
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0, transition: { ...SPRING, delay: Math.min(i, 10) * 0.02 } }}
                  exit={{ opacity: 0, height: 0 }}
                  className="group flex flex-wrap items-center gap-x-3 gap-y-1 border-b px-4 py-2.5 last:border-b-0"
                >
                  <input
                    type="checkbox"
                    className="size-4 accent-foreground"
                    checked={t.done}
                    aria-label="Tamamlandı"
                    onChange={(e) => api.setTaskDone(t.id, e.target.checked).then(() => (load(), props.onChanged()))}
                  />
                  <span className={cn("min-w-0 flex-1 basis-48 text-sm", t.done && "text-muted-foreground line-through")}>{t.text}</span>
                  {/* On a phone this wraps under the text, lined up with it (checkbox + gap). */}
                  <div className="ml-7 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 sm:ml-0">
                    <DueDate due={t.due} done={t.done} onChange={(due) => api.setTaskDue(t.id, due).then(load, load)} />
                    <Assignee name={t.assignee} people={people} onChange={(name) => api.setTaskAssignee(t.id, name).then(load, load)} />
                    {t.meeting_id && (
                      <Button
                        variant="link"
                        size="sm"
                        className="h-auto max-w-full min-w-0 px-0 text-xs text-muted-foreground"
                        onClick={() => props.onOpenMeeting(t.meeting_id!)}
                      >
                        <span className="truncate">
                          {t.meeting_title}
                          {t.meeting_started_at && ` · ${formatDate(t.meeting_started_at)}`}
                        </span>
                      </Button>
                    )}
                  </div>
                </motion.li>,
              ])}
            </AnimatePresence>
          </ul>
        </Card>
      )}
    </div>
  );
}
