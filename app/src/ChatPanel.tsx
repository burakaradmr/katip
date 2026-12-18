import { useEffect, useMemo, useRef, useState } from "react";
import { HistoryIcon } from "lucide-react";
import { api, ChatRow, formatDate } from "@/api";
import { renderMarkdown } from "@/markdown";
import { cn } from "@/lib/utils";
import { ChatComposer, type ChatMention, type ChatMessage, type ChatModel } from "@/components/ui/chat-composer";
import { SELECT } from "@/components/app-ui";

const EFFORT: Record<ChatModel, "low" | "medium" | "high"> = { Swift: "low", Balanced: "medium", Deep: "high" };

const SUGGESTIONS_MEETING = ["Kim neyi üstlendi?", "Alınan kararlar neler?", "Takip e-postası taslağı yaz"];
const SUGGESTIONS_ALL = ["Bu hafta hangi kararları aldık?", "Açık kalan görevler neler?", "Bütçe en son ne konuşuldu?"];

/** Ask AI. With `meetingId` it answers about that meeting; without, across all meetings. */
export const WEEK_QUESTION = "Bu hafta hangi toplantıları yaptık? Alınan kararları, açık görevleri ve yaklaşan son tarihleri özetle.";

/** `onCite` opens the meeting a cited link points to, at the cited time (ms) when there is one. */
export function ChatPanel(props: { meetingId: string | null; draft?: string; onCite?: (meetingId: string, at?: number) => void }) {
  const [draft, setDraft] = useState<{ text: string } | undefined>(props.draft ? { text: props.draft } : undefined);
  const [chats, setChats] = useState<ChatRow[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [history, setHistory] = useState<ChatMessage[] | null>([]);
  const [people, setPeople] = useState<string[]>([]);
  /** Chat the composer is writing into; set after the first answer of a new chat. */
  const liveChat = useRef<string | null>(null);

  useEffect(() => {
    api.listChats(props.meetingId).then(setChats);
    api.listPeople().then(setPeople);
  }, [props.meetingId]);

  useEffect(() => {
    liveChat.current = selected;
    if (!selected) return setHistory([]);
    setHistory(null);
    let stale = false; // a slow answer for the chat picked before must not show under this one
    api.getChat(selected).then(
      (msgs) => !stale && setHistory(msgs.map((m, i) => ({ id: `${selected}-${i}`, role: m.role, text: m.text }))),
      () => !stale && setHistory([]),
    );
    return () => {
      stale = true;
    };
  }, [selected]);

  const mentions: ChatMention[] = useMemo(
    () => people.map((p) => ({ name: p, handle: p.toLocaleLowerCase("tr").replace(/\s+/g, "_"), avatar: "" })),
    [people],
  );

  async function send(text: string, model: ChatModel): Promise<string> {
    const id = await api.chatSend(liveChat.current, props.meetingId, text, EFFORT[model]);
    liveChat.current = id;
    api.listChats(props.meetingId).then(setChats);
    const msgs = await api.getChat(id);
    return msgs[msgs.length - 1]?.text ?? "";
  }

  const suggestions = props.meetingId ? SUGGESTIONS_MEETING : SUGGESTIONS_ALL;

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <HistoryIcon className="size-4 text-muted-foreground" />
        <select className={cn(SELECT, "w-auto max-w-full")} value={selected ?? ""} onChange={(e) => setSelected(e.target.value || null)}>
          <option value="">Yeni sohbet</option>
          {chats.map((c) => (
            <option key={c.id} value={c.id}>
              {c.title} · {formatDate(c.updated_at)}
            </option>
          ))}
        </select>
      </div>

      {history && !history.length && (
        <div className="flex flex-wrap gap-1.5">
          {suggestions.map((q) => (
            <button key={q} className="rounded-full border px-2.5 py-1 text-xs text-muted-foreground transition-colors hover:bg-muted hover:text-foreground" onClick={() => setDraft({ text: q })}>
              {q}
            </button>
          ))}
        </div>
      )}
      {history && (
        <ChatComposer
          key={selected ?? "new"}
          title={props.meetingId ? "Bu toplantıya sor" : "Toplantılarına sor"}
          messages={
            history.length
              ? history
              : [
                  {
                    id: "hint",
                    role: "assistant",
                    text: `${props.meetingId ? "Bu toplantı" : "Tüm toplantıların"} hakkında sor; yukarıdaki örneklerden birine dokunabilirsin.`,
                    stopped: true,
                  },
                ]
          }
          attachments={[]}
          mentions={mentions}
          allowAttachments={false}
          placeholder={mentions.length ? "Bir şey sor, @ ile birini an…" : "Bir şey sor…"}
          onSend={({ text, model }) => send(text, model)}
          renderAssistant={(t) => (
            <div
              className="prose"
              onClick={(e) => {
                const a = (e.target as HTMLElement).closest<HTMLAnchorElement>("a.cite");
                if (!a) return;
                e.preventDefault();
                props.onCite?.(a.dataset.meeting!, a.dataset.at ? Number(a.dataset.at) : undefined);
              }}
              dangerouslySetInnerHTML={{ __html: renderMarkdown(t, { cites: true }) }}
            />
          )}
          draft={draft}
          className="max-w-none"
          threadClassName="h-[min(56vh,560px)]"
        />
      )}
    </div>
  );
}
