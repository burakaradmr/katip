import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { audioUrl, getAccount, isAndroid, isDesktop, isTauri, listen } from "@/bridge";
import { AnimatePresence, motion } from "framer-motion";
import { Article, ChatsCircle, CheckSquare, NotePencil, Sparkle } from "@phosphor-icons/react";
import {
  BrainIcon,
  CheckIcon,
  CopyIcon,
  Loader2Icon,
  PauseIcon,
  PencilIcon,
  PlayIcon,
  PlusIcon,
  RefreshCwIcon,
  ReplaceIcon,
  Trash2Icon,
  UsersIcon,
  Link2Icon,
  Link2OffIcon,
  MailIcon,
  PrinterIcon,
  XIcon,
} from "lucide-react";
import { api, formatClock, formatDate, MeetingDetail, Segment, Speaker, Tag, TaskWithMeeting, Template } from "@/api";
import { renderMarkdown } from "@/markdown";
import { cn } from "@/lib/utils";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Input } from "@/components/ui/input";
import { Card, CardContent } from "@/components/ui/card";
import { ExpandingTabList } from "@/components/ui/expanding-tabs";
import { EmptyState, FadeIn, SELECT, SPRING, StatusBadge } from "@/components/app-ui";
import { ChatPanel } from "./ChatPanel";
import { DueDate } from "./DueDate";
import { Assignee } from "./Assignee";
import { hits, taskLines } from "@/lib/text";

type Tab = "summary" | "transcript" | "tasks" | "scratchpad" | "ask";

const FOLLOW_UP =
  "Katılımcılara gönderilecek kısa bir takip e-postası yaz: konu satırı, alınan kararlar, kim neyi ne zamana kadar yapacak, sonraki adım. Samimi ama işini bilen bir dille. Bu metin doğrudan gönderilecek: zaman ya da kaynak etiketi ekleme.";

const STAGES: { key: keyof MeetingDetail; label: string }[] = [
  { key: "transcript_status", label: "Yazıya döküm" },
  { key: "speakers_status", label: "Konuşmacılar" },
  { key: "summary_status", label: "Özet" },
  { key: "tasks_status", label: "Görevler" },
];

