"use client";

import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import {
  ArrowUp,
  AtSign,
  Check,
  ChevronDown,
  FileText,
  Image as ImageIcon,
  Paperclip,
  Smile,
  Square,
  X,
} from "lucide-react";
import { cn } from "@/lib/utils";

export type ChatModel = "Swift" | "Balanced" | "Deep";

export interface ChatAttachment {
  id: string;
  name: string;
  size: number;
}

export interface ChatMessage {
  id: string;
  role: "user" | "assistant";
  text: string;
  attachments?: ChatAttachment[];
  stopped?: boolean;
}

export interface ChatMention {
  name: string;
  handle: string;
  /** Image URL; empty shows the name's initial instead. */
  avatar: string;
}

export interface ChatComposerProps {
  messages?: ChatMessage[];
  attachments?: ChatAttachment[];
  mentions?: ChatMention[];
  model?: ChatModel;
  maxLength?: number;
  placeholder?: string;
  title?: string;
  /** Show the paperclip (attachments). */
  allowAttachments?: boolean;
  showModelPicker?: boolean;
  /**
   * Called when a message is sent. Return a promise of the reply text to show a real answer;
   * return nothing to fall back to the built-in demo replies.
   */
  onSend?: (message: { text: string; attachments: ChatAttachment[]; model: ChatModel }) => Promise<string> | void;
  /** Renders an assistant reply (e.g. Markdown). Defaults to plain text with @mention highlighting. */
  renderAssistant?: (text: string) => React.ReactNode;
  /** Text put into the input (not sent); a new object puts it there again. */
  draft?: { text: string };
  className?: string;
  threadClassName?: string;
}

const MODELS: { value: ChatModel; label: string; description: string; level: 1 | 2 | 3 }[] = [
  { value: "Swift", label: "Hızlı", description: "Kısa sorular için en hızlı yanıt", level: 1 },
  { value: "Balanced", label: "Dengeli", description: "İyi kalite, iyi hız", level: 2 },
  { value: "Deep", label: "Derin", description: "Zor sorularda daha uzun düşünür", level: 3 },
];

function LevelBars({ level, className }: { level: 1 | 2 | 3; className?: string }) {
  return (
    <span aria-hidden className={cn("flex h-3 items-end gap-[2px]", className)}>
      {[1, 2, 3].map((i) => (
        <span
          key={i}
          className={cn(
            "w-[3px] rounded-full",
            i === 1 ? "h-1.5" : i === 2 ? "h-2.5" : "h-3",
            i <= level ? "bg-zinc-800 dark:bg-zinc-100" : "bg-zinc-300 dark:bg-zinc-600",
          )}
        />
      ))}
    </span>
  );
}

const EMOJIS = ["👍", "🎉", "🙏", "🔥", "✨", "👀", "🚀", "💡"];

const DEFAULT_MENTIONS: ChatMention[] = [
  { name: "Maya Chen", handle: "maya", avatar: "https://cdn.21st.dev/assets/mirror/19/198d85287fcb883a1bb9f1c885d0c1d764781ea2e3cd33d318cb459a85374c7b.jpg" },
  { name: "Leo Fischer", handle: "leo", avatar: "https://cdn.21st.dev/assets/mirror/0f/0f13af308f416a759fba7631d1b0f5250d783edd99e9aa0e3e9374841e5206d8.jpg" },
  { name: "Priya Nair", handle: "priya", avatar: "https://cdn.21st.dev/assets/mirror/44/44d7b692dce7679d125396bf6eb4f0ed528dc8b834e73f163115941d1c3218ef.jpg" },
];

const DEFAULT_MESSAGES: ChatMessage[] = [
  { id: "u1", role: "user", text: "Can you summarize the Q3 roadmap for the design review?" },
  {
    id: "a1",
    role: "assistant",
    text: "Sure — three themes: a faster onboarding flow, the new billing dashboard, and design-token cleanup ahead of the mobile launch.",
  },
];

const DEFAULT_ATTACHMENTS: ChatAttachment[] = [{ id: "att-1", name: "q3-roadmap.pdf", size: 1_840_000 }];

