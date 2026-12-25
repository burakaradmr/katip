// One `invoke`/`listen` for every place the UI runs:
// - desktop, no account: Tauri commands on the local library (as before);
// - desktop with an account, or a browser/iPhone: the Katip server over HTTP + server-sent events.
// Recording stays on the device: Tauri's recorder on the desktop, MediaRecorder in a browser.
import { convertFileSrc, invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen } from "@tauri-apps/api/event";
import * as webrec from "./webrec";

export const isTauri = "__TAURI_INTERNALS__" in window;
export const isAndroid = isTauri && /Android/i.test(navigator.userAgent);
export const isDesktop = isTauri && !isAndroid;

export interface Account {
  server: string;
  token: string;
  email: string;
}

const KEY = "katip.account";

export function getAccount(): Account | null {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "null");
  } catch {
    return null;
  }
}

/** Saves (or clears) the account and restarts the UI on the new library. */
export async function setAccount(a: Account | null) {
  // The desktop recorder uploads from Rust (also when stopped from the tray), so it needs the account too.
  if (isTauri) await tauriInvoke("set_account", { server: a?.server ?? null, token: a?.token ?? null });
  if (a) localStorage.setItem(KEY, JSON.stringify(a));
  else localStorage.removeItem(KEY);
  location.reload();
}

/** In a browser the server is where the page came from; the desktop build can carry one (VITE_KATIP_SERVER). */
export const defaultServer = isTauri ? (import.meta.env.VITE_KATIP_SERVER ?? "") : location.origin;

const remote = () => getAccount() !== null;

// Commands that always run on this device, never on the server.
const DEVICE_COMMANDS = new Set([
  "start_recording",
  "stop_recording",
  "recording_state",
  "list_microphones",
  "switch_microphone",
  "show_main_window",
  "check_claude_cli",
  "mcp_command",
  "save_to_downloads",
  "list_vaults",
  "check_vault",
  "add_to_brain",
  "import_audio_path",
]);

export async function api<T>(path: string, init: RequestInit & { server?: string } = {}): Promise<T> {
  const acc = getAccount();
  const res = await fetch(`${init.server ?? acc?.server ?? defaultServer}${path}`, {
    ...init,
    headers: { ...(acc ? { Authorization: `Bearer ${acc.token}` } : {}), ...(init.headers ?? {}) },
  });
  if (res.status === 401 && acc) {
    setAccount(null);
  }
  if (!res.ok) {
    const body = await res.json().catch(() => ({ error: res.statusText }));
    throw body.error ?? `HTTP ${res.status}`;
  }
  return (res.headers.get("content-type") ?? "").includes("json") ? res.json() : (res.arrayBuffer() as Promise<T>);
}

// Desktop recordings live in the local library until uploaded; their screens read it there.
const localIds = new Set<string>();
// Once uploaded it lives on the server (under the same id), so read it there. A short import can
// upload before its command even returns, so uploads are remembered and not added back.
const uploaded = new Set<string>();
if (isTauri)
  tauriListen<{ from: string }>("meeting:uploaded", (e) => {
    uploaded.add(e.payload.from);
    localIds.delete(e.payload.from);
  });
let recovering: Promise<void> | null = null;

export async function invoke<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  // A command about a desktop meeting not yet uploaded (its id, or a task's meetingId) stays here.
  const local = [args.id, args.meetingId].some((x) => typeof x === "string" && localIds.has(x));
  if (!remote() || (isTauri && (DEVICE_COMMANDS.has(cmd) || local))) {
    const r = await tauriInvoke<T>(cmd, args);
    if (isTauri && remote() && (cmd === "start_recording" || cmd === "recording_state" || cmd === "import_audio_path")) {
      const id = cmd === "recording_state" ? (r as { meeting_id: string } | null)?.meeting_id : (r as string);
      if (id && !uploaded.has(id)) localIds.add(id);
    }
    return r;
  }
  if (isTauri && cmd === "get_settings") return tauriInvoke<T>(cmd, args);
  if (isTauri && cmd === "save_settings") {
    // Device settings (mic, vault) stay here; languages also go to the server, which processes.
    await tauriInvoke(cmd, args);
  }
  if (!isTauri) {
    // Browser recording: the server creates the meeting, the page records and uploads.
    if (cmd === "recording_state") {
      await (recovering ??= webrec.recover());
      return webrec.state() as T;
    }
    if (cmd === "start_recording") {
      const id = await rpc<string>("start_recording", args);
      await webrec.start(id).catch(async (e) => {
        await rpc("delete_meeting", { id }).catch(() => {});
        throw e;
      });
      return id as T;
    }
    if (cmd === "stop_recording") return webrec.stop() as Promise<T>;
    if (cmd === "discard_recording") {
      // The server removes the meeting only if its audio never arrived.
      const id = await webrec.discard();
      if (id) await rpc("discard_recording", { id }).catch(() => {});
      return undefined as T;
    }
  }
  return rpc<T>(cmd, args);
}

let media: { key: string; at: number; of: string } | null = null;