export function MeetingView(props: {
  id: string;
  find?: string;
  /** Open on this tab (e.g. Tasks, from a task found with Ctrl+K). */
  /** Open on this tab; a new object each time, so opening it twice switches twice. */
  tab?: { to: "tasks" };
  /** Open the transcript at this time (ms), e.g. from a chat citation. */
  at?: number;
  isRecording: boolean;
  /** "Sil" confirmed: the app removes it, with a moment to take it back. */
  onDelete: (id: string) => void;
  onChanged: () => void;
}) {
  const { id } = props;
  const [m, setM] = useState<MeetingDetail | null>(null);
  const [segments, setSegments] = useState<Segment[]>([]);
  const [tab, setTab] = useState<Tab>(props.tab?.to ?? (props.isRecording ? "scratchpad" : "summary"));
  useEffect(() => {
    if (props.tab) setTab(props.tab.to);
  }, [id, props.tab]);
  // "Takip e-postası": a one-off draft for the chat; a new number remounts it on every click.
  // It belongs to the meeting it was made for: switching meetings must not carry it along.
  const [ask, setAsk] = useState<{ draft?: string; id?: string; n: number }>({ n: 0 });
  useEffect(() => {
    if (tab !== "ask" || ask.id !== id) setAsk((a) => (a.draft ? { n: a.n } : a));
  }, [tab, id]);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<{ msg: string; fn: () => Promise<unknown> } | null>(null);
  const wasRecording = useRef(props.isRecording);
  // Opened from a search that hits the transcript: show the transcript, once.
  const jumped = useRef("");
  useEffect(() => {
    const key = `${id}\n${props.find ?? ""}`;
    if (!props.find || jumped.current === key || !segments.some((s) => hits(s.text, props.find!).length)) return;
    jumped.current = key;
    setTab("transcript");
  }, [id, props.find, segments]);
  // A cited moment: a new object each time, so citing the same moment twice jumps twice.
  const [jump, setJump] = useState<{ at: number } | null>(null);
  const jumpTo = (at: number) => {
    setJump({ at });
    setTab("transcript");
  };
  useEffect(() => {
    if (props.at !== undefined) jumpTo(props.at);
  }, [id, props.at]);

  useEffect(() => {
    if (wasRecording.current && !props.isRecording) setTab("summary");
    wasRecording.current = props.isRecording;
  }, [props.isRecording]);

  const load = useCallback(async () => {
    try {
      const d = await api.getMeeting(id);
      setM(d);
      if (d && d.transcript_status === "done") setSegments(await api.getTranscript(id));
    } catch (e) {
      setError(String(e));
    }
  }, [id]);

  useEffect(() => {
    load();
    const un = listen<string>("meeting:status", (e) => e.payload === id && load());
    const un2 = listen("recording:changed", () => load());
    return () => {
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, [id, load]);

  if (!m) return <p className="text-sm text-muted-foreground">{error ?? "Yükleniyor…"}</p>;

  const run = async (fn: () => Promise<unknown>) => {
    setError(null);
    try {
      await fn();
      await load();
      props.onChanged();
    } catch (e) {
      setError(String(e));
    }
  };
  // Rewriting the notes replaces the title, summary and every task: say so before it happens.
  // An in-app question, not window.confirm: the macOS webview may not show that dialog.
  const rewrite = (fn: () => Promise<unknown>) => {
    const done = m?.tasks.filter((t) => t.done).length ?? 0;
    const msg = `Başlık, özet ve görevler yeniden yazılacak${done ? ` (tamamlanan ${done} görev dahil)` : ""}. Elle yaptığın değişiklikler kaybolur. Devam edilsin mi?`;
    setConfirm({ msg, fn });
  };

  const processing = m.status !== "ready" && !props.isRecording;
  const openTasks = m.tasks.filter((t) => !t.done).length;

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-5">
      <FadeIn className="flex flex-col gap-3">
        <EditableTitle value={m.title} onSave={(v) => run(() => api.updateMeeting(id, "title", v))} />
        <div className="flex flex-wrap items-center gap-2 text-sm text-muted-foreground">
          <span>{formatDate(m.started_at)}</span>
          {m.ended_at && <span className="tabular-nums">· {formatClock(m.ended_at - m.started_at)}</span>}
          {m.source === "in_person" && <span>· yüz yüze</span>}
          <StatusBadge status={m.status} />
          {m.stt_provider === "demo" && <Badge variant="outline">demo transkript</Badge>}
        </div>
        <Speakers speakers={m.speakers} segments={segments} onNamed={() => run(async () => {})} />
        <Tags tags={m.tags} onAdd={(name) => run(() => api.tagMeeting(id, name))} onRemove={(tagId) => run(() => api.untagMeeting(id, tagId))} />
        <div className="flex flex-wrap items-center gap-2">
          {m.status === "ready" && isDesktop && !getAccount() &&
            (m.brain_source ? (
              <Badge variant="secondary" className="gap-1.5" title={m.brain_source}>
                <BrainIcon className="size-3" /> Beyinde
              </Badge>
            ) : (
              <Button size="sm" variant="outline" onClick={() => run(() => api.addToBrain(id))}>
                <BrainIcon /> Beyne ekle
              </Button>
            ))}
          {m.status === "ready" && <FindReplace onRun={(f, r, v) => run(() => api.replaceInMeeting(id, f, r, v))} />}
          {m.status === "ready" && <ExportButton m={m} segments={segments} />}
          {m.status === "ready" && !isAndroid && <PrintButton m={m} />}
          {m.status === "ready" && (
            <Button
              size="sm"
              variant="ghost"
              title="Toplantı sohbetinde hazır bir istek açar; göndermeden önce düzenleyebilirsin"
              onClick={() => {
                setAsk((a) => ({ draft: FOLLOW_UP, id, n: a.n + 1 }));
                setTab("ask");
              }}
            >
              <MailIcon /> Takip e-postası
            </Button>
          )}
          {m.status === "ready" && getAccount() && <ShareButton id={id} />}
          {m.status === "ready" && (
            <Button size="sm" variant="ghost" onClick={() => rewrite(() => api.rerun(id, "summary"))}>
              <RefreshCwIcon /> Notları yeniden yaz
            </Button>
          )}
          {!props.isRecording && <DeleteButton onConfirm={() => props.onDelete(id)} />}
        </div>
        {confirm && (
          <div role="alertdialog" aria-label="Notlar yeniden yazılsın mı?" className="flex flex-wrap items-center gap-2 rounded-lg border border-destructive/40 bg-destructive/5 px-3 py-2 text-sm">
            <span className="min-w-0 flex-1">{confirm.msg}</span>
            <Button
              size="sm"
              variant="destructive"
              onClick={() => {
                const fn = confirm.fn;
                setConfirm(null);
                run(fn);
              }}
            >
              Yeniden yaz
            </Button>
            <Button size="sm" variant="ghost" autoFocus onClick={() => setConfirm(null)}>
              Vazgeç
            </Button>
          </div>
        )}
      </FadeIn>

      <AnimatePresence>
        {error && (
          <motion.p initial={{ opacity: 0, height: 0 }} animate={{ opacity: 1, height: "auto" }} exit={{ opacity: 0, height: 0 }} className="rounded-lg bg-destructive/10 px-3 py-2 text-sm text-destructive">
            {error}
          </motion.p>
        )}
      </AnimatePresence>

      <AnimatePresence>
        {processing && (
          <motion.div initial={{ opacity: 0, y: -6 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, height: 0, marginTop: -20 }} transition={SPRING}>
            <Card className="shadow-none dark:ring-0" size="sm">
              <CardContent className="flex flex-wrap items-center gap-x-6 gap-y-2">
                {STAGES.map((s) => (
                  <Stage key={s.key} label={s.label} status={m[s.key] as string} />
                ))}
                {m.status === "failed" && (
                  <div className="flex w-full items-center justify-between gap-3 border-t pt-2">
                    <p className="min-w-0 text-sm wrap-anywhere text-destructive">{m.error}</p>
                    <Button size="sm" onClick={() => run(() => api.rerun(id))}>
                      Tekrar dene
                    </Button>
                  </div>
                )}
              </CardContent>
            </Card>
          </motion.div>
        )}
      </AnimatePresence>

      <ExpandingTabList
        ariaLabel="Toplantı sekmeleri"
        className="self-start"
        value={tab}
        onValueChange={(v) => setTab(v as Tab)}
        tabs={[
          { value: "summary", label: "Özet", icon: Article },
          { value: "transcript", label: "Transkript", icon: ChatsCircle },
          { value: "tasks", label: "Görevler", icon: CheckSquare, badge: openTasks },
          { value: "scratchpad", label: "Not defteri", icon: NotePencil },
          { value: "ask", label: "Sor", icon: Sparkle },
        ]}
      />

      <AnimatePresence mode="wait" initial={false}>
        <motion.section
          key={tab}
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: -4 }}
          transition={{ duration: 0.16 }}
          className="selectable"
        >
          {tab === "summary" && (
            <div className="flex flex-col gap-3">
              {m.status === "ready" && <TemplatePicker value={m.template_id} onChange={(t) => rewrite(() => api.applyTemplate(id, t))} />}
              <Summary m={m} onSave={(v) => run(() => api.updateMeeting(id, "summary_md", v))} />
              {m.chapters.length > 0 && segments.length > 0 && <Chapters chapters={m.chapters} onOpen={jumpTo} />}
            </div>
          )}
          {tab === "transcript" &&
            (segments.length ? (
              <Transcript
                meetingId={id}
                segments={segments}
                find={props.find}
                jump={jump}
                chapters={m.chapters}
                speakers={m.speakers}
                onMove={(segmentId, speakerId) => run(() => api.setSegmentSpeaker(id, segmentId, speakerId))}
              />
            ) : (
              <EmptyState icon={<ChatsCircle />} title="Transkript henüz yok">
                {props.isRecording ? "Kayıt bitince hazırlanır." : "İşleme bitince burada görünür."}
              </EmptyState>
            ))}
          {tab === "tasks" && (
            <TaskList
              tasks={m.tasks}
              onToggle={(t, done) => run(() => api.setTaskDone(t, done, id))}
              onEdit={(t, text) => run(() => api.editTask(t, text, id))}
              onDue={(t, due) => run(() => api.setTaskDue(t, due, id))}
              onAdd={(text) => run(() => api.addTask(id, text))}
              onAssign={(t, name) => run(() => api.setTaskAssignee(t, name, id))}
            />
          )}
          {tab === "tasks" && m.tags.length > 0 && <CarriedTasks key={m.id} m={m} onChanged={props.onChanged} />}
          {tab === "scratchpad" && <Scratchpad initial={m.scratchpad_md} onSave={(v) => api.updateMeeting(id, "scratchpad_md", v)} />}
          {tab === "ask" && (
            <ChatPanel key={`${id}:${ask.n}`} meetingId={id} draft={ask.id === id ? ask.draft : undefined} onCite={(mid, at) => mid === id && (at === undefined ? setTab("summary") : jumpTo(at))} />
          )}
        </motion.section>
      </AnimatePresence>
    </div>
  );
}

