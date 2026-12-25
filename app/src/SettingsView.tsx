import { useEffect, useState, type ReactNode } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { BrainIcon, CheckIcon, KeyRoundIcon, MicIcon, PlugIcon, SparklesIcon, UserRoundIcon, XIcon } from "lucide-react";
import { api as http, getAccount, isAndroid, isDesktop, isTauri } from "@/bridge";
import { AccountPanel } from "./AccountView";
import { api, Device, Settings, SetupStatus, Vault } from "@/api";
import { cn } from "@/lib/utils";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { FadeIn, Field, PageTitle, SELECT, SPRING, Toggle } from "@/components/app-ui";

const LANGS = [
  ["tr", "Türkçe"],
  ["en", "English"],
  ["de", "Deutsch"],
  ["auto", "Otomatik algıla"],
];

function Section(props: { icon: ReactNode; title: string; description?: string; children: ReactNode; delay?: number }) {
  return (
    <FadeIn delay={props.delay}>
      <Card className="shadow-none dark:ring-0">
        <CardHeader className="border-b">
          <CardTitle className="flex items-center gap-2 [&>svg]:size-4 [&>svg]:text-muted-foreground">
            {props.icon}
            {props.title}
          </CardTitle>
          {props.description && <CardDescription>{props.description}</CardDescription>}
        </CardHeader>
        <CardContent className="flex flex-col gap-4">{props.children}</CardContent>
      </Card>
    </FadeIn>
  );
}