/** Where an <audio> element can play a meeting's recording from (with seeking), or null. */
export async function audioUrl(id: string, freshKey = false): Promise<string | null> {
  const acc = getAccount();
  if (acc && !(isTauri && localIds.has(id))) {
    // A short-lived audio-only key, not the session token: URLs end up in logs.
    if (freshKey || !media || media.of !== acc.token || Date.now() - media.at > 6 * 3600 * 1000) {
      media = { key: await rpc<string>("media_key", {}), at: Date.now(), of: acc.token };
    }
    return `${acc.server}/api/audio/${encodeURIComponent(id)}?token=${encodeURIComponent(media.key)}`;
  }
  if (!isTauri) return null;
  const path = await tauriInvoke<string | null>("meeting_audio_path", { id });
  return path && convertFileSrc(path);
}

/** Android's WebView cannot send raw bytes to Rust; Tauri would turn them into a JSON number array. */
function base64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve((r.result as string).split(",")[1] ?? "");
    r.onerror = () => reject("dosya okunamadı");
    r.readAsDataURL(blob);
  });
}

/** A recording made elsewhere (a voice memo, a Zoom recording) becomes a meeting; returns its id.
 * The file's time is when it was saved, roughly when its recording ended. */
export async function importAudio(file: File, onProgress?: (done: number) => void): Promise<string> {
  const ext = file.name.includes(".") ? file.name.split(".").pop()!.toLowerCase() : "";
  if (isAndroid && !remote()) {
    if (file.size > 1 << 30) throw "dosya çok büyük (en fazla 1 GB)";
    const CHUNK = 1024 * 1024;
    const uploadId = crypto.randomUUID?.() ?? `${Date.now()}-${Math.random().toString(36).slice(2)}`;
    const total = Math.max(file.size, 1);
    try {
      let index = 0;
      for (let offset = 0; offset < file.size || index === 0; offset += CHUNK, index++) {
        const end = Math.min(offset + CHUNK, file.size);
        const done = end >= file.size;
        const data = await base64(file.slice(offset, end));
        const id = await tauriInvoke<string | null>("import_audio_chunk", { data }, {
          headers: {
            "x-upload-id": uploadId,
            "x-index": String(index),
            "x-done": done ? "1" : "0",
            "x-ext": ext,
            "x-ended-at": String(file.lastModified),
          },
        });
        onProgress?.(end / total);
        if (done) return id!;
      }
      throw "dosya yüklenemedi";
    } catch (e) {
      await tauriInvoke("import_audio_chunk", new Uint8Array(0), {
        headers: { "x-upload-id": uploadId, "x-abort": "1" },
      }).catch(() => {});
      throw e;
    }
  }
  if (isTauri && !remote()) {
    // The file passes through memory a few times on its way to Rust: past 1 GB, say so plainly.
    if (file.size > 1 << 30) throw "dosya çok büyük (en fazla 1 GB)";
    return tauriInvoke<string>("import_audio", new Uint8Array(await file.arrayBuffer()), {
      headers: { "x-ext": ext, "x-ended-at": String(file.lastModified) },
    });
  }
  // XHR, not fetch: an hour of audio takes a while to send, and only XHR tells how far it got.
  const acc = getAccount();
  return new Promise((resolve, reject) => {
    const x = new XMLHttpRequest();
    x.open("POST", `${acc?.server ?? defaultServer}/api/upload?ext=${encodeURIComponent(ext)}&ended_at=${file.lastModified}`);
    if (acc) x.setRequestHeader("Authorization", `Bearer ${acc.token}`);
    x.upload.onprogress = (e) => e.lengthComputable && onProgress?.(e.loaded / e.total);
    x.onload = () => {
      let body: { error?: string } | string | null = null;
      try {
        body = JSON.parse(x.responseText);
      } catch {}
      if (x.status === 401 && acc) setAccount(null);
      if (x.status >= 200 && x.status < 300) resolve(body as string);
      else reject((body as { error?: string } | null)?.error ?? `HTTP ${x.status}`);
    };
    x.onerror = () => reject("Yükleme kesildi; bağlantını kontrol edip yeniden dene.");
    x.send(file);
  });
}

function rpc<T>(cmd: string, args: Record<string, unknown>) {
  return api<T>(`/api/rpc/${cmd}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(args),
  });
}

// --- events -------------------------------------------------------------

type Handler = (e: { payload: any }) => void;
const handlers = new Map<string, Set<Handler>>();
let source: EventSource | null = null;

/** Delivers an event to this page's listeners (used by the web recorder too). */
export function emit(name: string, payload?: unknown) {
  handlers.get(name)?.forEach((h) => h({ payload }));
}

const SERVER_EVENTS = ["meeting:status", "app:error"];

function connect() {
  const acc = getAccount();
  if (source || !acc) return;
  source = new EventSource(`${acc.server}/api/events?token=${encodeURIComponent(acc.token)}`);
  for (const name of SERVER_EVENTS) {
    source.addEventListener(name, (e) => emit(name, JSON.parse((e as MessageEvent).data)));
  }
}

export async function listen<T = unknown>(name: string, cb: (e: { payload: T }) => void): Promise<() => void> {
  const h = cb as Handler;
  if (!handlers.has(name)) handlers.set(name, new Set());
  handlers.get(name)!.add(h);
  if (remote()) connect();
  // The desktop still emits recorder events locally.
  const un = isTauri ? await tauriListen<T>(name, cb) : null;
  return () => {
    handlers.get(name)?.delete(h);
    un?.();
  };
}