function Stage({ label, status }: { label: string; status: string }) {
  return (
    <div className={cn("flex items-center gap-2 text-sm", status === "pending" ? "text-muted-foreground" : "text-foreground")}>
      <span className="grid size-4 place-items-center">
        <AnimatePresence mode="popLayout" initial={false}>
          <motion.span key={status} initial={{ scale: 0.4, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} exit={{ scale: 0.4, opacity: 0 }} transition={SPRING}>
            {status === "running" ? (
              <Loader2Icon className="size-4 animate-spin" />
            ) : status === "done" ? (
              <span className="grid size-4 place-items-center rounded-full bg-emerald-500 text-white">
                <CheckIcon className="size-3" strokeWidth={3} />
              </span>
            ) : status === "failed" ? (
              <span className="grid size-4 place-items-center rounded-full bg-destructive text-white">
                <XIcon className="size-3" strokeWidth={3} />
              </span>
            ) : (
              <span className="block size-3 rounded-full border-2 border-muted-foreground/40" />
            )}
          </motion.span>
        </AnimatePresence>
      </span>
      {label}
    </div>
  );
}

function EditableTitle(props: { value: string; onSave: (v: string) => void }) {
  const [v, setV] = useState(props.value);
  useEffect(() => {
    setV(props.value);
  }, [props.value]);
  return (
    <input
      aria-label="Başlık"
      className="w-full rounded-md bg-transparent font-heading text-2xl font-semibold tracking-tight outline-none transition-colors hover:bg-muted/50 focus:bg-muted/50 -mx-1 px-1"
      value={v}
      onChange={(e) => setV(e.target.value)}
      onBlur={() => v.trim() && v !== props.value && props.onSave(v.trim())}
      onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
    />
  );
}

function DeleteButton({ onConfirm }: { onConfirm: () => void }) {
  const [armed, setArmed] = useState(false);
  return (
    <Button
      size="sm"
      variant={armed ? "destructive" : "ghost"}
      className={armed ? "" : "text-muted-foreground"}
      onClick={() => {
        if (armed) return onConfirm();
        setArmed(true);
        setTimeout(() => setArmed(false), 3000);
      }}
    >
      <Trash2Icon /> {armed ? "Ses kaydıyla birlikte silinsin mi?" : "Sil"}
    </Button>
  );
}

function Summary(props: { m: MeetingDetail; onSave: (v: string) => void }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(props.m.summary_md ?? "");
  const [copied, setCopied] = useState(false);
  if (!props.m.summary_md)
    return (
      <EmptyState icon={<Article />} title="Özet henüz yok">
        Kayıt bitince yazıya döküm ve özet otomatik hazırlanır.
      </EmptyState>
    );
  return (
    <Card className="shadow-none dark:ring-0">
      <CardContent className="flex flex-col gap-3">
        <div className="flex justify-end gap-1.5">
          {editing ? (
            <>
              <Button size="sm" onClick={() => (props.onSave(draft), setEditing(false))}>
                <CheckIcon /> Kaydet
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setEditing(false)}>
                Vazgeç
              </Button>
            </>
          ) : (
            <>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  navigator.clipboard.writeText(props.m.summary_md ?? "");
                  setCopied(true);
                  setTimeout(() => setCopied(false), 1500);
                }}
              >
                {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Kopyalandı" : "Kopyala"}
              </Button>
              <Button size="sm" variant="ghost" onClick={() => (setDraft(props.m.summary_md ?? ""), setEditing(true))}>
                <PencilIcon /> Düzenle
              </Button>
            </>
          )}
        </div>
        {editing ? (
          <textarea
            className="min-h-80 w-full resize-y rounded-lg border border-input bg-transparent p-3 font-mono text-sm leading-relaxed outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
        ) : (
          <article className="prose text-sm" dangerouslySetInnerHTML={{ __html: renderMarkdown(props.m.summary_md) }} />
        )}
      </CardContent>
    </Card>
  );
}

/** The transcript with the recording above it: a line's time plays from there, and the
 * line being heard is highlighted. Without a recording (or one that will not load) it is
 * just the text. */
export function Marked({ text, find }: { text: string; find?: string }) {
  const h = find ? hits(text, find) : [];
  if (!h.length) return <>{text}</>;
  const out: React.ReactNode[] = [];
  let from = 0;
  h.forEach(([a, b], i) => {
    out.push(text.slice(from, a), <mark key={i} className="rounded-sm bg-yellow-300/60 text-inherit dark:bg-yellow-400/30">{text.slice(a, b)}</mark>);
    from = b;
  });
  out.push(text.slice(from));
  return <>{out}</>;
}

/** The meeting's topics with their start times; a click opens the transcript there. */
function Chapters(props: { chapters: MeetingDetail["chapters"]; onOpen: (ms: number) => void }) {
  return (
    <Card className="shadow-none dark:ring-0">
      <CardContent className="flex flex-col gap-0.5">
        <h3 className="mb-1.5 text-sm font-semibold">Bölümler</h3>
        {props.chapters.map((c) => (
          <button
            key={c.start_ms}
            onClick={() => props.onOpen(c.start_ms)}
            className="flex items-baseline gap-3 rounded-md px-2 py-1.5 text-left text-sm transition-colors hover:bg-muted"
          >
            <span className="w-12 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{formatClock(c.start_ms)}</span>
            <span>{c.title}</span>
          </button>
        ))}
      </CardContent>
    </Card>
  );
}

