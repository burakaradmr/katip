import { useRef } from "react";
import { CalendarIcon } from "lucide-react";
import { cn } from "@/lib/utils";
import { daysUntil, dueLabel, localDate } from "@/lib/text";

export { daysUntil, dueLabel };

/** A task's deadline: shown as "Bugün", "Cuma", "Gecikti · 15 Ara"; a click opens the date picker. */
export function DueDate(props: { due: string | null; done: boolean; onChange: (due: string | null) => void }) {
  const input = useRef<HTMLInputElement>(null);
  const late = !!props.due && !props.done && daysUntil(props.due) < 0;
  const soon = !!props.due && !props.done && daysUntil(props.due) <= 1;
  return (
    <span className="relative flex items-center">
      <button
        type="button"
        title={props.due ? "Son tarihi değiştir" : "Son tarih ekle"}
        onClick={() => input.current?.showPicker?.()}
        className={cn(
          "flex items-center gap-1 rounded-md px-1.5 py-0.5 text-xs whitespace-nowrap transition-colors hover:bg-muted [&_svg]:size-3.5",
          props.due ? "text-muted-foreground" : "text-muted-foreground opacity-0 group-hover:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-60",
          soon && "text-foreground",
          late && "text-destructive",
          props.done && "line-through",
        )}
      >
        <CalendarIcon />
        {props.due && dueLabel(props.due)}
      </button>
      <input
        ref={input}
        type="date"
        tabIndex={-1}
        aria-hidden
        className="pointer-events-none absolute inset-0 opacity-0"
        value={props.due ?? ""}
        min={localDate(new Date(Date.now() - 365 * 86_400_000))}
        onChange={(e) => props.onChange(e.target.value || null)}
      />
    </span>
  );
}
