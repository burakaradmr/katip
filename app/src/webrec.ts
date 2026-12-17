// Recording in a browser (iPhone PWA): microphone only, MediaRecorder, uploaded when stopped.
// Every chunk is also kept in IndexedDB, so a recording survives a reload or a killed tab:
// the next page load offers it for upload.
import { api, emit } from "./bridge";

interface Active {
  id: string;
  started: number;
  mr: MediaRecorder;
  chunks: Blob[];
  stream: MediaStream;
  ctx: AudioContext;
  timer: number;
  lock: WakeLockSentinel | null;
}

let rec: Active | null = null;
// A finished recording whose upload failed; the next stop() retries it.
let pending: { id: string; blob: Blob; durationMs: number } | null = null;

export function state() {
  if (rec) return { meeting_id: rec.id, elapsed_ms: Date.now() - rec.started };
  if (pending) return { meeting_id: pending.id, elapsed_ms: pending.durationMs, upload_pending: true };
  return null;
}

// --- IndexedDB copy: one recording at a time ------------------------------

let dbp: Promise<IDBDatabase> | null = null;
function store(name: "meta" | "chunks", mode: IDBTransactionMode = "readonly") {
  dbp ??= new Promise((res, rej) => {
    const r = indexedDB.open("katip-rec", 1);
    r.onupgradeneeded = () => {
      r.result.createObjectStore("meta", { keyPath: "id" });
      r.result.createObjectStore("chunks", { autoIncrement: true });
    };
    r.onsuccess = () => {
      r.result.onclose = () => (dbp = null); // iOS can drop the connection in the background
      res(r.result);
    };
    r.onerror = () => rej(r.error);
  });
  return dbp
    .then((d) => d.transaction(name, mode).objectStore(name))
    .catch((e) => {
      dbp = null;
      throw e;
    });
}
/** IndexedDB that never answers (seen on some iOS builds) must not hold up recording. */
function within<T>(p: Promise<T>, ms = 2000) {
  return Promise.race([p, new Promise<never>((_, rej) => setTimeout(() => rej(new Error("IndexedDB yanıt vermedi")), ms))]);
}
function done<T>(r: IDBRequest<T>) {
  return new Promise<T>((res, rej) => {
    r.onsuccess = () => res(r.result);
    r.onerror = () => rej(r.error);
  });
}
const keep = (p: Promise<unknown>) => within(p).catch(() => {}); // the copy is a safety net, never a reason to fail
const leftover = () => within(store("meta").then((s) => done(s.getAll()))) as Promise<{ id: string; mime: string; started: number }[]>;
const forget = () => Promise.all([store("meta", "readwrite").then((s) => done(s.clear())), store("chunks", "readwrite").then((s) => done(s.clear()))]);

/** A recording left in IndexedDB by an earlier page becomes the pending upload. */
export async function recover() {
  if (rec || pending || typeof indexedDB === "undefined") return;
  try {
    const [meta] = await leftover();
    if (!meta) return;
    const chunks = (await within(store("chunks").then((s) => done(s.getAll())), 10_000)) as { at: number; blob: Blob }[];
    const last = chunks.length ? chunks[chunks.length - 1].at : meta.started;
    // Still being written by another tab (a chunk a second): look again later.
    if (Date.now() - last < 10_000) return void setTimeout(recover, 10_000);
    if (rec || pending) return;
    if (!chunks.length) return void (await forget());
    pending = { id: meta.id, blob: new Blob(chunks.map((c) => c.blob), { type: meta.mime }), durationMs: last - meta.started };
    window.addEventListener("beforeunload", warn);
    emit("recording:changed");
  } catch {
    // no IndexedDB (private mode): nothing to recover
  }
}

/** Drops the recording waiting for upload; returns its meeting id. */
export async function discard() {
  const id = pending?.id ?? null;
  pending = null;
  await keep(forget());
  window.removeEventListener("beforeunload", warn);
  emit("recording:changed");
  return id;
}

export async function start(id: string) {
  if (rec || pending) throw "önce süren kaydı bitir";
  // A copy not yet offered for upload (recover waits for the last chunk to settle) or another
  // tab's recording: starting would overwrite it.
  if ((await leftover().catch(() => [])).length) {
    recover();
    throw "Bu cihazda yüklenmemiş bir kayıt var; birkaç saniye içinde kenar çubuğunda çıkar. Önce onu yükle ya da sil.";
  }
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
  });
  const mime = ["audio/webm;codecs=opus", "audio/mp4", "audio/webm"].find((t) => MediaRecorder.isTypeSupported(t));
  const mr = new MediaRecorder(stream, mime ? { mimeType: mime, audioBitsPerSecond: 64000 } : undefined);
  const chunks: Blob[] = [];
  const started = Date.now();
  await keep(forget().then(() => store("meta", "readwrite").then((s) => done(s.put({ id, mime: mr.mimeType, started })))));
  mr.ondataavailable = (e) => {
    if (!e.data.size) return;
    chunks.push(e.data);
    keep(store("chunks", "readwrite").then((s) => done(s.add({ at: Date.now(), blob: e.data }))));
  };
  mr.start(1000);

  const ctx = new AudioContext();
  ctx.resume().catch(() => {});
  const analyser = ctx.createAnalyser();
  analyser.fftSize = 1024;
  ctx.createMediaStreamSource(stream).connect(analyser);
  const buf = new Float32Array(analyser.fftSize);
  const timer = window.setInterval(() => {
    analyser.getFloatTimeDomainData(buf);
    let sum = 0;
    for (const v of buf) sum += v * v;
    emit("recording:levels", { mic: Math.sqrt(sum / buf.length), system: 0 });
  }, 100);

  // iOS stops the microphone when the screen locks: keep it on while recording.
  const lock = await navigator.wakeLock?.request("screen").catch(() => null);
  rec = { id, started, mr, chunks, stream, ctx, timer, lock: lock ?? null };
  window.addEventListener("beforeunload", warn);
  emit("recording:changed");
}

function warn(e: BeforeUnloadEvent) {
  e.preventDefault();
}

export async function stop(): Promise<string | null> {
  if (rec) {
    const r = rec;
    const stopped = new Promise((res) => (r.mr.onstop = res));
    r.mr.stop();
    await stopped;
    clearInterval(r.timer);
    r.stream.getTracks().forEach((t) => t.stop());
    r.ctx.close().catch(() => {});
    r.lock?.release().catch(() => {});
    pending = { id: r.id, blob: new Blob(r.chunks, { type: r.mr.mimeType }), durationMs: Date.now() - r.started };
    rec = null;
  }
  if (!pending) return null;
  const p = pending;
  const ext = p.blob.type.includes("mp4") ? "mp4" : "webm";
  try {
    await api(`/api/upload?id=${encodeURIComponent(p.id)}&ext=${ext}`, { method: "POST", body: p.blob });
  } catch (e) {
    emit("recording:changed");
    throw `Yükleme başarısız, kayıt telefonda duruyor; tekrar "Yükle"ye bas. (${e})`;
  }
  pending = null;
  await keep(forget());
  window.removeEventListener("beforeunload", warn);
  emit("recording:changed");
  return p.id;
}
