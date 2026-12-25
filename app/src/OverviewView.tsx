import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { ArrowRightIcon, CheckIcon, CircleIcon, MicIcon } from "lucide-react";
import { api, formatClock, formatDate, MeetingRow, SetupStatus, TaskWithMeeting } from "@/api";
import { isDesktop } from "@/bridge";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table";
import { Button } from "@/components/ui/button";
import { EmptyState, FadeIn, PageTitle, SPRING, StatusBadge } from "@/components/app-ui";
import type { View } from "./App";
import { daysUntil, DueDate } from "./DueDate";
import { WEEK_QUESTION } from "./ChatPanel";

const WEEK = 7 * 24 * 3600 * 1000;

/** "2 gecikmiş · 1 bugün" for open tasks with deadlines, else where they come from. */
function dueFoot(tasks: TaskWithMeeting[]) {
  const late = tasks.filter((t) => t.due && daysUntil(t.due) < 0).length;
  const today = tasks.filter((t) => t.due && daysUntil(t.due) === 0).length;
  const parts = [late && `${late} gecikmiş`, today && `${today} bugün`].filter(Boolean);
  return parts.length ? parts.join(" · ") : "tüm toplantılarda";
}

function minutes(ms: number) {
  const m = Math.round(ms / 60000);
  return m >= 60 ? `${Math.floor(m / 60)} sa ${m % 60} dk` : `${m} dk`;
}

