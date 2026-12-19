import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";
import { getAccount, importAudio, isTauri, listen } from "@/bridge";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { openUrl } from "@tauri-apps/plugin-opener";
import { latestRelease, type Release } from "@/lib/update";
import { AnimatePresence, motion } from "framer-motion";
import {
  CheckSquareIcon,
  ContactRoundIcon,
  LayoutDashboardIcon,
  LayoutTemplateIcon,
  LoaderIcon,
  LogInIcon,
  MicIcon,
  MinusIcon,
  SearchIcon,
  SettingsIcon,
  SparklesIcon,
  SquareIcon,
  UploadIcon,
  UsersIcon,
  XIcon,
} from "lucide-react";
import { api, Device, formatClock, formatDate, MeetingRow, SetupStatus, Tag } from "@/api";
import { cn } from "@/lib/utils";
import { useIsMobile } from "@/hooks/use-mobile";
import { Button } from "@/components/ui/button";
import { Separator } from "@/components/ui/separator";
import { Badge } from "@/components/ui/badge";
import {
  Sidebar,
  SidebarContent,
  SidebarFooter,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarInput,
  SidebarInset,
  SidebarMenu,
  SidebarMenuBadge,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
} from "@/components/ui/sidebar";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { SPRING, StatusDot, Toast } from "@/components/app-ui";
import { Marked, MeetingView } from "./MeetingView";
import { dayGroup } from "@/lib/text";
import { SettingsView } from "./SettingsView";
import { ChatPanel } from "./ChatPanel";
import { TasksView } from "./TasksView";
import { TemplatesView } from "./TemplatesView";
import { OverviewView } from "./OverviewView";
import { Kbd } from "@/components/ui/kbd";
import { CommandPalette } from "./CommandPalette";
import { PeopleView } from "./PeopleView";

export type View =
  | { kind: "overview" }
  | { kind: "meeting"; id: string; find?: string; at?: number; tab?: { to: "tasks" } }
  | { kind: "chat"; draft?: string }
  | { kind: "tasks" }
  | { kind: "people" }
  | { kind: "templates" }
  | { kind: "settings" };

const NAV: { kind: View["kind"]; title: string; icon: ReactNode }[] = [
  { kind: "overview", title: "Genel bakış", icon: <LayoutDashboardIcon /> },
  { kind: "chat", title: "Toplantılarına sor", icon: <SparklesIcon /> },
  { kind: "tasks", title: "Görevler", icon: <CheckSquareIcon /> },
  { kind: "people", title: "Kişiler", icon: <ContactRoundIcon /> },
  { kind: "templates", title: "Şablonlar", icon: <LayoutTemplateIcon /> },
];