function Transcript(props: {
  meetingId: string;
  segments: Segment[];
  find?: string;
  jump?: { at: number } | null;
  chapters: MeetingDetail["chapters"];
  speakers: Speaker[];
  /** A line was someone else's (`speakerId` null: a speaker the diarization missed). */
  onMove: (segmentId: number, speakerId: string | null) => Promise<void>;
}) {
  const [fixing, setFixing] = useState(false);
  const audio = useRef<HTMLAudioElement>(null);
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [playing, setPlaying] = useState(false);
  const [at, setAt] = useState(-1); // ms; -1 until played, so nothing is highlighted
  const [dur, setDur] = useState(0);
  const [rate, setRate] = useState(1);
  useEffect(() => {
    let stale = false; // switching meetings fast must not attach the previous one's audio
    setSrc(null);
    setFailed(false);
    retried.current = false;
    setPlaying(false);
    setDur(0);
    setAt(-1);
    startAt.current = 0;
    cited.current = null; // a cited moment is applied again after this reset
    audioUrl(props.meetingId).then(
      (u) => !stale && setSrc(u),
      () => !stale && setSrc(null),
    );
    return () => {
      stale = true;
    };
  }, [props.meetingId]);
  const player = !!src && !failed;
  // Where the player starts once the audio loads: a cited moment may arrive before the audio.
  const startAt = useRef(0);
  // The element routed through Web Audio and its context: a new element (another meeting)
  // gets its own, and the old context is closed.
  const mixed = useRef<{ el: HTMLAudioElement; ctx: AudioContext } | null>(null);
  useEffect(() => () => void mixed.current?.ctx.close(), []);
  const retried = useRef(false);
  // Desktop recordings of online meetings are stereo, you on the left and the others on the
  // right: mixed to mono they sound like one room. (Not in the browser: its recordings are
  // mono, and iOS stops Web Audio playback when the screen locks.)
  const play = () => {
    const a = audio.current;
    if (!a) return;
    if (isTauri && mixed.current?.el !== a) {
      mixed.current?.ctx.close();
      const ctx = new AudioContext();
      const mono = new GainNode(ctx, { channelCount: 1, channelCountMode: "explicit", channelInterpretation: "speakers" });
      ctx.createMediaElementSource(a).connect(mono).connect(ctx.destination);
      mixed.current = { el: a, ctx };
    }
    mixed.current?.ctx.resume().catch(() => {});
    a.play().catch(() => {});
  };
  const seek = (ms: number) => {
    if (audio.current) audio.current.currentTime = ms / 1000;
    play();
  };
  // Space plays and pauses, unless typing or on a button (where Space clicks it). ← and →
  // go 5 s back and forward from the page or the transcript; elsewhere (tabs, menus) arrows
  // keep their own meaning.
  useEffect(() => {
    if (!player) return;
    const onKey = (e: KeyboardEvent) => {
      const t = e.target as HTMLElement;
      const a = audio.current;
      if (!a || e.altKey || e.ctrlKey || e.metaKey || t.closest("input, textarea, select, [contenteditable=true]")) return;
      if (e.key === " " && !t.closest("button")) {
        e.preventDefault();
        a.paused ? play() : a.pause();
      } else if ((e.key === "ArrowLeft" || e.key === "ArrowRight") && (t === document.body || t.closest("[data-transcript]"))) {
        e.preventDefault();
        a.currentTime = Math.max(0, a.currentTime + (e.key === "ArrowLeft" ? -5 : 5));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [player]);

  // The first search hit, once per meeting and query.
  const scrolled = useRef("");
  useEffect(() => {
    const key = `${props.meetingId}\n${props.find ?? ""}`;
    if (!props.find || scrolled.current === key) return;
    const el = document.querySelector("[data-hit]");
    if (!el) return;
    scrolled.current = key;
    el.scrollIntoView({ block: "center" });
  });

  // A cited moment, once per citation: the line it points to is highlighted, scrolled to and
  // queued in the player. Cited times are whole seconds, so the line starting within that second counts.
  const cited = useRef<object | null>(null);
  useEffect(() => {
    const j = props.jump;
    if (!j || cited.current === j || !props.segments.length) return;
    cited.current = j;
    const seg = props.segments.filter((s) => s.start_ms <= j.at + 999).pop() ?? props.segments[0];
    setAt(seg.start_ms);
    startAt.current = seg.start_ms;
    if (audio.current && audio.current.readyState > 0) audio.current.currentTime = seg.start_ms / 1000;
    const rows = [...document.querySelectorAll<HTMLElement>("[data-start]")];
    rows.filter((r) => Number(r.dataset.start) <= seg.start_ms).pop()?.scrollIntoView({ block: "center" });
  });

  // Consecutive lines from the same speaker are shown as one block.
  const blocks = useMemo(() => {
    const out: Segment[][] = [];
    for (const s of props.segments) {
      const last = out[out.length - 1];
      if (last && last[0].speaker_id === s.speaker_id) last.push(s);
      else out.push([s]);
    }
    return out;
  }, [props.segments]);
  // Each topic's title goes above the block it starts in (times are whole seconds).
  const titles = useMemo(() => {
    const out = new Map<number, string[]>();
    for (const c of props.chapters) {
      let i = 0;
      while (i + 1 < blocks.length && blocks[i + 1][0].start_ms <= c.start_ms + 999) i++;
      out.set(i, [...(out.get(i) ?? []), c.title]);
    }
    return out;
  }, [blocks, props.chapters]);
  // The same function every render, so a block re-renders only when its highlight changes:
  // playback updates the time four times a second, and a long meeting has thousands of blocks.
  const seekRef = useRef(seek);
  seekRef.current = seek;
  const onSeek = useCallback((ms: number) => seekRef.current(ms), []);
  return (
    <div data-transcript className="flex flex-col gap-1">
      {player && (
        <div className="sticky top-0 z-10 mb-2 flex items-center gap-2 rounded-xl border bg-background/95 px-2 py-1.5 backdrop-blur">
          <audio
            ref={audio}
            src={src}
            crossOrigin="anonymous"
            preload="metadata"
            onLoadedMetadata={(e) => {
              setDur(e.currentTarget.duration * 1000);
              if (startAt.current) e.currentTarget.currentTime = startAt.current / 1000;
            }}
            onTimeUpdate={(e) => setAt(e.currentTarget.currentTime * 1000)}
            onPlay={() => setPlaying(true)}
            onPause={() => setPlaying(false)}
            onError={() => {
              // An expired audio key (12 h): one more try with a fresh one.
              if (retried.current) return setFailed(true);
              retried.current = true;
              audioUrl(props.meetingId, true).then((u) => (u && u !== src ? setSrc(u) : setFailed(true)), () => setFailed(true));
            }}
          />
          <Button
            size="icon-sm"
            variant="ghost"
            title="Boşluk: çal / duraklat · ← →: 5 sn"
            aria-label={playing ? "Duraklat" : "Kaydı dinle"}
            onClick={() => (playing ? audio.current?.pause() : play())}
          >
            {playing ? <PauseIcon /> : <PlayIcon />}
          </Button>
          <span className="font-mono text-xs text-muted-foreground tabular-nums">
            {formatClock(Math.max(at, 0))} / {formatClock(dur)}
          </span>
          <input
            type="range"
            aria-label="Kayıtta konum"
            min={0}
            max={Math.round(dur)}
            step={1000}
            value={Math.round(Math.max(at, 0))}
            onChange={(e) => audio.current && (audio.current.currentTime = Number(e.target.value) / 1000)}
            className="min-w-0 flex-1 accent-foreground"
          />
          <button
            className="rounded-md px-1.5 py-0.5 font-mono text-xs text-muted-foreground tabular-nums hover:bg-muted"
            aria-label="Oynatma hızı"
            onClick={() => {
              const r = rate === 1 ? 1.5 : rate === 1.5 ? 2 : 1;
              setRate(r);
              if (audio.current) audio.current.playbackRate = r;
            }}
          >
            {rate}×
          </button>
        </div>
      )}
      <div className="flex justify-end">
        <Button size="sm" variant={fixing ? "default" : "ghost"} className={fixing ? "" : "text-muted-foreground"} onClick={() => setFixing((f) => !f)}>
          {fixing ? <CheckIcon /> : <UsersIcon />} {fixing ? "Bitti" : "Konuşmacıları düzelt"}
        </Button>
      </div>
      {fixing && (
        <div className="flex flex-col">
          <p className="px-2 pb-2 text-xs text-muted-foreground">
            Yanlış kişiye yazılmış cümlenin konuşmacısını değiştir. Ayrılmamış biri için "Yeni konuşmacı" seç, sonra adını ver. Bitince özet ve
            görevler için "Notları yeniden yaz".
          </p>
          {props.segments.map((s) => (
            <div key={s.id} className="flex flex-wrap items-baseline gap-x-2 gap-y-1 border-b border-border/40 px-2 py-1.5 text-sm">
              <span className="w-12 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{formatClock(s.start_ms)}</span>
              <select
                aria-label={`${formatClock(s.start_ms)} satırını kim söyledi`}
                className={cn(SELECT, "h-7 w-40 shrink-0 text-xs")}
                value={s.speaker_id ?? ""}
                onChange={(e) => props.onMove(s.id, e.target.value === "new" ? null : e.target.value)}
              >
                {props.speakers.map((sp) => (
                  <option key={sp.id} value={sp.id}>
                    {sp.name}
                  </option>
                ))}
                {!s.speaker_id && (
                  <option value="" disabled>
                    —
                  </option>
                )}
                <option value="new">+ Yeni konuşmacı</option>
              </select>
              <span className="min-w-0 flex-1">{s.text}</span>
            </div>
          ))}
        </div>
      )}
      {!fixing && blocks.map((b, i) => (
        <Block
          key={b[0].id}
          b={b}
          i={i}
          titles={titles.get(i)}
          active={at >= b[0].start_ms && at < b[b.length - 1].end_ms}
          player={player}
          find={props.find}
          onSeek={onSeek}
        />
      ))}
    </div>
  );
}

/** One speaker's consecutive lines in the transcript, under any topic titles that start there. */
const Block = memo(function Block(props: {
  b: Segment[];
  i: number;
  titles?: string[];
  active: boolean;
  player: boolean;
  find?: string;
  onSeek: (ms: number) => void;
}) {
  const { b, i } = props;
  return (
    <>
      {props.titles?.map((t) => (
        <div key={t} className="mt-4 mb-1 flex items-center gap-3 px-2 text-xs font-semibold text-muted-foreground first:mt-0">
          {t}
          <span className="h-px flex-1 bg-border" />
        </div>
      ))}
      <motion.div
        data-start={b[0].start_ms}
        data-hit={props.find && b.some((s) => hits(s.text, props.find!).length) ? "" : undefined}
        initial={{ opacity: 0, y: 4 }}
        animate={{ opacity: 1, y: 0 }}
        transition={{ ...SPRING, delay: Math.min(i, 12) * 0.02 }}
        className={cn("flex gap-3 rounded-lg px-2 py-2 hover:bg-muted/40", props.active && "bg-muted/60")}
      >
        <span
          className={cn(
            "mt-0.5 grid size-7 shrink-0 place-items-center rounded-full text-xs font-semibold",
            b[0].channel === 0 ? "bg-foreground text-background" : "bg-muted text-foreground",
          )}
        >
          {b[0].speaker_name.slice(0, 1).toLocaleUpperCase("tr")}
        </span>
        <div className="flex-1">
          <div className="flex items-baseline gap-2">
            <span className="text-sm font-medium">{b[0].speaker_name}</span>
            {props.player ? (
              <button
                className="group/t flex items-center gap-1 font-mono text-xs text-muted-foreground tabular-nums hover:text-foreground"
                aria-label={`${formatClock(b[0].start_ms)} anından dinle`}
                onClick={() => props.onSeek(b[0].start_ms)}
              >
                {formatClock(b[0].start_ms)}
                <PlayIcon className="size-3 opacity-0 transition-opacity group-hover/t:opacity-100 pointer-coarse:opacity-60" />
              </button>
            ) : (
              <span className="font-mono text-xs text-muted-foreground tabular-nums">{formatClock(b[0].start_ms)}</span>
            )}
          </div>
          <p className="text-sm leading-relaxed text-foreground/90">
            <Marked text={b.map((s) => s.text).join(" ")} find={props.find} />
          </p>
        </div>
      </motion.div>
    </>
  );
});

function Scratchpad(props: { initial: string; onSave: (v: string) => Promise<void> }) {
  const [v, setV] = useState(props.initial);
  const [saved, setSaved] = useState(true);
  const timer = useRef<number | undefined>(undefined);
  return (
    <div className="flex flex-col gap-2">
      <textarea
        className="min-h-80 w-full resize-y rounded-xl border border-input bg-transparent p-4 text-sm leading-relaxed outline-none focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30"
        placeholder="Toplantı sırasında kendi notlarını yaz. Özete girmez ama özet yazılırken dikkate alınır."
        value={v}
        onChange={(e) => {
          const next = e.target.value;
          setV(next);
          setSaved(false);
          clearTimeout(timer.current);
          timer.current = window.setTimeout(() => props.onSave(next).then(() => setSaved(true)), 600);
        }}
      />
      <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
        {saved ? <CheckIcon className="size-3" /> : <Loader2Icon className="size-3 animate-spin" />}
        {saved ? "Kaydedildi" : "Kaydediliyor…"}
      </p>
    </div>
  );
}

/** A recurring meeting (same tag): what is still open from its earlier meetings. */
function CarriedTasks(props: { m: MeetingDetail; onChanged: () => void }) {
  const { m } = props;
  const [tasks, setTasks] = useState<TaskWithMeeting[]>([]);
  const tagKey = m.tags.map((t) => t.id).join(",");
  const seq = useRef(0); // only the latest load may set the list
  const load = useCallback(async () => {
    const n = ++seq.current;
    const [lists, open] = await Promise.all([Promise.all(m.tags.map((t) => api.listMeetings(undefined, t.id))), api.allTasks(false)]);
    const earlier = new Set(lists.flat().filter((r) => r.started_at < m.started_at).map((r) => r.id));
    if (n === seq.current) setTasks(open.filter((t) => t.meeting_id && earlier.has(t.meeting_id)));
  }, [m.id, m.started_at, tagKey]);
  useEffect(() => {
    load().catch(() => setTasks([]));
  }, [load]);
  if (!tasks.length) return null;
  return (
    <div className="mt-4 flex flex-col gap-2">
      <p className="px-1 text-xs text-muted-foreground">
        Önceki {m.tags.map((t) => `#${t.name}`).join(", ")} toplantılarından açık kalanlar
      </p>
      <Card className="gap-0 py-1 shadow-none dark:ring-0">
        <ul>
          {tasks.map((t) => (
            <li key={t.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b px-4 py-2.5 last:border-b-0">
              <input
                type="checkbox"
                className="size-4 accent-foreground"
                aria-label="Tamamlandı"
                checked={false}
                onChange={() => api.setTaskDone(t.id, true, t.meeting_id!).then(() => (load(), props.onChanged()), () => load())}
              />
              <span className="min-w-0 flex-1 basis-48 text-sm">{t.text}</span>
              <span className="text-xs text-muted-foreground">
                {[t.assignee, t.meeting_title, t.meeting_started_at && formatDate(t.meeting_started_at)].filter(Boolean).join(" · ")}
              </span>
            </li>
          ))}
        </ul>
      </Card>
    </div>
  );
}

function TaskList(props: {
  tasks: MeetingDetail["tasks"];
  onToggle: (id: string, done: boolean) => void;
  onEdit: (id: string, text: string) => void;
  onDue: (id: string, due: string | null) => void;
  onAdd: (text: string) => void;
  onAssign: (id: string, name: string | null) => void;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [newText, setNewText] = useState("");
  const [copied, setCopied] = useState(false);
  const [people, setPeople] = useState<string[]>([]);
  useEffect(() => {
    api.listPeople().then(setPeople, () => {});
  }, []);
  return (
    <Card className="gap-0 py-1 shadow-none dark:ring-0">
      <ul className="flex flex-col">
        <AnimatePresence initial={false}>
          {props.tasks.map((t) => (
            <motion.li
              key={t.id}
              layout
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: "auto" }}
              exit={{ opacity: 0, height: 0 }}
              transition={SPRING}
              className="group flex items-center gap-3 border-b px-4 py-2.5 last:border-b-0"
            >
              <input type="checkbox" className="size-4 accent-foreground" checked={t.done} onChange={(e) => props.onToggle(t.id, e.target.checked)} aria-label="Tamamlandı" />
              {editing === t.id ? (
                <input
                  autoFocus
                  className="flex-1 bg-transparent text-sm outline-none"
                  value={draft}
                  onChange={(e) => setDraft(e.target.value)}
                  onBlur={() => (props.onEdit(t.id, draft), setEditing(null))}
                  onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
                />
              ) : (
                <span
                  className={cn("flex-1 text-sm transition-colors", t.done && "text-muted-foreground line-through")}
                  onDoubleClick={() => (setEditing(t.id), setDraft(t.text))}
                  title="Düzenlemek için çift tıkla"
                >
                  {t.text}
                </span>
              )}
              <DueDate due={t.due} done={t.done} onChange={(due) => props.onDue(t.id, due)} />
              <Assignee name={t.assignee} people={people} onChange={(name) => props.onAssign(t.id, name)} />
              <button
                className="text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 hover:text-foreground pointer-coarse:opacity-60"
                title="Sil"
                onClick={() => props.onEdit(t.id, "")}
              >
                <XIcon className="size-4" />
              </button>
            </motion.li>
          ))}
        </AnimatePresence>
        <li className="flex items-center gap-3 px-4 py-2.5">
          <PlusIcon className="size-4 text-muted-foreground" />
          <form
            className="flex-1"
            onSubmit={(e) => {
              e.preventDefault();
              if (newText.trim()) props.onAdd(newText);
              setNewText("");
            }}
          >
            <input className="w-full bg-transparent text-sm outline-none placeholder:text-muted-foreground" placeholder="Görev ekle" value={newText} onChange={(e) => setNewText(e.target.value)} />
          </form>
          {props.tasks.length > 0 && (
            <Button
              size="sm"
              variant="ghost"
              className="h-7 text-xs text-muted-foreground"
              title="Görevleri mesaja yapıştırılacak metin olarak kopyalar"
              onClick={() =>
                navigator.clipboard.writeText(taskLines(props.tasks)).then(() => (setCopied(true), setTimeout(() => setCopied(false), 1500)), () => {})
              }
            >
              {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Kopyalandı" : "Kopyala"}
            </Button>
          )}
        </li>
      </ul>
    </Card>
  );
}

function TemplatePicker(props: { value: string | null; onChange: (id: string | null) => void }) {
  const [list, setList] = useState<Template[]>([]);
  useEffect(() => {
    api.listTemplates().then(setList);
  }, []);
  return (
    <label className="flex items-center gap-2 text-sm text-muted-foreground">
      Şablon
      <select className={cn(SELECT, "w-auto text-foreground")} value={props.value ?? ""} onChange={(e) => props.onChange(e.target.value || null)}>
        <option value="">Varsayılan</option>
        {list.map((t) => (
          <option key={t.id} value={t.id}>
            {t.title}
          </option>
        ))}
      </select>
    </label>
  );
}

function Tags(props: { tags: Tag[]; onAdd: (name: string) => void; onRemove: (id: string) => void }) {
  const [all, setAll] = useState<Tag[]>([]);
  const [adding, setAdding] = useState(false);
  const [name, setName] = useState("");
  useEffect(() => {
    if (adding) api.listTags().then(setAll);
  }, [adding]);
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <AnimatePresence initial={false}>
        {props.tags.map((t) => (
          <motion.span key={t.id} layout initial={{ opacity: 0, scale: 0.85 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.85 }} transition={SPRING}>
            <Badge variant="secondary" className="gap-1 pr-1">
              # {t.name}
              <button className="rounded-sm text-muted-foreground hover:text-foreground" aria-label="Etiketi kaldır" onClick={() => props.onRemove(t.id)}>
                <XIcon className="size-3" />
              </button>
            </Badge>
          </motion.span>
        ))}
      </AnimatePresence>
      {adding ? (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            if (name.trim()) props.onAdd(name.trim());
            setName("");
            setAdding(false);
          }}
        >
          <Input
            autoFocus
            list="all-tags"
            placeholder="Etiket"
            className="h-6 w-36 rounded-full text-xs"
            value={name}
            onChange={(e) => setName(e.target.value)}
            onBlur={() => !name && setAdding(false)}
          />
          <datalist id="all-tags">
            {all.map((t) => (
              <option key={t.id} value={t.name} />
            ))}
          </datalist>
        </form>
      ) : (
        <Button size="xs" variant="ghost" className="text-muted-foreground" onClick={() => setAdding(true)}>
          <PlusIcon /> Etiket
        </Button>
      )}
    </div>
  );
}

function FindReplace(props: { onRun: (find: string, replace: string, vocab: boolean) => Promise<void> }) {
  const [open, setOpen] = useState(false);
  const [find, setFind] = useState("");
  const [replace, setReplace] = useState("");
  const [vocab, setVocab] = useState(true);
  return (
    <AnimatePresence mode="popLayout" initial={false}>
      {!open ? (
        <motion.div key="btn" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }}>
          <Button size="sm" variant="outline" onClick={() => setOpen(true)} title="Yanlış duyulan bir ismi her yerde düzelt">
            <ReplaceIcon /> Bul ve değiştir
          </Button>
        </motion.div>
      ) : (
        <motion.form
          key="form"
          initial={{ opacity: 0, width: 0 }}
          animate={{ opacity: 1, width: "auto" }}
          exit={{ opacity: 0, width: 0 }}
          transition={SPRING}
          className="flex items-center gap-1.5 overflow-hidden"
          onSubmit={async (e) => {
            e.preventDefault();
            await props.onRun(find, replace, vocab);
            setOpen(false);
            setFind("");
            setReplace("");
          }}
        >
          <Input autoFocus placeholder="Bul" className="h-7 w-32" value={find} onChange={(e) => setFind(e.target.value)} />
          <Input placeholder="Yerine" className="h-7 w-32" value={replace} onChange={(e) => setReplace(e.target.value)} />
          <label className="flex items-center gap-1 whitespace-nowrap text-xs text-muted-foreground">
            <input type="checkbox" className="accent-foreground" checked={vocab} onChange={(e) => setVocab(e.target.checked)} /> Sözlüğe ekle
          </label>
          <Button size="sm" disabled={!find}>
            Değiştir
          </Button>
          <Button type="button" size="icon-sm" variant="ghost" onClick={() => setOpen(false)} aria-label="Vazgeç">
            <XIcon />
          </Button>
        </motion.form>
      )}
    </AnimatePresence>
  );
}