export function SettingsView(props: { onSaved: () => void }) {
  const [s, setS] = useState<Settings | null>(null);
  const [status, setStatus] = useState<SetupStatus | null>(null);
  const [mics, setMics] = useState<Device[]>([]);
  const [keys, setKeys] = useState({ deepgram: "", anthropic: "" });
  const [msg, setMsg] = useState<{ ok: boolean; text: string } | null>(null);
  const [cli, setCli] = useState<string | null>(null);

  const refresh = () => api.setupStatus().then(setStatus);
  useEffect(() => {
    api.getSettings().then(setS);
    refresh();
    if (isDesktop) api.listMicrophones().then(setMics).catch(() => setMics([]));
  }, []);

  if (!s) return null;
  // Signed in: the server processes recordings, with an API key (no Claude CLI there).
  const remote = getAccount() !== null;
  const update = (patch: Partial<Settings>) => setS({ ...s, ...patch });

  async function save() {
    try {
      await api.saveSettings(s!);
      for (const p of ["deepgram", "anthropic"] as const) {
        if (keys[p].trim()) await api.setApiKey(p, keys[p]);
      }
      setKeys({ deepgram: "", anthropic: "" });
      await refresh();
      props.onSaved();
      setMsg({ ok: true, text: "Kaydedildi" });
    } catch (e) {
      setMsg({ ok: false, text: String(e) });
    }
    setTimeout(() => setMsg(null), 2500);
  }

  async function removeKey(p: "deepgram" | "anthropic") {
    await api.setApiKey(p, "");
    await refresh();
    props.onSaved();
  }

  async function testCli() {
    setCli("Deneniyor…");
    try {
      setCli(`Çalışıyor: “${await api.checkClaudeCli()}”`);
    } catch (e) {
      setCli(String(e));
    }
  }

  return (
    <div className="mx-auto flex w-full max-w-2xl flex-col gap-4">
      <PageTitle
        title="Ayarlar"
        description={
          remote
            ? "Anahtarlar sunucuda, senin hesabına ayrı saklanır."
            : isAndroid
              ? "Anahtarlar Android Anahtar Deposu'nda şifreli saklanır."
              : "Anahtarlar Windows Kimlik Bilgisi Yöneticisi'nde saklanır, dosyaya yazılmaz."
        }
      />

      {(isTauri || remote) && (
        <Section icon={<UserRoundIcon />} title="Hesap" delay={0}>
          <AccountPanel />
          {status?.usage && <Usage u={status.usage} />}
        </Section>
      )}

      <Section
        icon={<KeyRoundIcon />}
        title="Yazıya döküm"
        description={status?.usage?.minutes_limit != null ? "Deepgram nova-3. Kendi anahtarını eklemezsen Katip'in anahtarı aylık sınırla kullanılır." : "Deepgram nova-3. Anahtar yoksa demo transkript kullanılır."}
        delay={0.02}
      >
        <KeyField has={status?.deepgram_own ?? status?.deepgram_key} value={keys.deepgram} onChange={(v) => setKeys({ ...keys, deepgram: v })} onRemove={() => removeKey("deepgram")} />
        <Field label="Konuşma dili">
          <select className={SELECT} value={s.language} onChange={(e) => update({ language: e.target.value })}>
            {LANGS.map(([v, l]) => (
              <option key={v} value={v}>
                {l}
              </option>
            ))}
          </select>
        </Field>
        <Vocabulary />
      </Section>

      <Section icon={<SparklesIcon />} title="Özet ve görevler" description="Claude ile yazılır." delay={0.06}>
        {!remote && isDesktop && <div className="grid grid-cols-2 gap-2">
          {(
            [
              ["api", "API anahtarı", "Kullandıkça öde"],
              ["subscription", "Claude aboneliği", "Claude Code CLI ile"],
            ] as const
          ).map(([v, title, hint]) => (
            <button
              key={v}
              onClick={() => update({ llm_mode: v })}
              className={cn(
                "relative flex flex-col items-start rounded-xl border p-3 text-left transition-colors",
                s.llm_mode === v ? "border-foreground/40 bg-muted/60" : "hover:bg-muted/40",
              )}
            >
              <span className="text-sm font-medium">{title}</span>
              <span className="text-xs text-muted-foreground">{hint}</span>
              {s.llm_mode === v && (
                <motion.span layoutId="llm-mode" transition={SPRING} className="absolute top-2.5 right-2.5 grid size-4 place-items-center rounded-full bg-foreground text-background">
                  <CheckIcon className="size-3" strokeWidth={3} />
                </motion.span>
              )}
            </button>
          ))}
        </div>}
        <AnimatePresence mode="wait" initial={false}>
          {remote || isAndroid || s.llm_mode === "api" ? (
            <motion.div key="api" initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }}>
              <KeyField has={status?.anthropic_own ?? status?.anthropic_key} value={keys.anthropic} onChange={(v) => setKeys({ ...keys, anthropic: v })} onRemove={() => removeKey("anthropic")} />
            </motion.div>
          ) : (
            <motion.div key="sub" initial={{ opacity: 0, y: 4 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, y: -4 }} className="flex items-center gap-3">
              <Button size="sm" variant="outline" onClick={testCli}>
                CLI'yi test et
              </Button>
              {cli && <span className="text-xs text-muted-foreground">{cli}</span>}
            </motion.div>
          )}
        </AnimatePresence>
        <Field label="Notların dili">
          <select className={SELECT} value={s.summary_language} onChange={(e) => update({ summary_language: e.target.value })}>
            {LANGS.map(([v, l]) => (
              <option key={v} value={v}>
                {v === "auto" ? "Toplantının dili" : l}
              </option>
            ))}
          </select>
        </Field>
      </Section>

      {isDesktop && <Section icon={<MicIcon />} title="Kayıt" delay={0.1}>
        <Field label="Mikrofon">
          <select className={SELECT} value={s.mic_id ?? ""} onChange={(e) => update({ mic_id: e.target.value || null })}>
            <option value="">Windows varsayılanı</option>
            {mics.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
                {m.default ? " (varsayılan)" : ""}
              </option>
            ))}
          </select>
        </Field>
        <Toggle checked={s.system_audio} onChange={(v) => update({ system_audio: v })} label="Bilgisayarın sesini de kaydet (online toplantılarda karşı taraf)" />
        <Toggle
          checked={s.detect_meetings}
          onChange={(v) => update({ detect_meetings: v })}
          label="Toplantı uygulaması mikrofonu açınca kaydı öner; toplantı bitmiş görünürse haber ver"
        />
        <p className="text-xs text-muted-foreground">
          Kısayol: <kbd className="rounded border bg-muted px-1 font-sans">Ctrl</kbd>+<kbd className="rounded border bg-muted px-1 font-sans">Alt</kbd>+
          <kbd className="rounded border bg-muted px-1 font-sans">Shift</kbd>+<kbd className="rounded border bg-muted px-1 font-sans">R</kbd> kaydı başlatır/durdurur.
        </p>
      </Section>}

      {(isDesktop || remote) && <ClaudeMcp remote={remote} />}

      {isDesktop && <BrainSettings s={s} update={update} />}

      <div className="sticky bottom-4 [@media(max-height:600px)]:static z-10 flex items-center gap-3 rounded-xl border bg-background/80 p-2 shadow-lg backdrop-blur">
        <Button onClick={save}>
          Kaydet
        </Button>
        <AnimatePresence>
          {msg && (
            <motion.span
              initial={{ opacity: 0, x: -6 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0 }}
              className={cn("flex items-center gap-1 text-sm", msg.ok ? "text-emerald-600 dark:text-emerald-400" : "text-destructive")}
            >
              {msg.ok ? <CheckIcon className="size-4" /> : <XIcon className="size-4" />} {msg.text}
            </motion.span>
          )}
        </AnimatePresence>
      </div>
    </div>
  );
}

