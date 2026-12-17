import { useState } from "react";
import { LogOutIcon, UserRoundIcon } from "lucide-react";
import { api as http, defaultServer, getAccount, isTauri, setAccount } from "@/bridge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Field } from "@/components/app-ui";

/** Email + password sign-in (or sign-up) against a Katip server. */
export function LoginForm({ showServer }: { showServer?: boolean }) {
  const [server, setServer] = useState(defaultServer);
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  const [invite, setInvite] = useState("");
  const [signup, setSignup] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError(null);
    const base = server.trim().replace(/\/+$/, "");
    try {
      const r = await http<{ token: string; email: string }>(`/api/auth/${signup ? "register" : "login"}`, {
        server: base,
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email, password, invite: invite || null }),
      });
      setAccount({ server: base, token: r.token, email: r.email });
    } catch (err) {
      setError(String(err));
      setBusy(false);
    }
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-3">
      {showServer && (
        <Field label="Sunucu">
          <Input value={server} onChange={(e) => setServer(e.target.value)} placeholder="https://katip.ornek.com" inputMode="url" autoCapitalize="off" required />
        </Field>
      )}
      <Field label="E-posta">
        <Input type="email" autoComplete="username" value={email} onChange={(e) => setEmail(e.target.value)} required />
      </Field>
      <Field label="Şifre" hint={signup ? "En az 8 karakter." : undefined}>
        <Input type="password" autoComplete={signup ? "new-password" : "current-password"} value={password} onChange={(e) => setPassword(e.target.value)} required />
      </Field>
      {signup && (
        <Field label="Davet kodu">
          <Input value={invite} onChange={(e) => setInvite(e.target.value)} autoCapitalize="off" />
        </Field>
      )}
      {error && <p className="text-sm text-destructive">{error}</p>}
      <div className="flex items-center gap-2">
        <Button type="submit" disabled={busy}>
          {signup ? "Hesap oluştur" : "Giriş yap"}
        </Button>
        <Button type="button" variant="ghost" onClick={() => setSignup(!signup)}>
          {signup ? "Hesabım var" : "Hesap oluştur"}
        </Button>
      </div>
    </form>
  );
}

/** Full-screen sign-in for the browser / iPhone app. */
export function LoginScreen() {
  return (
    <div className="flex h-full items-center justify-center overflow-y-auto p-6 pt-[max(1.5rem,env(safe-area-inset-top))]">
      <div className="flex w-full max-w-sm flex-col gap-6">
        <div className="flex items-center gap-3">
          <img src="/katip.svg" alt="" className="size-10" />
          <div>
            <h1 className="font-heading text-xl font-semibold tracking-tight">Katip</h1>
            <p className="text-sm text-muted-foreground">Toplantılarını kaydet, yazıya dök, özetle.</p>
          </div>
        </div>
        <LoginForm />
      </div>
    </div>
  );
}

/** The signed-in account, with sign-out; on the desktop a sign-in form when there is none. */
export function AccountPanel() {
  const acc = getAccount();
  if (!acc) {
    return isTauri ? (
      <>
        <p className="text-sm text-muted-foreground">
          Giriş yapınca toplantıların hesabında tutulur, telefondaki Katip de aynı kütüphaneyi görür. Bu bilgisayardaki toplantılar da notları, isimleri ve görevleriyle hesabına taşınır. Giriş yapmazsan her şey bu bilgisayarda kalır.
        </p>
        <LoginForm showServer />
      </>
    ) : null;
  }
  async function logout() {
    await http("/api/auth/logout", { method: "POST" }).catch(() => {});
    setAccount(null);
  }
  return (
    <div className="flex items-center gap-3">
      <span className="grid size-8 place-items-center rounded-full bg-muted [&>svg]:size-4">
        <UserRoundIcon />
      </span>
      <div className="min-w-0 flex-1">
        <p className="truncate text-sm font-medium">{acc.email}</p>
        <p className="truncate text-xs text-muted-foreground">{acc.server}</p>
      </div>
      <Button size="sm" variant="outline" onClick={logout}>
        <LogOutIcon /> Çıkış
      </Button>
    </div>
  );
}
