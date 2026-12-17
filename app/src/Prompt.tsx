import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { motion } from "framer-motion";
import { MicIcon } from "lucide-react";
import { api } from "@/api";
import { Button } from "@/components/ui/button";

/** "Meeting detected" toast (window label "prompt"), shown when a meeting app starts using the mic. */
export function Prompt() {
  const app = new URLSearchParams(location.search).get("app") ?? "Toplantı";
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    document.body.classList.add("floating");
  }, []);
  async function start() {
    try {
      await api.startRecording("online");
      await getCurrentWindow().close();
    } catch (e) {
      setError(String(e));
    }
  }
  return (
    <motion.div
      initial={{ opacity: 0, x: 12 }}
      animate={{ opacity: 1, x: 0 }}
      transition={{ type: "spring", stiffness: 420, damping: 32 }}
      data-tauri-drag-region
      className="flex h-screen items-center gap-3 rounded-2xl border bg-background px-3 text-foreground select-none"
    >
      <span className="grid size-8 shrink-0 place-items-center rounded-xl bg-muted">
        <MicIcon className="size-4" />
      </span>
      <div className="flex-1 text-sm leading-tight" data-tauri-drag-region>
        <strong className="font-medium">{app}</strong> mikrofonu kullanıyor
        {error && <div className="text-xs text-destructive">{error}</div>}
      </div>
      <Button size="sm" onClick={start}>
        Kaydet
      </Button>
      <Button size="sm" variant="ghost" onClick={() => getCurrentWindow().close()}>
        Yoksay
      </Button>
    </motion.div>
  );
}
