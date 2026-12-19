import { useId, useRef, useState } from "react";
import { UserIcon } from "lucide-react";
import { Badge } from "@/components/ui/badge";

/** Who a task is for: the name to change, or "Kişi" on hover. Enter saves, empty clears, Esc leaves it. */
export function Assignee(props: { name: string | null; people: string[]; onChange: (name: string | null) => void }) {
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState("");
  const cancelled = useRef(false);
  const list = useId();
  const open = () => {
    cancelled.current = false;
    setDraft(props.name ?? "");
    setEditing(true);
  };
  if (editing)
    return (
      <>
        <input
          autoFocus
          list={list}
          aria-label="Görev kimin"
          placeholder="Kime?"
          className="h-6 w-32 rounded-md border bg-transparent px-2 text-xs outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") (cancelled.current = true), e.currentTarget.blur();
          }}
          onBlur={() => {
            setEditing(false);
            const v = draft.trim();
            if (!cancelled.current && v !== (props.name ?? "")) props.onChange(v || null);
          }}
        />
        <datalist id={list}>
          {props.people.map((p) => (
            <option key={p} value={p} />
          ))}
        </datalist>
      </>
    );
  return props.name ? (
    <button onClick={open} title="Kime olduğunu değiştir">
      <Badge variant="outline">{props.name}</Badge>
    </button>
  ) : (
    <button
      onClick={open}
      className="flex items-center gap-1 text-xs text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100 pointer-coarse:opacity-60"
    >
      <UserIcon className="size-3" /> Kişi
    </button>
  );
}