const REPLIES: Record<ChatModel, string[]> = {
  Swift: ["Done. Short version: ship onboarding first, billing second.", "Got it — I'll keep it brief and send a recap in the thread."],
  Balanced: [
    "Here's a draft: onboarding cuts setup from 6 steps to 3, billing adds usage charts, and tokens unlock dark mode on mobile.",
    "Good call. I'd lead with the onboarding metrics, then walk through billing screens and close with the token timeline.",
  ],
  Deep: [
    "Looking at dependencies, the token cleanup should land before billing — both screens reuse the new color scale, so doing it first avoids a second QA pass.",
    "I compared the three tracks: onboarding has the highest impact on activation, billing has the most risk, and tokens are the cheapest to parallelize.",
  ],
};

const formatSize = (b: number) => (b < 1024 * 1024 ? `${Math.max(1, Math.round(b / 1024))} KB` : `${(b / (1024 * 1024)).toFixed(1)} MB`);
const isImage = (n: string) => /\.(png|jpe?g|gif|webp|svg|avif|heic)$/i.test(n);

let idCounter = 0;
const nid = (p: string) => `${p}-${Date.now().toString(36)}-${idCounter++}`;

function usePopover() {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => {
      if (!ref.current?.contains(e.target as Node)) setOpen(false);
    };
    const key = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("mousedown", down);
    document.addEventListener("keydown", key);
    return () => {
      document.removeEventListener("mousedown", down);
      document.removeEventListener("keydown", key);
    };
  }, [open]);
  return { open, setOpen, ref };
}

const popoverMotion = {
  initial: { opacity: 0, y: 6, scale: 0.97 },
  animate: { opacity: 1, y: 0, scale: 1 },
  exit: { opacity: 0, y: 6, scale: 0.97 },
  transition: { duration: 0.15 },
};

const POPOVER =
  "absolute bottom-full z-30 mb-2 rounded-xl border border-zinc-200 bg-white p-1 shadow-lg shadow-zinc-200/50 dark:border-zinc-800 dark:bg-zinc-900 dark:shadow-black/40";

const TOOL_BTN =
  "grid h-8 w-8 place-items-center rounded-lg text-zinc-500 transition-colors hover:bg-zinc-100 hover:text-zinc-800 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-400/60 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-200";

function MentionAvatar({ m }: { m: ChatMention }) {
  if (m.avatar) return <img src={m.avatar} alt="" className="h-6 w-6 rounded-full object-cover" />;
  return (
    <span className="grid h-6 w-6 place-items-center rounded-full bg-zinc-200 text-[11px] font-semibold text-zinc-700 dark:bg-zinc-700 dark:text-zinc-100">
      {m.name.slice(0, 1).toLocaleUpperCase("tr")}
    </span>
  );
}

const highlightMentions = (text: string, user: boolean) =>
  text.split(/(@[\p{L}\p{N}_]+)/gu).map((part, i) =>
    /^@[\p{L}\p{N}_]+$/u.test(part) ? (
      <span key={i} className={cn("font-medium", user ? "text-sky-300 dark:text-sky-600" : "text-sky-600 dark:text-sky-400")}>
        {part}
      </span>
    ) : (
      part
    ),
  );