export default function App() {
  const [meetings, setMeetings] = useState<MeetingRow[]>([]);
  const [snippets, setSnippets] = useState<Record<string, string>>({});
  const [query, setQuery] = useState("");
  const [tags, setTags] = useState<Tag[]>([]);
  const [tagFilter, setTagFilter] = useState<string | null>(null);
  const [openTasks, setOpenTasks] = useState(0);
  const [view, setView] = useState<View>({ kind: "overview" });
  const [recording, setRecording] = useState<{ meeting_id: string; elapsed_ms: number; upload_pending?: boolean } | null>(null);
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  const [error, setError] = useState<string | null>(null);
  // A deleted meeting goes for good only after a few seconds, so "Geri al" can bring it back.
  // Closing the app in between keeps it: the safe side.
  const [deleting, setDeleting] = useState<{ id: string; title: string } | null>(null);
  const deleteTimer = useRef<{ id: string; timer: number } | null>(null);
  const isMobile = useIsMobile();
  const shown = deleting ? meetings.filter((m) => m.id !== deleting.id) : meetings;

  const seq = useRef(0);
  const refresh = useCallback(() => {
    // Typing fast: a slower answer for an older query must not replace the newer list.
    const n = ++seq.current;
    api.listMeetings(query, tagFilter).then((m) => n === seq.current && setMeetings(m)).catch((e) => setError(String(e)));
    // Where each hit is in the transcript, shown under the result.
    // Cleared first: the old query's snippets must not sit under the new results.
    setSnippets({});
    if (query.trim()) api.searchSnippets(query).then((s) => n === seq.current && setSnippets(s), () => {});
    api.listTags().then(setTags);
    api.allTasks(false).then((t) => setOpenTasks(t.length));
  }, [query, tagFilter]);

  useEffect(() => {
    const t = setTimeout(refresh, 150);
    return () => clearTimeout(t);
  }, [refresh]);

  // Listeners stay registered while the search changes; they call the latest refresh.
  const refreshNow = useRef(refresh);
  refreshNow.current = refresh;
  useEffect(() => {
    const refresh = () => refreshNow.current();
    api.recordingState().then(setRecording);
    api.setupStatus().then(setSetup);
    const un = [
      listen("meeting:status", () => refresh()),
      listen<string>("app:error", (e) => setError(e.payload)),
      listen<{ from: string; to: string }>("meeting:uploaded", (e) => {
        setView((v) => (v.kind === "meeting" && v.id === e.payload.from ? { kind: "meeting", id: e.payload.to } : v));
        refresh();
      }),
      listen("recording:changed", () => {
        api.recordingState().then(setRecording);
        refresh();
      }),
    ];
    return () => un.forEach((p) => p.then((f) => f()));
  }, []);

  function finishDelete(id: string) {
    deleteTimer.current = null;
    setDeleting((d) => (d?.id === id ? null : d));
    // Opened again in the meantime (from a task or a chat link): it is going, so leave it.
    setView((v) => (v.kind === "meeting" && v.id === id ? { kind: "overview" } : v));
    api
      .deleteMeeting(id)
      .catch((e) => setError(`Silinemedi: ${e}`))
      // The latest refresh: this one was made before any search typed in the last seconds.
      .finally(() => refreshNow.current());
  }

  function removeMeeting(id: string) {
    // One at a time: an earlier one still waiting goes now.
    if (deleteTimer.current) {
      clearTimeout(deleteTimer.current.timer);
      finishDelete(deleteTimer.current.id);
    }
    deleteTimer.current = { id, timer: window.setTimeout(() => finishDelete(id), 8000) };
    setDeleting({ id, title: meetings.find((m) => m.id === id)?.title ?? "Toplantı" });
    setView({ kind: "overview" });
  }

  function undoDelete() {
    if (!deleteTimer.current) return;
    clearTimeout(deleteTimer.current.timer);
    const id = deleteTimer.current.id;
    deleteTimer.current = null;
    setDeleting(null);
    setView({ kind: "meeting", id });
  }

  async function start(source: "online" | "in_person") {
    setError(null);
    try {
      const id = await api.startRecording(source);
      setView({ kind: "meeting", id });
      setRecording({ meeting_id: id, elapsed_ms: 0 });
      refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  const demo = !!setup && (!setup.deepgram_key || (setup.llm_mode === "api" && !setup.anthropic_key));
  const activeMeeting = view.kind === "meeting" ? meetings.find((m) => m.id === view.id) : undefined;
  const crumb =
    view.kind === "meeting"
      ? { title: activeMeeting?.title ?? "Toplantı", icon: <MicIcon /> }
      : view.kind === "settings"
        ? { title: "Ayarlar", icon: <SettingsIcon /> }
        : NAV.find((n) => n.kind === view.kind)!;
  const viewKey = view.kind === "meeting" ? `meeting-${view.id}` : view.kind;

  return (
    <SidebarProvider className="relative h-svh overflow-clip">
      <CloseSheetOn view={view} />
      <CommandPalette
        recording={!!recording}
        onNavigate={(kind) => setView({ kind } as View)}
        onOpenMeeting={(id, find) => setView({ kind: "meeting", id, find })}
        onOpenTask={(id) => setView({ kind: "meeting", id, tab: { to: "tasks" } })}
        onAsk={(draft) => setView({ kind: "chat", draft })}
        onStart={start}
        onImport={() => document.getElementById("katip-import")?.click()}
      />
      <Sidebar collapsible="icon" variant="inset">
        <SidebarHeader data-tauri-drag-region className="h-14 justify-center">
          <SidebarMenuButton onClick={() => setView({ kind: "overview" })}>
            <img src="/katip.svg" alt="" className="size-5 shrink-0" />
            <span className="font-heading font-semibold tracking-tight">Katip</span>
          </SidebarMenuButton>
        </SidebarHeader>

        <SidebarContent>
          <SidebarGroup>
            <AnimatePresence mode="popLayout" initial={false}>
              {recording ? (
                <motion.div key="rec" initial={{ opacity: 0, scale: 0.96 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.96 }} transition={SPRING}>
                  <RecordingCard
                    elapsedStart={recording.elapsed_ms}
                    waiting={recording.upload_pending}
                    onOpen={() => setView({ kind: "meeting", id: recording.meeting_id })}
                    onStopped={(id) => {
                      setRecording(null);
                      setView({ kind: "meeting", id });
                      refresh();
                    }}
                  />
                </motion.div>
              ) : (
                <motion.div key="idle" initial={{ opacity: 0, scale: 0.96 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.96 }} transition={SPRING}>
                  <SidebarMenuItem className="flex items-center gap-2">
                    <SidebarMenuButton
                      tooltip="Kaydı başlat"
                      onClick={() => start(isTauri ? "online" : "in_person")}
                      className="min-w-8 bg-primary text-primary-foreground duration-200 ease-linear hover:bg-primary/90 hover:text-primary-foreground active:bg-primary/90 active:text-primary-foreground"
                    >
                      <MicIcon />
                      <span>Kaydı başlat</span>
                    </SidebarMenuButton>
                    <Tooltip>
                      <TooltipTrigger asChild>
                        <Button
                          aria-label="Yüz yüze toplantı"
                          onClick={() => start("in_person")}
                          className={cn("size-8 group-data-[collapsible=icon]:hidden", !isTauri && "hidden")}
                          size="icon"
                          variant="outline"
                        >
                          <UsersIcon />
                        </Button>
                      </TooltipTrigger>
                      <TooltipContent>Yüz yüze toplantı (sadece mikrofon)</TooltipContent>
                    </Tooltip>
                    <ImportButton />
                  </SidebarMenuItem>
                </motion.div>
              )}
            </AnimatePresence>
          </SidebarGroup>

          <SidebarGroup>
            <SidebarMenu>
              {NAV.map((n) => (
                <SidebarMenuItem key={n.kind}>
                  <SidebarMenuButton tooltip={n.title} isActive={view.kind === n.kind} onClick={() => setView({ kind: n.kind } as View)}>
                    {n.icon}
                    <span>{n.title}</span>
                  </SidebarMenuButton>
                  {n.kind === "tasks" && openTasks > 0 && <SidebarMenuBadge>{openTasks}</SidebarMenuBadge>}
                </SidebarMenuItem>
              ))}
            </SidebarMenu>
          </SidebarGroup>

          <SidebarGroup className="min-h-0 flex-1 group-data-[collapsible=icon]:hidden">
            <SidebarGroupLabel>Toplantılar</SidebarGroupLabel>
            <div className="relative px-0.5">
              <SearchIcon className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
              <SidebarInput placeholder="Toplantılarda ara…" value={query} onChange={(e) => setQuery(e.target.value)} className="pl-8" />
              {!isMobile && !query && (
                <Kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2" title="Komut paleti">
                  {/Mac|iPhone|iPad/.test(navigator.userAgent) ? "⌘K" : "Ctrl K"}
                </Kbd>
              )}
            </div>
            {tags.length > 0 && (
              <div className="flex flex-wrap gap-1 px-0.5 pt-2">
                {tags.map((t) => (
                  <button key={t.id} onClick={() => setTagFilter(tagFilter === t.id ? null : t.id)} title={`${t.count} toplantı`}>
                    <Badge variant={tagFilter === t.id ? "default" : "outline"} className="cursor-pointer">
                      # {t.name}
                    </Badge>
                  </button>
                ))}
              </div>
            )}
            <SidebarMenu className="mt-2 min-h-0 overflow-y-auto">
              <AnimatePresence initial={false}>
                {shown.flatMap((m, i) => [
                  // A heading where the day group changes: "Bugün", "Dün", "Bu hafta", months.
                  ...(i === 0 || dayGroup(shown[i - 1].started_at) !== dayGroup(m.started_at)
                    ? [
                        <motion.li key={`g-${dayGroup(m.started_at)}`} layout className="list-none px-2 pt-2 pb-0.5 text-[11px] font-medium text-muted-foreground first:pt-0">
                          {dayGroup(m.started_at)}
                        </motion.li>,
                      ]
                    : []),
                  <motion.li
                    key={m.id}
                    layout
                    initial={{ opacity: 0, x: -6 }}
                    animate={{ opacity: 1, x: 0 }}
                    exit={{ opacity: 0, x: -6 }}
                    transition={SPRING}
                    className="list-none"
                  >
                    <SidebarMenuButton
                      size="lg"
                      isActive={view.kind === "meeting" && view.id === m.id}
                      onClick={() => setView({ kind: "meeting", id: m.id, find: query.trim() || undefined })}
                      className="h-auto py-1.5"
                    >
                      <div className="flex min-w-0 flex-1 flex-col">
                        <span className="truncate text-sm font-medium">{m.title}</span>
                        <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                          {m.status !== "ready" && <StatusDot status={m.status} />}
                          {formatDate(m.started_at)}
                          {m.ended_at && ` · ${formatClock(m.ended_at - m.started_at)}`}
                        </span>
                        {query.trim() && snippets[m.id] && (
                          <span className="line-clamp-2 text-xs text-muted-foreground">
                            <Marked text={snippets[m.id]} find={query.trim().split(/\s+/)[0]} />
                          </span>
                        )}
                      </div>
                    </SidebarMenuButton>
                  </motion.li>,
                ])}
              </AnimatePresence>
              {shown.length === 0 && (
                <p className="px-2 py-3 text-xs text-muted-foreground">{query || tagFilter ? "Sonuç yok." : "Henüz toplantı yok."}</p>
              )}
            </SidebarMenu>
          </SidebarGroup>
        </SidebarContent>

        <SidebarFooter>
          <SidebarMenu>
            {isTauri && <UpdateNote />}
            {isTauri && !getAccount() && (
              <SidebarMenuItem>
                <SidebarMenuButton tooltip="Giriş yap" onClick={() => setView({ kind: "settings" })}>
                  <LogInIcon />
                  <span>Giriş yap</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            )}
            <SidebarMenuItem>
              <SidebarMenuButton tooltip="Ayarlar" isActive={view.kind === "settings"} onClick={() => setView({ kind: "settings" })} className="text-muted-foreground">
                <SettingsIcon />
                <span>Ayarlar</span>
              </SidebarMenuButton>
              {demo && (
                <SidebarMenuBadge>
                  <Badge variant="outline" className="h-4 px-1.5 text-[10px]">
                    demo
                  </Badge>
                </SidebarMenuBadge>
              )}
            </SidebarMenuItem>
          </SidebarMenu>
        </SidebarFooter>
      </Sidebar>

      <SidebarInset className="w-auto min-w-0 min-h-0 overflow-hidden md:peer-data-[variant=inset]:ml-0">
        <header data-tauri-drag-region className="sticky top-0 z-40 flex h-14 shrink-0 items-center gap-3 border-b pl-4 pr-2 md:pl-6">
          <SidebarTrigger />
          <Separator orientation="vertical" className="mr-1 h-4 data-[orientation=vertical]:self-center" />
          <AnimatePresence mode="wait" initial={false}>
            <motion.span
              key={crumb.title}
              initial={{ opacity: 0, y: 4 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.15 }}
              className="flex min-w-0 items-center gap-2 text-sm font-medium [&>svg]:size-3.5 [&>svg]:shrink-0 [&>svg]:text-muted-foreground"
            >
              {crumb.icon}
              <span className="truncate">{crumb.title}</span>
            </motion.span>
          </AnimatePresence>
          {isTauri && !navigator.userAgent.includes("Mac") && <WindowControls />}
        </header>

        <div className={cn("flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto", isMobile && "pb-28")}>
          <AnimatePresence mode="wait" initial={false}>
            <motion.div
              key={viewKey}
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -4 }}
              transition={{ duration: 0.18, ease: [0.2, 0, 0, 1] }}
              className="flex flex-1 flex-col gap-4 p-4 md:p-6"
            >
              {view.kind === "overview" && (
                <OverviewView
                  meetings={shown}
                  setup={setup}
                  onOpenMeeting={(id) => setView({ kind: "meeting", id })}
                  onNavigate={(kind) => setView({ kind } as View)}
                  onAsk={(draft) => setView({ kind: "chat", draft })}
                />
              )}
              {view.kind === "meeting" && (
                <MeetingView
                  id={view.id}
                  find={view.find}
                  at={view.at}
                  tab={view.tab}
                  isRecording={recording?.meeting_id === view.id}
                  onDelete={removeMeeting}
                  onChanged={refresh}
                />
              )}
              {view.kind === "chat" && (
                <div className="mx-auto flex w-full max-w-3xl flex-1 flex-col gap-4">
                  <ChatPanel key={view.draft ?? ""} meetingId={null} draft={view.draft} onCite={(id, at) => setView({ kind: "meeting", id, at })} />
                </div>
              )}
              {view.kind === "tasks" && <TasksView onOpenMeeting={(id) => setView({ kind: "meeting", id })} onChanged={refresh} />}
              {view.kind === "people" && (
                <PeopleView onOpenMeeting={(id) => setView({ kind: "meeting", id })} onAsk={(draft) => setView({ kind: "chat", draft })} onChanged={refresh} />
              )}
              {view.kind === "templates" && <TemplatesView />}
              {view.kind === "settings" && <SettingsView onSaved={() => api.setupStatus().then(setSetup)} />}
            </motion.div>
          </AnimatePresence>
        </div>
      </SidebarInset>
      {isMobile && (
        // On a phone the sidebar is a sheet: keep the record control in reach.
        <div className="fixed inset-x-0 bottom-0 z-40 border-t bg-background/90 p-3 pb-[max(0.75rem,env(safe-area-inset-bottom))] backdrop-blur">
          {recording ? (
            <RecordingCard
              elapsedStart={recording.elapsed_ms}
              waiting={recording.upload_pending}
              onOpen={() => setView({ kind: "meeting", id: recording.meeting_id })}
              onStopped={(id) => {
                setRecording(null);
                setView({ kind: "meeting", id });
                refresh();
              }}
            />
          ) : (
            <Button size="lg" className="h-12 w-full text-base" onClick={() => start(isTauri ? "online" : "in_person")}>
              <MicIcon /> Kaydı başlat
            </Button>
          )}
        </div>
      )}
      <Toast message={error} onClose={() => setError(null)} />
      <DropImport
        onImported={(id) => {
          setView({ kind: "meeting", id });
          refresh();
        }}
        onError={(e) => setError(e)}
      />
      <AnimatePresence>
        {deleting && (
          <motion.div
            key={deleting.id}
            initial={{ opacity: 0, y: 12 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 12 }}
            transition={SPRING}
            role="status"
            className="fixed bottom-24 left-1/2 z-50 flex max-w-[calc(100vw-2rem)] -translate-x-1/2 items-center gap-3 rounded-xl border bg-popover py-2 pr-2 pl-4 text-sm text-popover-foreground shadow-lg md:bottom-6"
          >
            <span className="truncate">
              <span className="font-medium">{deleting.title}</span> silindi
            </span>
            <Button size="sm" variant="outline" onClick={undoDelete}>
              Geri al
            </Button>
          </motion.div>
        )}
      </AnimatePresence>
    </SidebarProvider>
  );
}

