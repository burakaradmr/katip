import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "framer-motion";
import { SquareIcon } from "lucide-react";
import { api, formatClock } from "@/api";
import { Button } from "@/components/ui/button";
import { LevelMeter } from "./App";

/** Floating always-on-top recorder shown while recording (window label "pill"). */
export function Pill() {
  const [started, setStarted] = useState<number | null>(null);
  const [now, setNow] = useState(Date.now());
  const [levels, setLevels] = useState({ mic: 0, system: 0 });
  const [armed, setArmed] = useState(false);
  const [ended, setEnded] = useState(false);

  useEffect(() => {
    document.body.classList.add("floating");
    api.recordingState().then((s) => s && setStarted(Date.now() - s.elapsed_ms));
    const t = setInterval(() => setNow(Date.now()), 500);
    const un = listen<{ mic: number; system: number }>("recording:levels", (e) => setLevels(e.payload));
    const un2 = listen("recording:maybe-ended", () => setEnded(true));
    return () => {
      clearInterval(t);
      un.then((f) => f());
      un2.then((f) => f());
    };
  }, []);

  const elapsed = started ? now - started : 0;
  async function stop() {
    if (elapsed < 5 * 60 * 1000 && !armed && !ended) {
      setArmed(true);
      setTimeout(() => setArmed(false), 4000);
      return;
    }
    await api.stopRecording();
  }

  return (
    <motion.div
      initial={{ opacity: 0, y: -8, scale: 0.97 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      data-tauri-drag-region
      className="flex h-screen items-center gap-3 rounded-2xl border bg-background px-3 text-foreground select-none"
    >
      <button onClick={() => api.showMainWindow()} title="Katip'i aç" className="flex items-center gap-2 font-mono text-sm font-medium tabular-nums">
        <span className="relative flex size-2.5">
          <span className="absolute inline-flex size-full animate-ping rounded-full bg-red-500 opacity-60 motion-reduce:animate-none" />
          <span className="relative inline-flex size-2.5 rounded-full bg-red-500" />
        </span>
        {formatClock(elapsed)}
      </button>
      <AnimatePresence mode="wait" initial={false}>
        {ended ? (
          <motion.div key="ended" initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0 }} className="flex-1 text-xs leading-tight" data-tauri-drag-region>
            Toplantı bitti mi?{" "}
            <button className="text-muted-foreground underline underline-offset-2" onClick={() => setEnded(false)}>
              Devam
            </button>
          </motion.div>
        ) : (
          <motion.div key="levels" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} className="flex flex-1 flex-col gap-1" data-tauri-drag-region>
            <LevelMeter value={levels.mic} />
            <LevelMeter value={levels.system} />
          </motion.div>
        )}
      </AnimatePresence>
      <Button size="sm" variant="destructive" onClick={stop}>
        <SquareIcon className="fill-current" />
        {armed ? "Emin misin?" : "Durdur"}
      </Button>
    </motion.div>
  );
}