function KeyField(props: { has?: boolean; value: string; onChange: (v: string) => void; onRemove: () => void }) {
  return (
    <Field label="API anahtarı">
      <div className="flex items-center gap-2">
        <Input
          type="password"
          placeholder={props.has ? "•••••••• kayıtlı — değiştirmek için yenisini gir" : "Anahtarı yapıştır"}
          value={props.value}
          onChange={(e) => props.onChange(e.target.value)}
        />
        {props.has && (
          <>
            <Badge variant="secondary" className="gap-1">
              <CheckIcon className="size-3" /> kayıtlı
            </Badge>
            <Button size="sm" variant="ghost" onClick={props.onRemove}>
              Kaldır
            </Button>
          </>
        )}
      </div>
    </Field>
  );
}

function Vocabulary() {
  const [terms, setTerms] = useState<string[]>([]);
  const [term, setTerm] = useState("");
  const load = () => api.getVocabulary().then(setTerms);
  useEffect(() => {
    load();
  }, []);
  return (
    <Field label="Özel kelimeler" hint="İsimler, ürünler, kısaltmalar: yazıya dökümde doğru yazılmaları için.">
      <div className="flex flex-wrap gap-1.5">
        <AnimatePresence initial={false}>
          {terms.map((t) => (
            <motion.span key={t} layout initial={{ opacity: 0, scale: 0.85 }} animate={{ opacity: 1, scale: 1 }} exit={{ opacity: 0, scale: 0.85 }} transition={SPRING}>
              <Badge variant="secondary" className="gap-1 pr-1">
                {t}
                <button type="button" aria-label={`${t} kaldır`} onClick={() => api.setVocabulary(t, false).then(load)} className="text-muted-foreground hover:text-foreground">
                  <XIcon className="size-3" />
                </button>
              </Badge>
            </motion.span>
          ))}
        </AnimatePresence>
      </div>
      <form
        className="flex gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          if (term.trim()) api.setVocabulary(term, true).then(() => (setTerm(""), load()));
        }}
      >
        <Input placeholder="Kelime ekle" value={term} onChange={(e) => setTerm(e.target.value)} />
        <Button type="submit" size="sm" variant="outline">
          Ekle
        </Button>
      </form>
    </Field>
  );
}

function BrainSettings(props: { s: Settings; update: (p: Partial<Settings>) => void }) {
  const { s, update } = props;
  const [vaults, setVaults] = useState<Vault[]>([]);
  const [info, setInfo] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => {
    api.listVaults().then(setVaults);
  }, []);
  useEffect(() => {
    if (!s.brain_vault) return setInfo(null);
    api
      .checkVault(s.brain_vault)
      .then((v) => setInfo({ ok: true, text: v.beyin ? "Beyin kurulu: notlar beyin.py ile eklenip indekslenir." : "Düz Obsidian kasası: not dosyası doğrudan yazılır." }))
      .catch((e) => setInfo({ ok: false, text: String(e) }));
  }, [s.brain_vault]);
  const known = vaults.some((v) => v.path === s.brain_vault);
  return (
    <Section
      icon={<BrainIcon />}
      title="Obsidian / Beyin"
      description="Toplantı notları kasana Markdown olarak eklenir; Obsidian Sync, OneDrive veya Syncthing diğer cihazlarına taşır. Var olan bir notun üzerine asla yazılmaz."
      delay={0.14}
    >
      <Field label="Kasa">
        <select
          className={SELECT}
          value={known ? s.brain_vault! : s.brain_vault ? "custom" : ""}
          onChange={(e) => e.target.value !== "custom" && update({ brain_vault: e.target.value || null })}
        >
          <option value="">Bağlı değil</option>
          {vaults.map((v) => (
            <option key={v.path} value={v.path}>
              {v.name}
              {v.beyin ? " (beyin)" : ""}
            </option>
          ))}
          {s.brain_vault && !known && <option value="custom">{s.brain_vault}</option>}
        </select>
      </Field>
      <Field label="Ya da kasa klasörünün yolu">
        <Input placeholder="C:\Users\…\Kasam" value={s.brain_vault ?? ""} onChange={(e) => update({ brain_vault: e.target.value || null })} />
      </Field>
      <AnimatePresence>
        {info && (
          <motion.p
            initial={{ opacity: 0, height: 0 }}
            animate={{ opacity: 1, height: "auto" }}
            exit={{ opacity: 0, height: 0 }}
            className={cn("text-xs", info.ok ? "text-muted-foreground" : "text-destructive")}
          >
            {info.text}
          </motion.p>
        )}
      </AnimatePresence>
      <Field label="Kasadaki klasör">
        <Input value={s.brain_folder} onChange={(e) => update({ brain_folder: e.target.value })} />
      </Field>
      <Toggle
        checked={s.brain_auto}
        disabled={!s.brain_vault}
        onChange={(v) => update({ brain_auto: v })}
        label="Beyne ekleme modu: biten her toplantıyı kasaya otomatik ekle (demo kayıtlar hariç)"
      />
    </Section>
  );
}

