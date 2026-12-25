import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Dialog } from "radix-ui";
import { CalendarRangeIcon, CheckSquareIcon, ContactRoundIcon, LayoutDashboardIcon, LayoutTemplateIcon, MicIcon, SearchIcon, SettingsIcon, SparklesIcon, UploadIcon, UsersIcon } from "lucide-react";
import { api, formatDate, MeetingRow, TaskWithMeeting } from "@/api";
import { isDesktop } from "@/bridge";
import { WEEK_QUESTION } from "./ChatPanel";
import { cn } from "@/lib/utils";
import { Kbd } from "@/components/ui/kbd";

type Item = { key: string; title: string; hint?: string; icon: ReactNode; run: () => void };

const fold = (s: string) => s.toLocaleLowerCase("tr");

/** Ctrl/Cmd+K: jump to a meeting (searching titles, notes and transcripts) or run an action. */
export function CommandPalette(props: {
  recording: boolean;
  onNavigate: (kind: "overview" | "chat" | "tasks" | "people" | "templates" | "settings") => void;
  onOpenMeeting: (id: string, find?: string) => void;
  /** A task's meeting, on its Tasks tab. */
  onOpenTask: (meetingId: string) => void;
  onAsk: (question: string) => void;
  onStart: (source: "online" | "in_person") => void;
  onImport: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [meetings, setMeetings] = useState<MeetingRow[]>([]);
  const [tasks, setTasks] = useState<TaskWithMeeting[]>([]);
  useEffect(() => {
    if (open) api.allTasks(false).then(setTasks, () => setTasks([]));
  }, [open]);
  // The chosen row by key: meeting results arrive later and must not move the highlight.
  const [selKey, setSelKey] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setOpen((o) => !o);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    if (!open) return;
    let stale = false; // a slow answer to an older query must not replace a newer one
    const t = setTimeout(
      () => api.listMeetings(query.trim()).then((m) => !stale && setMeetings(m.slice(0, 8)), () => !stale && setMeetings([])),
      120,
    );
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [open, query]);

  const items = useMemo(() => {
    const go = (fn: () => void) => () => {
      setOpen(false);
      setQuery("");
      fn();
    };
    const actions: Item[] = [
      ...(props.recording
        ? []
        : isDesktop
          ? [
              { key: "rec-online", title: "Kaydı başlat (çevrim içi toplantı)", icon: <MicIcon />, run: go(() => props.onStart("online")) },
              { key: "rec-person", title: "Kaydı başlat (yüz yüze)", icon: <UsersIcon />, run: go(() => props.onStart("in_person")) },
            ]
          : [{ key: "rec-person", title: "Kaydı başlat", icon: <MicIcon />, run: go(() => props.onStart("in_person")) }]),
      { key: "import", title: "Ses dosyası yükle", icon: <UploadIcon />, run: go(props.onImport) },
      { key: "overview", title: "Genel bakış", icon: <LayoutDashboardIcon />, run: go(() => props.onNavigate("overview")) },
      { key: "chat", title: "Toplantılarına sor", icon: <SparklesIcon />, run: go(() => props.onNavigate("chat")) },
      { key: "week", title: "Bu haftayı özetle", icon: <CalendarRangeIcon />, run: go(() => props.onAsk(WEEK_QUESTION)) },
      { key: "tasks", title: "Görevler", icon: <CheckSquareIcon />, run: go(() => props.onNavigate("tasks")) },
      { key: "people", title: "Kişiler", icon: <ContactRoundIcon />, run: go(() => props.onNavigate("people")) },
      { key: "templates", title: "Şablonlar", icon: <LayoutTemplateIcon />, run: go(() => props.onNavigate("templates")) },
      { key: "settings", title: "Ayarlar", icon: <SettingsIcon />, run: go(() => props.onNavigate("settings")) },
    ];
    const q = fold(query.trim());
    const found: Item[] = meetings.map((m) => ({
      key: m.id,
      title: m.title,
      hint: formatDate(m.started_at),
      icon: <SearchIcon />,
      run: go(() => props.onOpenMeeting(m.id, query.trim() || undefined)),
    }));
    // Open tasks whose text has the words typed (from two letters on).
    const taskHits: Item[] =
      q.length < 2
        ? []
        : tasks
            .filter((t) => t.meeting_id && fold(t.text).includes(q))
            .slice(0, 5)
            .map((t) => ({
              key: `t-${t.id}`,
              title: t.text,
              hint: t.meeting_title ?? undefined,
              icon: <CheckSquareIcon />,
              run: go(() => props.onOpenTask(t.meeting_id!)),
            }));
    return [...actions.filter((a) => !q || fold(a.title).includes(q)), ...found, ...taskHits];
  }, [meetings, tasks, query, props]);

  const sel = Math.max(0, items.findIndex((i) => i.key === selKey));
  useEffect(() => setSelKey(null), [query, open]);
  useEffect(() => {
    list.current?.querySelector(`[data-index="${sel}"]`)?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  function onKeyDown(e: React.KeyboardEvent) {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const n = items.length || 1;
      setSelKey(items[(sel + (e.key === "ArrowDown" ? 1 : n - 1)) % n]?.key ?? null);
    } else if (e.key === "Enter") {
      e.preventDefault();
      items[sel]?.run();
    }
  }

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(o) => {
        setOpen(o);
        if (!o) setQuery("");
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/20 supports-backdrop-filter:backdrop-blur-xs data-open:animate-in data-open:fade-in-0" />
        <Dialog.Content
          aria-describedby={undefined}
          className="fixed top-[15vh] left-1/2 z-50 flex w-[min(36rem,calc(100vw-2rem))] -translate-x-1/2 flex-col overflow-hidden rounded-xl border bg-popover text-popover-foreground shadow-lg data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95"
          onKeyDown={onKeyDown}
        >
          <Dialog.Title className="sr-only">Komut paleti</Dialog.Title>
          <div className="flex items-center gap-2 border-b px-3">
            <SearchIcon className="size-4 text-muted-foreground" />
            <input
              autoFocus
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Toplantı ara ya da komut yaz…"
              className="h-11 flex-1 bg-transparent text-sm outline-none placeholder:text-muted-foreground"
            />
            <Kbd>Esc</Kbd>
          </div>
          <div ref={list} role="listbox" className="max-h-[50vh] overflow-y-auto p-1.5">
            {items.length === 0 && <p className="px-3 py-6 text-center text-sm text-muted-foreground">Sonuç yok.</p>}
            {items.map((it, i) => (
              <button
                key={it.key}
                data-index={i}
                role="option"
                aria-selected={i === sel}
                onMouseMove={() => setSelKey(it.key)}
                onClick={it.run}
                className={cn(
                  "flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left text-sm [&_svg]:size-4 [&_svg]:shrink-0 [&_svg]:text-muted-foreground",
                  i === sel && "bg-muted",
                )}
              >
                {it.icon}
                <span className="min-w-0 flex-1 truncate">{it.title}</span>
                {it.hint && <span className="shrink-0 text-xs text-muted-foreground">{it.hint}</span>}
              </button>
            ))}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