const SHARE_COLORS = ["bg-chart-1", "bg-chart-2", "bg-chart-3", "bg-chart-4", "bg-chart-5"];

/** Milliseconds each speaker talked; overlapping speech counts for everyone talking. */
export function talkTime(segments: Segment[]) {
  const t = new Map<string, number>();
  for (const s of segments) if (s.speaker_id) t.set(s.speaker_id, (t.get(s.speaker_id) ?? 0) + Math.max(0, s.end_ms - s.start_ms));
  return t;
}

function Speakers(props: { speakers: Speaker[]; segments: Segment[]; onNamed: () => void }) {
  const [open, setOpen] = useState<string | null>(null);
  const [people, setPeople] = useState<string[]>([]);
  useEffect(() => {
    api.listPeople().then(setPeople);
  }, [open]);
  if (!props.speakers.length) return null;
  const talk = talkTime(props.segments);
  const total = [...talk.values()].reduce((a, b) => a + b, 0);
  const share = (id: string) => (total ? (talk.get(id) ?? 0) / total : 0);
  const showShare = props.speakers.filter((s) => talk.get(s.id)).length > 1;
  return (
    <div className="flex flex-col gap-2">
      {showShare && (
        <div className="flex h-1.5 w-full max-w-md overflow-hidden rounded-full bg-muted" aria-hidden>
          {props.speakers.map((s, i) => (
            <div key={s.id} className={SHARE_COLORS[i % SHARE_COLORS.length]} style={{ width: `${share(s.id) * 100}%` }} />
          ))}
        </div>
      )}
      <div className="flex flex-wrap gap-1.5">
      {props.speakers.map((s, i) => (
        <div key={s.id} className="relative flex items-center gap-1">
          <button
            onClick={() => setOpen(open === s.id ? null : s.id)}
            className={cn(
              "flex items-center gap-1.5 rounded-full border py-0.5 pr-2.5 pl-0.5 text-sm transition-colors hover:bg-muted",
              !s.named && "border-dashed text-muted-foreground",
            )}
          >
            <span className={cn("grid size-5 place-items-center rounded-full text-[10px] font-semibold", s.channel === 0 ? "bg-foreground text-background" : "bg-muted text-foreground")}>
              {s.name.slice(0, 1).toLocaleUpperCase("tr")}
            </span>
            {s.name}
            {showShare && (
              <span className="flex items-center gap-1 text-xs text-muted-foreground tabular-nums" title={`${formatClock(talk.get(s.id) ?? 0)} konuştu`}>
                <span className={cn("size-1.5 rounded-full", SHARE_COLORS[i % SHARE_COLORS.length])} />%{Math.round(share(s.id) * 100)}
              </span>
            )}
          </button>
          {s.suggested && (
            <button
              className="flex items-center gap-1 rounded-full border border-dashed px-2 py-0.5 text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
              title={`Toplantıda "${s.suggested}" diye hitap edildi: bu adı ver`}
              onClick={() => api.nameSpeaker(s.id, s.suggested!).then(props.onNamed)}
            >
              {s.suggested}?
              <CheckIcon className="size-3" />
            </button>
          )}
          <AnimatePresence>
            {open === s.id && (
              <SpeakerPopover
                speaker={s}
                people={people}
                onClose={() => setOpen(null)}
                onDone={() => {
                  setOpen(null);
                  props.onNamed();
                }}
              />
            )}
          </AnimatePresence>
        </div>
      ))}
      </div>
    </div>
  );
}

