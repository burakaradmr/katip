// Recording in a browser (iPhone PWA): microphone only, MediaRecorder, uploaded when stopped.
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
  if (pending) return { meeting_id: pending.id, elapsed_ms: pending.durationMs };
  return null;
}

export async function start(id: string) {
  if (rec || pending) throw "önce süren kaydı bitir";
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true },
  });
  const mime = ["audio/webm;codecs=opus", "audio/mp4", "audio/webm"].find((t) => MediaRecorder.isTypeSupported(t));
  const mr = new MediaRecorder(stream, mime ? { mimeType: mime, audioBitsPerSecond: 64000 } : undefined);
  const chunks: Blob[] = [];
  mr.ondataavailable = (e) => e.data.size && chunks.push(e.data);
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
  rec = { id, started: Date.now(), mr, chunks, stream, ctx, timer, lock: lock ?? null };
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
    throw `Yükleme başarısız, kayıt telefonda duruyor; tekrar "Durdur"a bas. (${e})`;
  }
  pending = null;
  window.removeEventListener("beforeunload", warn);
  emit("recording:changed");
  return p.id;
}