export function ChatComposer({
  messages: initialMessages = DEFAULT_MESSAGES,
  attachments: initialAttachments = DEFAULT_ATTACHMENTS,
  mentions = DEFAULT_MENTIONS,
  model: initialModel = "Balanced",
  maxLength = 2000,
  placeholder = "Bir şey sor, @ ile birini an…",
  title = "Asistan",
  allowAttachments = true,
  showModelPicker = true,
  onSend,
  renderAssistant,
  draft,
  className,
  threadClassName,
}: ChatComposerProps) {
  const [messages, setMessages] = useState<ChatMessage[]>(initialMessages);
  const [attachments, setAttachments] = useState<ChatAttachment[]>(initialAttachments);
  const [text, setText] = useState("");
  const [caret, setCaret] = useState(0);
  const [model, setModel] = useState<ChatModel>(initialModel);
  const [sending, setSending] = useState(false);
  const [mentionIndex, setMentionIndex] = useState(0);
  const [mentionDismissed, setMentionDismissed] = useState(false);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  useEffect(() => {
    if (!draft) return;
    setText(draft.text);
    setCaret(draft.text.length);
    requestAnimationFrame(() => {
      textareaRef.current?.focus();
      textareaRef.current?.setSelectionRange(draft.text.length, draft.text.length);
    });
  }, [draft]);
  const fileRef = useRef<HTMLInputElement>(null);
  const threadRef = useRef<HTMLDivElement>(null);
  const replyTimer = useRef<number | undefined>(undefined);
  const replyCount = useRef(0);
  /** Incremented on stop, so a reply that arrives after "stop" is dropped. */
  const turn = useRef(0);
  const emoji = usePopover();
  const modelPop = usePopover();
  const uid = useId();

  useEffect(() => () => window.clearTimeout(replyTimer.current), []);

  useLayoutEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "0px";
    el.style.height = `${Math.min(el.scrollHeight, 120)}px`;
  }, [text]);

  useEffect(() => {
    const el = threadRef.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
  }, [messages, sending]);

  const before = text.slice(0, caret);
  const mentionMatch = /(^|\s)@([\p{L}\p{N}_]*)$/u.exec(before);
  const mentionQuery = mentionMatch ? mentionMatch[2].toLocaleLowerCase("tr") : null;
  const mentionOptions =
    mentionQuery !== null
      ? mentions.filter((m) => m.handle.startsWith(mentionQuery) || m.name.toLocaleLowerCase("tr").includes(mentionQuery))
      : [];
  const mentionOpen = mentionQuery !== null && !mentionDismissed && mentionOptions.length > 0;
  const activeMention = Math.min(mentionIndex, Math.max(0, mentionOptions.length - 1));

  const insertAt = (insert: string, replaceFrom = caret) => {
    const next = (text.slice(0, replaceFrom) + insert + text.slice(caret)).slice(0, maxLength);
    const pos = Math.min(replaceFrom + insert.length, next.length);
    setText(next);
    setCaret(pos);
    requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      el.setSelectionRange(pos, pos);
    });
  };

  const pickMention = (m: ChatMention) => {
    const start = caret - (mentionQuery?.length ?? 0) - 1;
    insertAt(`@${m.handle} `, start);
    setMentionIndex(0);
  };

  const send = () => {
    const body = text.trim();
    if ((!body && !attachments.length) || sending) return;
    const sent = attachments;
    setMessages((prev) => [...prev, { id: nid("u"), role: "user", text: body, attachments: sent }]);
    const reply = onSend?.({ text: body, attachments: sent, model });
    setText("");
    setCaret(0);
    setAttachments([]);
    setSending(true);
    const myTurn = ++turn.current;
    if (reply) {
      reply
        .then((r) => r, (e) => `⚠ ${e}`)
        .then((r) => {
          if (turn.current !== myTurn) return;
          setMessages((prev) => [...prev, { id: nid("a"), role: "assistant", text: r }]);
          setSending(false);
        });
      return;
    }
    const delay = model === "Swift" ? 900 : model === "Balanced" ? 1600 : 2600;
    replyTimer.current = window.setTimeout(() => {
      const pool = REPLIES[model];
      const reply = pool[replyCount.current++ % pool.length];
      setMessages((prev) => [...prev, { id: nid("a"), role: "assistant", text: reply }]);
      setSending(false);
    }, delay);
  };

  const stop = () => {
    window.clearTimeout(replyTimer.current);
    turn.current++;
    setSending(false);
    setMessages((prev) => [...prev, { id: nid("a"), role: "assistant", text: "Yanıt durduruldu.", stopped: true }]);
    textareaRef.current?.focus();
  };

  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (mentionOpen) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        const d = e.key === "ArrowDown" ? 1 : -1;
        setMentionIndex((activeMention + d + mentionOptions.length) % mentionOptions.length);
        return;
      }
      if (e.key === "Enter" || e.key === "Tab") {
        e.preventDefault();
        pickMention(mentionOptions[activeMention]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        setMentionDismissed(true);
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey && !e.nativeEvent.isComposing) {
      e.preventDefault();
      send();
    }
  };

  const currentModel = MODELS.find((m) => m.value === model) ?? MODELS[1];
  const canSend = (text.trim().length > 0 || attachments.length > 0) && !sending;
  const nearLimit = text.length > maxLength * 0.9;

  return (
    <div
      className={cn(
        "flex w-full max-w-sm flex-col rounded-3xl border border-zinc-200/80 bg-white p-4 shadow-[0_1px_2px_rgba(0,0,0,0.04),0_12px_32px_-12px_rgba(0,0,0,0.12)]",
        "dark:border-zinc-800 dark:bg-zinc-900 dark:shadow-black/40",
        className,
      )}
    >
      <div className="flex items-center justify-between px-1">
        <div className="flex items-center gap-2">
          <img src="/katip.svg" alt="" className="h-7 w-7" />
          <span className="text-sm font-semibold tracking-tight text-zinc-900 dark:text-zinc-50">{title}</span>
        </div>
        <span className="flex items-center gap-1.5 text-[11px] text-zinc-400 dark:text-zinc-500">
          <span className={cn("h-1.5 w-1.5 rounded-full", sending ? "animate-pulse bg-amber-400" : "bg-emerald-400")} />
          {sending ? "Düşünüyor" : "Hazır"}
        </span>
      </div>

      <div
        ref={threadRef}
        role="log"
        aria-live="polite"
        aria-label="Sohbet"
        className={cn("mt-3 h-[172px] space-y-2 overflow-y-auto px-1 [scrollbar-width:thin]", threadClassName)}
      >
        <AnimatePresence initial={false}>
          {messages.map((m) => (
            <motion.div
              key={m.id}
              initial={{ opacity: 0, y: 8, scale: 0.98 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              transition={{ type: "spring", stiffness: 420, damping: 32 }}
              className={cn("flex flex-col", m.role === "user" ? "items-end" : "items-start")}
            >
              {m.attachments && m.attachments.length > 0 && (
                <div className="mb-1 flex flex-wrap justify-end gap-1">
                  {m.attachments.map((a) => (
                    <span
                      key={a.id}
                      className="flex items-center gap-1 rounded-lg border border-zinc-200 bg-white px-1.5 py-0.5 text-[11px] text-zinc-500 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-400"
                    >
                      <FileText className="h-3 w-3" />
                      {a.name}
                    </span>
                  ))}
                </div>
              )}
              {m.text && (
                <div
                  className={cn(
                    "max-w-[85%] break-words rounded-2xl px-3 py-2 text-[13px] leading-relaxed",
                    m.role === "user"
                      ? "whitespace-pre-wrap rounded-br-md bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
                      : m.stopped
                        ? "rounded-bl-md border border-dashed border-zinc-200 text-zinc-400 dark:border-zinc-700 dark:text-zinc-500"
                        : "rounded-bl-md bg-zinc-100 text-zinc-700 dark:bg-zinc-800 dark:text-zinc-200",
                  )}
                >
                  {m.role === "assistant" && renderAssistant && !m.stopped
                    ? renderAssistant(m.text)
                    : highlightMentions(m.text, m.role === "user")}
                </div>
              )}
            </motion.div>
          ))}
          {sending && (
            <motion.div
              key="typing"
              initial={{ opacity: 0, y: 8 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, transition: { duration: 0.1 } }}
              className="flex items-start"
            >
              <span className="flex items-center gap-1 rounded-2xl rounded-bl-md bg-zinc-100 px-3 py-2.5 dark:bg-zinc-800" aria-label="Asistan yazıyor">
                {[0, 1, 2].map((i) => (
                  <motion.span
                    key={i}
                    className="h-1.5 w-1.5 rounded-full bg-zinc-400 dark:bg-zinc-500"
                    animate={{ y: [0, -3, 0], opacity: [0.5, 1, 0.5] }}
                    transition={{ duration: 0.9, repeat: Infinity, delay: i * 0.15, ease: "easeInOut" }}
                  />
                ))}
              </span>
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      <div
        className={cn(
          "relative mt-3 rounded-2xl border bg-zinc-50/70 transition-colors",
          "focus-within:border-zinc-300 focus-within:bg-white focus-within:ring-4 focus-within:ring-zinc-900/[0.04]",
          "dark:bg-zinc-800/40 dark:focus-within:border-zinc-600 dark:focus-within:bg-zinc-900 dark:focus-within:ring-white/[0.04]",
          "border-zinc-200 dark:border-zinc-700",
        )}
      >
        <AnimatePresence>
          {mentionOpen && (
            <motion.ul
              {...popoverMotion}
              id={`${uid}-mentions`}
              role="listbox"
              aria-label="Birini an"
              className={cn(POPOVER, "left-2 w-56")}
            >
              {mentionOptions.map((m, i) => (
                <li key={m.handle} role="option" aria-selected={i === activeMention}>
                  <button
                    type="button"
                    tabIndex={-1}
                    onMouseDown={(e) => e.preventDefault()}
                    onMouseEnter={() => setMentionIndex(i)}
                    onClick={() => pickMention(m)}
                    className={cn(
                      "flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left transition-colors",
                      i === activeMention ? "bg-zinc-100 dark:bg-zinc-800" : "hover:bg-zinc-50 dark:hover:bg-zinc-800/60",
                    )}
                  >
                    <MentionAvatar m={m} />
                    <span className="flex-1 text-xs font-medium text-zinc-800 dark:text-zinc-100">{m.name}</span>
                    <span className="text-[11px] text-zinc-400 dark:text-zinc-500">@{m.handle}</span>
                  </button>
                </li>
              ))}
            </motion.ul>
          )}
        </AnimatePresence>

        <AnimatePresence initial={false}>
          {attachments.length > 0 && (
            <motion.div
              initial={{ height: 0, opacity: 0 }}
              animate={{ height: "auto", opacity: 1 }}
              exit={{ height: 0, opacity: 0 }}
              className="overflow-hidden"
            >
              <div className="flex flex-wrap gap-1.5 px-2.5 pt-2.5">
                <AnimatePresence initial={false}>
                  {attachments.map((a) => {
                    const Icon = isImage(a.name) ? ImageIcon : FileText;
                    return (
                      <motion.span
                        key={a.id}
                        layout
                        initial={{ opacity: 0, scale: 0.85 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 0.85, transition: { duration: 0.12 } }}
                        className="flex h-8 items-center gap-2 rounded-xl border border-zinc-200 bg-white pl-1 pr-1 text-xs dark:border-zinc-700 dark:bg-zinc-900"
                      >
                        <span
                          className={cn(
                            "grid h-6 w-6 place-items-center rounded-lg",
                            isImage(a.name)
                              ? "bg-violet-50 text-violet-600 dark:bg-violet-500/10 dark:text-violet-400"
                              : "bg-rose-50 text-rose-600 dark:bg-rose-500/10 dark:text-rose-400",
                          )}
                        >
                          <Icon className="h-3.5 w-3.5" />
                        </span>
                        <span className="max-w-[120px] truncate font-medium text-zinc-700 dark:text-zinc-200">{a.name}</span>
                        <span className="text-[11px] text-zinc-400 dark:text-zinc-500">{formatSize(a.size)}</span>
                        <button
                          type="button"
                          aria-label={`${a.name} kaldır`}
                          onClick={() => setAttachments((prev) => prev.filter((x) => x.id !== a.id))}
                          className="grid h-5 w-5 place-items-center rounded-md text-zinc-400 transition-colors hover:bg-zinc-100 hover:text-zinc-700 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-400/60 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
                        >
                          <X className="h-3 w-3" />
                        </button>
                      </motion.span>
                    );
                  })}
                </AnimatePresence>
              </div>
            </motion.div>
          )}
        </AnimatePresence>

        <label htmlFor={`${uid}-input`} className="sr-only">
          Mesaj
        </label>
        <textarea
          ref={textareaRef}
          id={`${uid}-input`}
          rows={1}
          value={text}
          maxLength={maxLength}
          placeholder={placeholder}
          aria-autocomplete="list"
          aria-controls={mentionOpen ? `${uid}-mentions` : undefined}
          onChange={(e) => {
            setText(e.target.value);
            setCaret(e.target.selectionStart);
            setMentionDismissed(false);
          }}
          onSelect={(e) => setCaret(e.currentTarget.selectionStart)}
          onKeyDown={onKeyDown}
          className="block max-h-[120px] min-h-[44px] w-full resize-none bg-transparent px-3.5 pb-1 pt-3 text-sm leading-relaxed text-zinc-900 outline-none placeholder:text-zinc-400 dark:text-zinc-50 dark:placeholder:text-zinc-500"
        />

        <div className="flex items-center gap-0.5 px-1.5 pb-1.5">
          {allowAttachments && (
            <>
              <button type="button" aria-label="Dosya ekle" onClick={() => fileRef.current?.click()} className={TOOL_BTN}>
                <Paperclip className="h-4 w-4" />
              </button>
              <input
                ref={fileRef}
                type="file"
                multiple
                className="sr-only"
                tabIndex={-1}
                aria-hidden
                onChange={(e) => {
                  const list = Array.from(e.target.files ?? []);
                  if (list.length) {
                    setAttachments((prev) => [...prev, ...list.map((f) => ({ id: nid("att"), name: f.name, size: f.size }))]);
                  }
                  e.target.value = "";
                  textareaRef.current?.focus();
                }}
              />
            </>
          )}

          <div ref={emoji.ref} className="relative">
            <button
              type="button"
              aria-label="Emoji ekle"
              aria-expanded={emoji.open}
              onClick={() => emoji.setOpen((o) => !o)}
              className={cn(TOOL_BTN, emoji.open && "bg-zinc-100 text-zinc-800 dark:bg-zinc-800 dark:text-zinc-200")}
            >
              <Smile className="h-4 w-4" />
            </button>
            <AnimatePresence>
              {emoji.open && (
                <motion.div {...popoverMotion} className={cn(POPOVER, "left-0 grid w-[168px] grid-cols-4 gap-0.5")}>
                  {EMOJIS.map((em) => (
                    <button
                      key={em}
                      type="button"
                      aria-label={`${em} ekle`}
                      onClick={() => {
                        insertAt(em);
                        emoji.setOpen(false);
                      }}
                      className="grid h-9 w-9 place-items-center rounded-lg text-lg transition-transform hover:scale-110 hover:bg-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-400/60 dark:hover:bg-zinc-800"
                    >
                      {em}
                    </button>
                  ))}
                </motion.div>
              )}
            </AnimatePresence>
          </div>

          {mentions.length > 0 && (
            <button
              type="button"
              aria-label="Birini an"
              onClick={() => {
                const needsSpace = caret > 0 && !/\s/.test(text[caret - 1] ?? "");
                insertAt(needsSpace ? " @" : "@");
                setMentionDismissed(false);
              }}
              className={TOOL_BTN}
            >
              <AtSign className="h-4 w-4" />
            </button>
          )}

          {showModelPicker && (
            <div ref={modelPop.ref} className="relative ml-0.5">
              <button
                type="button"
                aria-haspopup="listbox"
                aria-expanded={modelPop.open}
                aria-label={`Düşünme: ${currentModel.label}`}
                onClick={() => modelPop.setOpen((o) => !o)}
                className="flex h-8 items-center gap-1.5 rounded-lg px-2 text-xs font-medium text-zinc-600 transition-colors hover:bg-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-400/60 dark:text-zinc-300 dark:hover:bg-zinc-800"
              >
                <LevelBars level={currentModel.level} />
                {currentModel.label}
                <ChevronDown className={cn("h-3 w-3 text-zinc-400 transition-transform", modelPop.open && "rotate-180")} />
              </button>
              <AnimatePresence>
                {modelPop.open && (
                  <motion.div {...popoverMotion} role="listbox" aria-label="Düşünme düzeyi" className={cn(POPOVER, "-left-16 w-56")}>
                    {MODELS.map((m) => (
                      <button
                        key={m.value}
                        type="button"
                        role="option"
                        aria-selected={m.value === model}
                        onClick={() => {
                          setModel(m.value);
                          modelPop.setOpen(false);
                          textareaRef.current?.focus();
                        }}
                        className="flex w-full items-start gap-2.5 rounded-lg px-2 py-2 text-left transition-colors hover:bg-zinc-100 focus-visible:bg-zinc-100 focus-visible:outline-none dark:hover:bg-zinc-800 dark:focus-visible:bg-zinc-800"
                      >
                        <LevelBars level={m.level} className="mt-1 shrink-0" />
                        <span className="flex-1">
                          <span className="block text-xs font-medium text-zinc-800 dark:text-zinc-100">{m.label}</span>
                          <span className="block text-[11px] leading-snug text-zinc-500 dark:text-zinc-400">{m.description}</span>
                        </span>
                        {m.value === model && <Check className="mt-0.5 h-3.5 w-3.5 text-zinc-500 dark:text-zinc-400" />}
                      </button>
                    ))}
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          )}

          <span
            className={cn(
              "ml-auto mr-1.5 text-[11px] tabular-nums transition-colors",
              nearLimit ? "text-amber-500 dark:text-amber-400" : "text-zinc-400 dark:text-zinc-500",
            )}
            aria-label={`${text.length} / ${maxLength} karakter`}
          >
            {text.length}/{maxLength}
          </span>

          <motion.button
            type="button"
            onClick={sending ? stop : send}
            disabled={!sending && !canSend}
            aria-label={sending ? "Yanıtı durdur" : "Gönder"}
            whileTap={{ scale: 0.92 }}
            animate={{ borderRadius: sending ? 10 : 999 }}
            transition={{ type: "spring", stiffness: 500, damping: 30 }}
            className={cn(
              "relative grid h-8 w-8 place-items-center overflow-hidden transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-zinc-400/60 focus-visible:ring-offset-2 focus-visible:ring-offset-white dark:focus-visible:ring-offset-zinc-900",
              sending
                ? "bg-zinc-900 text-white dark:bg-zinc-100 dark:text-zinc-900"
                : canSend
                  ? "bg-zinc-900 text-white hover:bg-zinc-800 dark:bg-zinc-100 dark:text-zinc-900 dark:hover:bg-zinc-200"
                  : "cursor-not-allowed bg-zinc-200 text-zinc-400 dark:bg-zinc-800 dark:text-zinc-500",
            )}
          >
            {sending && (
              <motion.span
                aria-hidden
                className="absolute inset-0 rounded-[inherit] border-2 border-transparent border-t-white/70 dark:border-t-zinc-900/60"
                animate={{ rotate: 360 }}
                transition={{ duration: 0.9, repeat: Infinity, ease: "linear" }}
              />
            )}
            <AnimatePresence mode="popLayout" initial={false}>
              {sending ? (
                <motion.span
                  key="stop"
                  initial={{ scale: 0, rotate: -90 }}
                  animate={{ scale: 1, rotate: 0 }}
                  exit={{ scale: 0 }}
                  transition={{ type: "spring", stiffness: 500, damping: 24 }}
                >
                  <Square className="h-3 w-3 fill-current" />
                </motion.span>
              ) : (
                <motion.span
                  key="send"
                  initial={{ scale: 0, y: 6 }}
                  animate={{ scale: 1, y: 0 }}
                  exit={{ scale: 0, y: -6 }}
                  transition={{ type: "spring", stiffness: 500, damping: 24 }}
                >
                  <ArrowUp className="h-4 w-4" strokeWidth={2.5} />
                </motion.span>
              )}
            </AnimatePresence>
          </motion.button>
        </div>
      </div>
      <p className="mt-2 text-center text-[11px] text-zinc-400 dark:text-zinc-500">
        <kbd className="font-sans font-medium text-zinc-500 dark:text-zinc-400">Enter</kbd> gönderir ·{" "}
        <kbd className="font-sans font-medium text-zinc-500 dark:text-zinc-400">Shift + Enter</kbd> yeni satır
      </p>
    </div>
  );
}

export default ChatComposer;