function SpeakerPopover(props: { speaker: Speaker; people: string[]; onDone: () => void; onClose: () => void }) {
  const [name, setName] = useState(props.speaker.named ? props.speaker.name : (props.speaker.suggested ?? ""));
  const [err, setErr] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const audio = useRef<HTMLAudioElement | null>(null);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const down = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && props.onClose();
    document.addEventListener("mousedown", down);
    return () => {
      document.removeEventListener("mousedown", down);
      audio.current?.pause();
    };
  }, []);

  async function play() {
    try {
      const buf = await api.getSpeakerClip(props.speaker.id);
      const url = URL.createObjectURL(new Blob([buf], { type: "audio/wav" }));
      audio.current?.pause();
      audio.current = new Audio(url);
      audio.current.onended = () => setPlaying(false);
      setPlaying(true);
      await audio.current.play();
    } catch (e) {
      setErr(String(e));
      setPlaying(false);
    }
  }

  async function save() {
    try {
      await api.nameSpeaker(props.speaker.id, name);
      props.onDone();
    } catch (e) {
      setErr(String(e));
    }
  }

  return (
    <motion.div
      ref={ref}
      initial={{ opacity: 0, y: 6, scale: 0.97 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: 6, scale: 0.97 }}
      transition={{ duration: 0.15 }}
      className="absolute top-full left-0 z-30 mt-2 flex w-64 flex-col gap-2 rounded-xl border bg-popover p-3 text-popover-foreground shadow-lg"
    >
      <Button size="sm" variant="outline" onClick={play}>
        {playing ? <Loader2Icon className="animate-spin" /> : <PlayIcon />} Örnek sesi dinle
      </Button>
      <Input autoFocus list="people" placeholder="Bu kim?" value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === "Enter" && save()} />
      <datalist id="people">
        {props.people.map((p) => (
          <option key={p} value={p} />
        ))}
      </datalist>
      <Button size="sm" onClick={save} disabled={!name.trim()}>
        Kaydet
      </Button>
      {err && <p className="text-xs text-destructive">{err}</p>}
    </motion.div>
  );
}