export function OverviewView(props: {
  meetings: MeetingRow[];
  setup: SetupStatus | null;
  onOpenMeeting: (id: string) => void;
  onAsk: (question: string) => void;
  onNavigate: (kind: View["kind"]) => void;
}) {
  const [tasks, setTasks] = useState<TaskWithMeeting[]>([]);
  const [vaultSet, setVaultSet] = useState<boolean | null>(null);
  // The whole library, not the sidebar's search or tag filter: these are totals.
  const [meetings, setMeetings] = useState<MeetingRow[]>(props.meetings);
  const loadTasks = () => api.allTasks(false).then(setTasks);
  useEffect(() => {
    let stale = false; // an older answer landing last must not replace a newer one
    api.listMeetings().then((m) => !stale && setMeetings(m), () => {});
    loadTasks();
    if (isDesktop) api.getSettings().then((s) => setVaultSet(!!s.brain_vault));
    return () => {
      stale = true;
    };
  }, [props.meetings]);

  const now = Date.now();
  const inRange = (m: MeetingRow, from: number, to: number) => m.started_at >= from && m.started_at < to;
  const thisWeek = meetings.filter((m) => inRange(m, now - WEEK, now + 1));
  const lastWeek = meetings.filter((m) => inRange(m, now - 2 * WEEK, now - WEEK));
  const dur = (list: MeetingRow[]) => list.reduce((s, m) => s + (m.ended_at ? m.ended_at - m.started_at : 0), 0);
  const pending = meetings.filter((m) => m.status !== "ready").length;

  const stats = [
    { label: "Bu hafta toplantı", value: String(thisWeek.length), foot: `geçen hafta ${lastWeek.length}` },
    { label: "Bu hafta kayıt", value: minutes(dur(thisWeek)), foot: `geçen hafta ${minutes(dur(lastWeek))}` },
    { label: "Açık görev", value: String(tasks.length), foot: dueFoot(tasks) },
    { label: "İşlenen", value: String(pending), foot: pending ? "sırada veya işleniyor" : "hepsi hazır" },
  ];

  const setupSteps = [
    { done: !!props.setup?.deepgram_key, title: "Deepgram anahtarı", hint: "Gerçek yazıya döküm için" },
    {
      done: (isDesktop && props.setup?.llm_mode === "subscription") || !!props.setup?.anthropic_key,
      title: "Claude bağlantısı",
      hint: "Özet, görev ve sohbet için",
    },
    // Optional, and only on the desktop (the vault is a folder on this computer).
    ...(isDesktop ? [{ done: !!vaultSet, title: "Obsidian kasası", hint: "İsteğe bağlı: toplantıları beyne eklemek için", optional: true }] : []),
  ];
  const setupDone = setupSteps.every((s) => s.done);
  const ready = setupSteps.every((s) => s.done || ("optional" in s && s.optional));

  return (
    <>
      <PageTitle title="Genel bakış" description="Toplantıların, görevlerin ve kurulumun tek bakışta." />
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {stats.map((s, i) => (
          <FadeIn key={s.label} delay={i * 0.04}>
            <Card className="h-full shadow-none dark:ring-0">
              <CardHeader>
                <CardTitle className="text-xs font-normal text-muted-foreground">{s.label}</CardTitle>
              </CardHeader>
              <CardContent className="flex flex-col gap-1">
                <p className="text-2xl font-semibold tabular-nums">{s.value}</p>
                <span className="text-xs text-muted-foreground">{s.foot}</span>
                {i === 0 && thisWeek.length > 0 && (
                  <button className="mt-1 flex w-fit items-center gap-1 text-xs font-medium hover:underline" onClick={() => props.onAsk(WEEK_QUESTION)}>
                    Haftayı özetle <ArrowRightIcon className="size-3" />
                  </button>
                )}
              </CardContent>
            </Card>
          </FadeIn>
        ))}

        <FadeIn delay={0.16} className="sm:col-span-2 lg:col-span-3">
          <Card className="h-full gap-0 shadow-none dark:ring-0">
            <CardHeader className="border-b">
              <CardTitle>Son toplantılar</CardTitle>
              <CardDescription>En yeni {Math.min(6, meetings.length)} kayıt</CardDescription>
            </CardHeader>
            <CardContent className="p-0">
              {meetings.length === 0 ? (
                <div className="p-4">
                  <EmptyState icon={<MicIcon />} title="Henüz toplantı yok">
                    Soldaki <b>Kaydı başlat</b> ile ilk toplantını kaydet.
                  </EmptyState>
                </div>
              ) : (
                <Table>
                  <TableHeader>
                    <TableRow className="hover:bg-transparent">
                      <TableHead className="pl-6">Başlık</TableHead>
                      <TableHead className="hidden sm:table-cell">Tarih</TableHead>
                      <TableHead className="text-right">Süre</TableHead>
                      <TableHead className="pr-6 text-right">Durum</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {meetings.slice(0, 6).map((m) => (
                      <TableRow key={m.id} className="h-12 cursor-pointer" onClick={() => props.onOpenMeeting(m.id)}>
                        <TableCell className="max-w-[150px] truncate pl-6 font-medium sm:max-w-[260px]">{m.title}</TableCell>
                        <TableCell className="hidden text-muted-foreground sm:table-cell">{formatDate(m.started_at)}</TableCell>
                        <TableCell className="text-right tabular-nums text-muted-foreground">
                          {m.ended_at ? formatClock(m.ended_at - m.started_at) : "—"}
                        </TableCell>
                        <TableCell className="pr-6 text-right">
                          <StatusBadge status={m.status} />
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              )}
            </CardContent>
          </Card>
        </FadeIn>

        <FadeIn delay={0.2} className="flex flex-col gap-4">
          <Card className="shadow-none dark:ring-0">
            <CardHeader>
              <CardTitle>Kurulum</CardTitle>
              <CardDescription>{setupDone ? "Her şey bağlı." : ready ? "Kayıt, özet ve sohbet hazır." : "Eksikler tamamlanana kadar demo modundasın."}</CardDescription>
            </CardHeader>
            <CardContent className="flex flex-col gap-2.5">
              {setupSteps.map((s) => (
                <div key={s.title} className="flex items-start gap-2.5 text-sm">
                  <span
                    className={
                      s.done
                        ? "mt-0.5 grid size-4 place-items-center rounded-full bg-emerald-500 text-white"
                        : "mt-0.5 grid size-4 place-items-center rounded-full text-muted-foreground"
                    }
                  >
                    {s.done ? <CheckIcon className="size-3" strokeWidth={3} /> : <CircleIcon className="size-4" />}
                  </span>
                  <span className="flex flex-col">
                    <span className={s.done ? "text-muted-foreground line-through" : "font-medium"}>{s.title}</span>
                    <span className="text-xs text-muted-foreground">{s.hint}</span>
                  </span>
                </div>
              ))}
              {!setupDone && (
                <Button variant="outline" size="sm" className="mt-1 w-max" onClick={() => props.onNavigate("settings")}>
                  Ayarlara git <ArrowRightIcon />
                </Button>
              )}
            </CardContent>
          </Card>
        </FadeIn>

        <FadeIn delay={0.24} className="sm:col-span-2 lg:col-span-4">
          <Card className="gap-0 shadow-none dark:ring-0">
            <CardHeader className="border-b">
              <CardTitle>Açık görevler</CardTitle>
              <CardDescription>Toplantılardan çıkan işler</CardDescription>
            </CardHeader>
            <CardContent className="p-2">
              {tasks.length === 0 ? (
                <p className="px-4 py-3 text-sm text-muted-foreground">Açık görev yok.</p>
              ) : (
                <ul className="flex flex-col">
                  <AnimatePresence initial={false}>
                    {tasks.slice(0, 6).map((t) => (
                      <motion.li
                        key={t.id}
                        layout
                        exit={{ opacity: 0, height: 0 }}
                        transition={SPRING}
                        className="group flex flex-wrap items-center gap-x-3 gap-y-1 rounded-lg px-3 py-2 hover:bg-muted/50"
                      >
                        <input
                          type="checkbox"
                          className="size-4 accent-foreground"
                          onChange={() => api.setTaskDone(t.id, true).then(loadTasks)}
                          aria-label="Tamamlandı"
                        />
                        <span className="min-w-0 flex-1 basis-48 text-sm">{t.text}</span>
                        {/* On a phone this wraps under the text, lined up with it. */}
                        <div className="ml-7 flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 sm:ml-0">
                          <DueDate due={t.due} done={false} onChange={(due) => api.setTaskDue(t.id, due).then(loadTasks)} />
                          {t.assignee && <span className="text-xs text-muted-foreground">{t.assignee}</span>}
                          {t.meeting_id && (
                            <Button
                              variant="link"
                              size="sm"
                              className="h-auto max-w-full min-w-0 px-0 text-xs text-muted-foreground"
                              onClick={() => props.onOpenMeeting(t.meeting_id!)}
                            >
                              <span className="truncate">{t.meeting_title}</span>
                            </Button>
                          )}
                        </div>
                      </motion.li>
                    ))}
                  </AnimatePresence>
                </ul>
              )}
            </CardContent>
          </Card>
        </FadeIn>
      </div>
    </>
  );
}
