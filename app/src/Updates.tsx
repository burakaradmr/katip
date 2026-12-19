import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";
import { AnimatePresence, motion } from "framer-motion";
import { LoaderIcon, RefreshCwIcon } from "lucide-react";
import changelog from "../CHANGELOG.md?raw";
import { isTauri } from "@/bridge";
import { renderMarkdown } from "@/markdown";
import { parseChangelog, whatsNew, type Notes } from "@/lib/update";
import { Button } from "@/components/ui/button";
import { SidebarMenuItem } from "@/components/ui/sidebar";
import { SPRING } from "@/components/app-ui";

const SEEN = "katip.seenVersion";
// Read before anything signs in: someone signing up on the site has nothing new to be told.
// The desktop app has no sign-in to go by, so it always counts as returning.
const START_SEEN = localStorage.getItem(SEEN);
const RETURNING = START_SEEN !== null || isTauri || localStorage.getItem("katip.account") !== null;

/** "Yenilikler": once per new version, what changed since the version last seen here. */
export function WhatsNew() {
  const [notes, setNotes] = useState<Notes[]>(() => (RETURNING ? whatsNew(parseChangelog(changelog), START_SEEN, __APP_VERSION__) : []));
  useEffect(() => {
    if (!notes.length) localStorage.setItem(SEEN, __APP_VERSION__);
  }, [notes]);
  return <NotesDialog notes={notes} title={`Katip ${__APP_VERSION__} yenilikleri`} onClose={() => setNotes([])} />;
}

function NotesDialog({ notes, title, onClose }: { notes: Notes[]; title: string; onClose: () => void }) {
  const open = notes.length > 0;
  useEffect(() => {
    if (!open) return;
    const key = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [open, onClose]);
  // A portal: the sidebar's own layout must not clip or move the overlay.
  return createPortal(
    <AnimatePresence>
      {open && (
        <motion.div
          className="fixed inset-0 z-50 grid place-items-center bg-background/70 p-4 backdrop-blur-sm"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          onClick={onClose}
        >
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-label={title}
            initial={{ opacity: 0, y: 12, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 8 }}
            transition={SPRING}
            onClick={(e) => e.stopPropagation()}
            className="flex max-h-[80vh] w-full max-w-lg flex-col rounded-2xl border bg-card text-card-foreground shadow-xl"
          >
            <h2 className="border-b px-5 py-4 font-semibold">{title}</h2>
            <div className="min-h-0 overflow-y-auto px-5 py-4">
              {notes.map((n) => (
                <section key={n.version} className="mb-4 last:mb-0">
                  {notes.length > 1 && <h3 className="mb-1 text-sm font-medium text-muted-foreground">{n.version}</h3>}
                  <article className="prose text-sm" dangerouslySetInnerHTML={{ __html: renderMarkdown(n.md) }} />
                </section>
              ))}
            </div>
            <div className="flex justify-end border-t px-5 py-3">
              <Button autoFocus onClick={onClose}>
                Tamam
              </Button>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>,
    document.body,
  );
}

/** Desktop: a newer release is downloaded in the background (checked at start and every 6
 * hours); then one click installs it and restarts. Never while recording. */
export function UpdateNote({ recording }: { recording: boolean }) {
  const [ready, setReady] = useState<Update | null>(null);
  const [state, setState] = useState<"idle" | "installing" | "failed">("idle");
  const [showNotes, setShowNotes] = useState(false);
  const busy = useRef(false);
  useEffect(() => {
    const run = async () => {
      if (busy.current) return; // one check or download at a time
      busy.current = true;
      try {
        const u = await check();
        if (u) {
          await u.download(); // the signature is checked here
          return setReady(u); // stays busy: nothing more to look for
        }
      } catch {
        // offline or GitHub unreachable: try again at the next check
      }
      busy.current = false;
    };
    run();
    const t = setInterval(run, 6 * 3600 * 1000);
    return () => clearInterval(t);
  }, []);
  if (!ready) return null;
  const install = async () => {
    setState("installing");
    try {
      await ready.install(); // Windows: the installer closes Katip and opens the new one
      await relaunch();
    } catch {
      setState("failed");
    }
  };
  return (
    <SidebarMenuItem className="group-data-[collapsible=icon]:hidden">
      <div className="flex flex-col gap-2 rounded-lg border bg-card px-2.5 py-2 text-xs">
        <div>
          <span className="font-medium">Katip {ready.version} hazır</span>
          <span className="block text-muted-foreground">
            {state === "failed" ? "Kurulamadı; yeniden dene." : recording ? "Kayıt bitince yeniden başlat." : "Yeniden başlatınca kurulur."}
          </span>
        </div>
        <div className="flex gap-1.5">
          <Button size="sm" className="h-7 flex-1 text-xs" disabled={recording || state === "installing"} onClick={install}>
            {state === "installing" ? <LoaderIcon className="animate-spin" /> : <RefreshCwIcon />} Yeniden başlat
          </Button>
          {ready.body && (
            <Button size="sm" variant="outline" className="h-7 text-xs" onClick={() => setShowNotes(true)}>
              Neler yeni
            </Button>
          )}
        </div>
      </div>
      <NotesDialog
        notes={showNotes && ready.body ? [{ version: ready.version, md: ready.body }] : []}
        title={`Katip ${ready.version} yenilikleri`}
        onClose={() => setShowNotes(false)}
      />
    </SidebarMenuItem>
  );
}