/** The meeting as one Markdown document: summary, tasks, notes and the transcript. */
export function meetingMarkdown(m: MeetingDetail, segments: Segment[]) {
  const out = [`# ${m.title}`, ""];
  const meta = [formatDate(m.started_at)];
  if (m.ended_at) meta.push(formatClock(m.ended_at - m.started_at));
  const names = m.speakers.map((s) => s.name);
  if (names.length) meta.push(names.join(", "));
  out.push(meta.join(" · "), "");
  // The summary brings its own "##" sections.
  if (m.summary_md?.trim()) out.push(m.summary_md.trim(), "");
  if (m.chapters.length) {
    out.push("## Bölümler", "");
    for (const c of m.chapters) out.push(`- ${formatClock(c.start_ms)} ${c.title}`);
    out.push("");
  }
  if (m.tasks.length) {
    out.push("## Görevler", "");
    for (const t of m.tasks) out.push(`- [${t.done ? "x" : " "}] ${t.text}${t.assignee ? ` (${t.assignee})` : ""}${t.due ? ` — son tarih ${t.due}` : ""}`);
    out.push("");
  }
  if (m.scratchpad_md.trim()) out.push("## Notlar", "", m.scratchpad_md.trim(), "");
  if (segments.length) {
    out.push("## Transkript", "");
    for (const s of segments) out.push(`**${s.speaker_name}** [${formatClock(s.start_ms)}]: ${s.text}`, "");
  }
  return out.join("\n").trimEnd() + "\n";
}