/** On a phone the sidebar is a sheet over the page: going somewhere closes it. */
function CloseSheetOn({ view }: { view: View }) {
  const { setOpenMobile } = useSidebar();
  useEffect(() => setOpenMobile(false), [view, setOpenMobile]);
  return null;
}

/** A file dropped anywhere on the window is imported, like "Ses dosyası yükle". */
function DropImport(props: { onImported: (id: string) => void; onError: (e: string) => void }) {
  const [state, setState] = useState<"idle" | "over" | "busy">("idle");
  const [progress, setProgress] = useState(0);
  const cb = useRef(props);
  cb.current = props;
  // One import at a time; several files dropped or picked together go one after another.
  const busy = useRef(false);
  const run = useRef<(jobs: [string, () => Promise<string>][]) => Promise<void>>(async () => {});
  run.current = async (jobs) => {
    if (busy.current) return cb.current.onError("Önceki dosya hâlâ içe aktarılıyor; bitince yeniden dene.");
    if (!jobs.length) return setState("idle");
    busy.current = true;
    setState("busy");
    try {
      for (const [name, job] of jobs) {
        setProgress(0);
        try {
          cb.current.onImported(await job());
        } catch (e) {
          cb.current.onError(`${name} yüklenemedi: ${e}`);
        }
      }
    } finally {
      busy.current = false;
      setState("idle");
    }
  };
  useEffect(() => {
    const show = (s: "idle" | "over") => setState((cur) => (cur === "busy" ? cur : s));
    if (isTauri) {
      // The desktop gets paths, not files: Rust reads the file itself.
      const un = getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over") show("over");
        else if (p.type === "leave") show("idle");
        else run.current(p.paths.map((path) => [path.split(/[\\/]/).pop() ?? path, () => api.importAudioPath(path)]));
      });
      return () => void un.then((f) => f());
    }
    // Browser: only drags that carry files; enter/leave fire for every child element crossed.
    const hasFiles = (e: DragEvent) => [...(e.dataTransfer?.types ?? [])].includes("Files");
    let depth = 0;
    const enter = (e: DragEvent) => hasFiles(e) && (depth++, show("over"));
    const over = (e: DragEvent) => hasFiles(e) && e.preventDefault();
    const leave = (e: DragEvent) => hasFiles(e) && --depth <= 0 && ((depth = 0), show("idle"));
    const drop = (e: DragEvent) => {
      if (!hasFiles(e)) return;
      e.preventDefault();
      depth = 0;
      run.current([...(e.dataTransfer?.files ?? [])].map((f) => [f.name, () => importAudio(f, setProgress)]));
    };
    const on: [string, (e: DragEvent) => unknown][] = [["dragenter", enter], ["dragover", over], ["dragleave", leave], ["drop", drop]];
    on.forEach(([n, f]) => window.addEventListener(n, f as EventListener));
    return () => on.forEach(([n, f]) => window.removeEventListener(n, f as EventListener));
  }, []);
  // Always mounted, so "Ses dosyası yükle" works from the palette too (also while recording, or
  // on a phone where the sidebar is closed).
  const picker = (
    <input
      id="katip-import"
      type="file"
      hidden
      multiple
      accept="audio/*,video/mp4,.m4a,.mp3,.wav,.flac,.ogg,.opus,.aac,.webm,.mp4,.mov"
      onChange={(e) => {
        const files = [...(e.target.files ?? [])];
        e.target.value = ""; // the same file can be picked again after an error
        run.current(files.map((f) => [f.name, () => importAudio(f, setProgress)]));
      }}
    />
  );
  // The input keeps one place in the tree: moving it would re-create it, and a pick made in a
  // dialog opened before the state changed would land on the old, detached element.
  return (
    <>
      {picker}
      {state !== "idle" && (
        <div className="pointer-events-none fixed inset-0 z-50 grid place-items-center bg-background/70 backdrop-blur-sm">
          <div className="flex flex-col items-center gap-2 rounded-2xl border-2 border-dashed bg-card px-10 py-8 text-center">
            {state === "over" ? <UploadIcon className="size-6" /> : <LoaderIcon className="size-6 animate-spin" />}
            <p className="font-medium">
              {state === "over" ? "Ses dosyasını bırak" : progress > 0 && progress < 1 ? `Yükleniyor… %${Math.round(progress * 100)}` : "İçe aktarılıyor…"}
            </p>
            <p className="text-sm text-muted-foreground">Toplantı olarak eklenir, kendi kaydın gibi işlenir.</p>
          </div>
        </div>
      )}
    </>
  );
}

