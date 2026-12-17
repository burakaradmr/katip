// Small shared pieces for the app screens, in the dashboard template's style.
import { AnimatePresence, motion, type HTMLMotionProps } from "framer-motion";
import type { ReactNode } from "react";
import { XIcon } from "lucide-react";
import { cn } from "@/lib/utils";
import { Badge } from "@/components/ui/badge";
import type { MeetingStatus } from "@/api";

export const SPRING = { type: "spring" as const, stiffness: 420, damping: 32, mass: 0.7 };

/** Fades and lifts children in; `delay` staggers siblings. */
export function FadeIn({ delay = 0, className, ...props }: HTMLMotionProps<"div"> & { delay?: number }) {
  return (
    <motion.div
      initial={{ opacity: 0, y: 8 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ ...SPRING, delay }}
      className={className}
      {...props}
    />
  );
}

export function PageTitle({ title, description, actions }: { title: string; description?: string; actions?: ReactNode }) {
  return (
    <div className="flex flex-wrap items-end justify-between gap-3">
      <div>
        <h1 className="font-heading text-xl font-semibold tracking-tight">{title}</h1>
        {description && <p className="mt-0.5 text-sm text-muted-foreground">{description}</p>}
      </div>
      {actions && <div className="flex items-center gap-2">{actions}</div>}
    </div>
  );
}

const STATUS: Record<MeetingStatus, { label: string; variant: "secondary" | "outline" | "destructive"; dot: string }> = {
  recording: { label: "Kaydediliyor", variant: "destructive", dot: "bg-red-500 animate-pulse" },
  queued: { label: "Sırada", variant: "outline", dot: "bg-amber-400" },
  processing: { label: "İşleniyor", variant: "outline", dot: "bg-amber-400 animate-pulse" },
  ready: { label: "Hazır", variant: "secondary", dot: "bg-emerald-500" },
  failed: { label: "Hata", variant: "destructive", dot: "bg-red-500" },
};

export function StatusDot({ status, className }: { status: MeetingStatus; className?: string }) {
  return <span className={cn("inline-block size-1.5 shrink-0 rounded-full", STATUS[status].dot, className)} />;
}

export function StatusBadge({ status }: { status: MeetingStatus }) {
  const s = STATUS[status];
  return (
    <Badge variant={s.variant} className="gap-1.5">
      <StatusDot status={status} />
      {s.label}
    </Badge>
  );
}

/** Label + control stacked, for settings-style forms. */
export function Field({ label, hint, children, className }: { label: string; hint?: string; children: ReactNode; className?: string }) {
  return (
    <label className={cn("flex flex-col gap-1.5 text-sm", className)}>
      <span className="font-medium">{label}</span>
      {children}
      {hint && <span className="text-xs text-muted-foreground">{hint}</span>}
    </label>
  );
}

export const SELECT =
  "h-8 w-full rounded-lg border border-input bg-transparent px-2.5 text-sm outline-none transition-colors focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30";

export function Toggle({ checked, onChange, label, disabled }: { checked: boolean; onChange: (v: boolean) => void; label: ReactNode; disabled?: boolean }) {
  return (
    <label className={cn("flex cursor-pointer items-start gap-3 text-sm", disabled && "cursor-not-allowed opacity-50")}>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        disabled={disabled}
        onClick={() => onChange(!checked)}
        className={cn(
          "relative mt-0.5 h-5 w-9 shrink-0 rounded-full transition-colors outline-none focus-visible:ring-3 focus-visible:ring-ring/50",
          checked ? "bg-primary" : "bg-input dark:bg-input/60",
        )}
      >
        <motion.span
          layout
          transition={SPRING}
          className={cn("absolute top-0.5 size-4 rounded-full bg-background shadow-sm", checked ? "right-0.5" : "left-0.5")}
        />
      </button>
      <span className="leading-snug">{label}</span>
    </label>
  );
}

/** Error/info message that slides in at the bottom right. */
export function Toast({ message, onClose }: { message: string | null; onClose: () => void }) {
  return (
    <div className="pointer-events-none fixed right-4 bottom-4 z-50 flex max-w-sm flex-col">
      <AnimatePresence>
        {message && (
          <motion.div
            initial={{ opacity: 0, y: 12, scale: 0.97 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 12, scale: 0.97 }}
            transition={SPRING}
            role="alert"
            className="pointer-events-auto flex items-start gap-3 rounded-xl border bg-popover p-3 text-sm text-popover-foreground shadow-lg"
          >
            <span className="mt-1 size-2 shrink-0 rounded-full bg-destructive" />
            <span className="flex-1 break-words">{message}</span>
            <button onClick={onClose} aria-label="Kapat" className="text-muted-foreground hover:text-foreground">
              <XIcon className="size-4" />
            </button>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}

export function EmptyState({ icon, title, children }: { icon: ReactNode; title: string; children?: ReactNode }) {
  return (
    <FadeIn className="flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed px-6 py-12 text-center">
      <span className="grid size-10 place-items-center rounded-xl bg-muted text-muted-foreground [&>svg]:size-5">{icon}</span>
      <p className="font-medium">{title}</p>
      {children && <div className="max-w-sm text-sm text-muted-foreground">{children}</div>}
    </FadeIn>
  );
}