/** Shows the command that lets Claude Code use this library (meetings, transcripts, tasks) over MCP:
 * the local database on the desktop, the account's library on the server when signed in. */
function ClaudeMcp({ remote }: { remote: boolean }) {
  const [cmd, setCmd] = useState("");
  const [copied, setCopied] = useState(false);
  const [revoked, setRevoked] = useState<number | null>(null);
  useEffect(() => {
    if (!remote) api.mcpCommand().then(setCmd).catch(() => {});
  }, [remote]);
  async function makeRemote() {
    const token = await http<string>("/api/auth/mcp_token", { method: "POST" });
    setCmd(`claude mcp add --transport http katip ${getAccount()!.server}/api/mcp --header "Authorization: Bearer ${token}"`);
  }
  return (
    <Section
      icon={<PlugIcon />}
      title="Claude'a bağla (MCP)"
      description="Claude Code toplantılarını, dökümleri ve görevleri okur; görev ekleyip tamamlayabilir. Komutu bir terminalde bir kez çalıştır."
      delay={0.12}
    >
      {remote && !cmd ? (
        <div>
          <Button size="sm" variant="outline" onClick={() => makeRemote().catch(() => {})}>
            Komutu oluştur
          </Button>
          <p className="mt-2 text-xs text-muted-foreground">Komut hesabına erişen bir anahtar içerir; kimseyle paylaşma.</p>
        </div>
      ) : (
        <code className="block rounded-lg border bg-muted/50 p-2 font-mono text-xs break-all select-all">{cmd}</code>
      )}
      <div hidden={!cmd}>
        <Button
          size="sm"
          variant="outline"
          onClick={async () => {
            await navigator.clipboard.writeText(cmd);
            setCopied(true);
            setTimeout(() => setCopied(false), 1500);
          }}
        >
          {copied ? "Kopyalandı" : "Kopyala"}
        </Button>
      </div>
      {remote && (
        <div className="flex items-center gap-2">
          <Button
            size="sm"
            variant="ghost"
            className="text-muted-foreground"
            onClick={async () => {
              setRevoked(await http<number>("/api/rpc/revoke_mcp", { method: "POST" }));
              setCmd("");
            }}
          >
            Tüm anahtarları iptal et
          </Button>
          {revoked !== null && <span className="text-xs text-muted-foreground">{revoked} anahtar iptal edildi.</span>}
        </div>
      )}
    </Section>
  );
}

/** "Bu ay": recording minutes and chat questions used on the server's own keys. */
function Usage({ u }: { u: NonNullable<SetupStatus["usage"]> }) {
  const rows: [string, number, number | null][] = [
    ["Kayıt", u.minutes, u.minutes_limit],
    ["Sohbet", u.chats, u.chats_limit],
  ];
  return (
    <div className="flex flex-col gap-2 rounded-lg border p-3 text-sm">
      <span className="font-medium">Bu ayki kullanım</span>
      {rows
        .filter(([, , limit]) => limit !== null)
        .map(([label, used, limit]) => (
          <div key={label} className="flex flex-col gap-1">
            <div className="flex justify-between text-muted-foreground">
              <span>{label}</span>
              <span className={cn(used >= limit! && "font-medium text-destructive")}>
                {used} / {limit} {label === "Kayıt" ? "dk" : "soru"}
              </span>
            </div>
            <div className="h-1.5 overflow-hidden rounded-full bg-muted">
              <div className={cn("h-full rounded-full", used >= limit! ? "bg-destructive" : "bg-foreground/60")} style={{ width: `${Math.min(100, (used / Math.max(1, limit!)) * 100)}%` }} />
            </div>
          </div>
        ))}
      <span className="text-xs text-muted-foreground">Her ayın başında yenilenir. Kendi anahtarını eklersen o hizmet için sınır kalkar.</span>
    </div>
  );
}