function ExportButton(props: { m: MeetingDetail; segments: Segment[] }) {
  const [done, setDone] = useState(false);
  async function copy() {
    const md = meetingMarkdown(props.m, props.segments);
    if (!isTauri) {
      // In a browser also save it as a file; first, so a refused clipboard does not stop it.
      const a = document.createElement("a");
      a.href = URL.createObjectURL(new Blob([md], { type: "text/markdown" }));
      a.download = `${props.m.title.replace(/[\\/:*?"<>|]+/g, " ").trim() || "toplanti"}.md`;
      a.click();
      // Safari cancels a download whose URL is revoked at once.
      setTimeout(() => URL.revokeObjectURL(a.href), 1000);
    }
    await navigator.clipboard.writeText(md);
    setDone(true);
    setTimeout(() => setDone(false), 1500);
  }
  return (
    <Button size="sm" variant="ghost" onClick={() => copy().catch(() => {})} title="Özet, görevler, notlar ve transkript tek Markdown belgesi">
      {done ? <CheckIcon /> : <CopyIcon />} {done ? "Kopyalandı" : "Markdown"}
    </Button>
  );
}

/** "PDF": the minutes (summary, chapters, tasks, notes; not the transcript) printed on their
 * own, black on white, through the system print dialog, which saves PDFs everywhere. */
function PrintButton(props: { m: MeetingDetail }) {
  function print() {
    const md = meetingMarkdown(props.m, [])
      .replace(/^- \[x\] /gm, "- ☑ ")
      .replace(/^- \[ \] /gm, "- ☐ ");
    // macOS may never send "afterprint": drop a sheet left from an earlier print.
    document.querySelectorAll(".print-sheet").forEach((e) => e.remove());
    const sheet = document.createElement("div");
    sheet.className = "print-sheet prose";
    sheet.innerHTML = renderMarkdown(md); // escapes everything first
    document.body.append(sheet);
    document.title = props.m.title; // the PDF's suggested file name
    const done = () => {
      sheet.remove();
      document.title = "Katip";
      window.removeEventListener("afterprint", done);
    };
    window.addEventListener("afterprint", done);
    window.print();
  }
  return (
    <Button size="sm" variant="ghost" onClick={print} title="Özet, görevler ve notlar; yazdır ya da PDF olarak kaydet">
      <PrinterIcon /> PDF
    </Button>
  );
}

/** Account only: a read-only link to the notes (summary and tasks, not the transcript). */
function ShareButton({ id }: { id: string }) {
  const [token, setToken] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    api.getShare(id).then(setToken).catch(() => {});
  }, [id]);
  const link = (t: string) => `${getAccount()!.server}/s/${t}`;
  async function share() {
    const t = token ?? (await api.shareMeeting(id, true));
    setToken(t);
    if (t) await navigator.clipboard.writeText(link(t)).catch(() => {});
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  }
  return (
    <span className="flex items-center">
      <Button size="sm" variant="ghost" onClick={() => share().catch(() => {})} title="Özet ve görevler için salt okunur bağlantı (transkript ve ses paylaşılmaz)">
        {copied ? <CheckIcon /> : <Link2Icon />} {copied ? "Bağlantı kopyalandı" : token ? "Bağlantıyı kopyala" : "Paylaş"}
      </Button>
      {token && (
        <Button size="icon-sm" variant="ghost" title="Paylaşımı kapat" onClick={() => api.shareMeeting(id, false).then(setToken).catch(() => {})}>
          <Link2OffIcon />
        </Button>
      )}
    </span>
  );
}