const DISMISSED_UPDATE = "katip.update.dismissed";

/** "Katip 0.1.3 çıktı": a newer desktop release, checked at start and once a day; closing it
 * hides that version for good. */
function UpdateNote() {
  const [rel, setRel] = useState<Release | null>(null);
  useEffect(() => {
    let stop = false;
    const check = () =>
      getVersion()
        .then(latestRelease)
        .then((r) => !stop && setRel(r && localStorage.getItem(DISMISSED_UPDATE) !== r.version ? r : null))
        .catch(() => {}); // offline, or GitHub's rate limit: try again tomorrow
    check();
    const t = setInterval(check, 24 * 3600 * 1000);
    return () => {
      stop = true;
      clearInterval(t);
    };
  }, []);
  if (!rel) return null;
  return (
    <SidebarMenuItem className="group-data-[collapsible=icon]:hidden">
      <div className="flex items-start gap-2 rounded-lg border bg-card px-2.5 py-2 text-xs">
        <button className="flex-1 text-left" onClick={() => openUrl(rel.url)}>
          <span className="font-medium">Katip {rel.version} çıktı</span>
          <span className="block text-muted-foreground">İndirmek için tıkla</span>
        </button>
        <button
          aria-label="Bu sürümü gösterme"
          className="rounded p-0.5 text-muted-foreground hover:bg-muted hover:text-foreground"
          onClick={() => {
            localStorage.setItem(DISMISSED_UPDATE, rel.version);
            setRel(null);
          }}
        >
          <XIcon className="size-3.5" />
        </button>
      </div>
    </SidebarMenuItem>
  );
}

/** "Ses dosyası yükle": a recording made elsewhere becomes a meeting, processed like one made
 * here. Opens the picker that DropImport keeps mounted (one import flow, one progress view). */
function ImportButton() {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          aria-label="Ses dosyası yükle"
          onClick={() => document.getElementById("katip-import")?.click()}
          className="size-8 group-data-[collapsible=icon]:hidden"
          size="icon"
          variant="outline"
        >
          <UploadIcon />
        </Button>
      </TooltipTrigger>
      <TooltipContent>Ses dosyası yükle (telefon kaydı, Zoom kaydı…)</TooltipContent>
    </Tooltip>
  );
}

/** `waiting`: the recording has stopped and only its upload is left (it failed, or the page was
 * reloaded mid-recording): no clock, "Yükle" retries, "Sil" drops it. */
function RecordingCard(props: { elapsedStart: number; waiting?: boolean; onOpen: () => void; onStopped: (id: string) => void }) {
  const [elapsed, setElapsed] = useState(props.elapsedStart);
  const [levels, setLevels] = useState({ mic: 0, system: 0 });
  const [busy, setBusy] = useState(false);
  const [armed, setArmed] = useState(false);
  const [armedDiscard, setArmedDiscard] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [mics, setMics] = useState<Device[]>([]);

  useEffect(() => {
    setElapsed(props.elapsedStart);
    if (props.waiting) return;
    api.listMicrophones().then(setMics).catch(() => setMics([]));
    const started = Date.now() - props.elapsedStart;
    const t = setInterval(() => setElapsed(Date.now() - started), 500);
    const un = listen<{ mic: number; system: number }>("recording:levels", (e) => setLevels(e.payload));
    return () => {
      clearInterval(t);
      un.then((f) => f());
    };
  }, [props.elapsedStart, props.waiting]);

  async function stop() {
    // Short recordings are often accidental stops: ask for a second click instead of a dialog.
    if (!props.waiting && elapsed < 5 * 60 * 1000 && !armed) {
      setArmed(true);
      setTimeout(() => setArmed(false), 4000);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const id = await api.stopRecording();
      if (id) props.onStopped(id);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="flex flex-col gap-2 rounded-xl border bg-background p-2.5 group-data-[collapsible=icon]:hidden">
      <div className="flex items-center gap-2">
        <button onClick={props.onOpen} className="flex items-center gap-2 font-mono text-sm font-medium tabular-nums">
          <span className="relative flex size-2.5">
            {!props.waiting && (
              <span className="absolute inline-flex size-full animate-ping rounded-full bg-red-500 opacity-60 motion-reduce:animate-none" />
            )}
            <span className={cn("relative inline-flex size-2.5 rounded-full", props.waiting ? "bg-amber-500" : "bg-red-500")} />
          </span>
          {formatClock(elapsed)}
        </button>
        {props.waiting && (
          <Button
            size="sm"
            variant="ghost"
            className={cn("ml-auto", armedDiscard ? "text-destructive" : "text-muted-foreground")}
            disabled={busy}
            onClick={() => {
              // The only copy: a second tap, like Stop on short recordings.
              if (!armedDiscard) {
                setArmedDiscard(true);
                setTimeout(() => setArmedDiscard(false), 4000);
                return;
              }
              api.discardRecording();
            }}
          >
            {armedDiscard ? "Silinsin mi?" : "Sil"}
          </Button>
        )}
        <Button size="sm" variant={props.waiting ? "default" : "destructive"} className={props.waiting ? "" : "ml-auto"} disabled={busy} onClick={stop}>
          {props.waiting ? <UploadIcon /> : <SquareIcon className="fill-current" />}
          {props.waiting ? (busy ? "Yükleniyor…" : "Yükle") : armed ? "Emin misin?" : "Durdur"}
        </Button>
      </div>
      {props.waiting && !error && <p className="text-xs text-muted-foreground">Kayıt durdu ama sunucuya gitmedi; telefonda duruyor.</p>}
      {error && <p className="text-xs text-destructive">{error}</p>}
      {!props.waiting && <LevelMeter label="Mikrofon" value={levels.mic} />}
      {isTauri && <LevelMeter label="Bilgisayar" value={levels.system} />}
      {!props.waiting && mics.length > 1 && (
        <select
          className="h-7 rounded-md border border-input bg-transparent px-1.5 text-xs text-muted-foreground outline-none"
          defaultValue=""
          onChange={(e) => e.target.value && api.switchMicrophone(e.target.value)}
        >
          <option value="">Mikrofonu değiştir…</option>
          {mics.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name}
            </option>
          ))}
        </select>
      )}
    </div>
  );
}

export function LevelMeter({ label, value, className }: { label?: string; value: number; className?: string }) {
  const pct = Math.min(100, Math.sqrt(value) * 140);
  return (
    <div className={cn("flex items-center gap-2", className)}>
      {label && <span className="w-16 text-[11px] text-muted-foreground">{label}</span>}
      <div className="h-1 flex-1 overflow-hidden rounded-full bg-muted">
        <motion.div className="h-full rounded-full bg-foreground/70" animate={{ width: `${pct}%` }} transition={{ duration: 0.1, ease: "linear" }} />
      </div>
    </div>
  );
}

/** Own titlebar buttons: the native frame is off (decorations: false) so the top edge uses app colors. */
function WindowControls() {
  const win = getCurrentWindow();
  const btn = "grid h-8 w-10 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground [&>svg]:size-4";
  return (
    <div className="ml-auto flex items-center gap-0.5">
      <button type="button" aria-label="Küçült" className={btn} onClick={() => win.minimize()}>
        <MinusIcon />
      </button>
      <button type="button" aria-label="Büyüt" className={btn} onClick={() => win.toggleMaximize()}>
        <SquareIcon className="size-3.5!" />
      </button>
      <button type="button" aria-label="Kapat" className={cn(btn, "hover:bg-destructive hover:text-white")} onClick={() => win.close()}>
        <XIcon />
      </button>
    </div>
  );
}
