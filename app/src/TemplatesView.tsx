import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { CopyIcon, PencilIcon, PlusIcon, Trash2Icon, XIcon } from "lucide-react";
import { api, Template } from "@/api";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Badge } from "@/components/ui/badge";
import { FadeIn, Field, PageTitle, SPRING } from "@/components/app-ui";

const EMPTY: Template = { id: "", title: "", context: "", sections: [{ title: "", instructions: "" }], built_in: false };
const TEXTAREA =
  "min-h-16 w-full resize-y rounded-lg border border-input bg-transparent px-2.5 py-1.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30";

export function TemplatesView() {
  const [list, setList] = useState<Template[]>([]);
  const [edit, setEdit] = useState<Template | null>(null);
  const [error, setError] = useState<string | null>(null);
  const load = () => api.listTemplates().then(setList);
  useEffect(() => {
    load();
  }, []);

  async function save() {
    if (!edit) return;
    try {
      await api.saveTemplate(edit);
      setEdit(null);
      setError(null);
      load();
    } catch (e) {
      setError(String(e));
    }
  }

  if (edit) {
    const setSection = (i: number, patch: Partial<Template["sections"][number]>) =>
      setEdit({ ...edit, sections: edit.sections.map((s, j) => (j === i ? { ...s, ...patch } : s)) });
    return (
      <div className="mx-auto flex w-full max-w-2xl flex-col gap-4">
        <PageTitle title={edit.id ? "Şablonu düzenle" : "Yeni şablon"} description="Her bölüm özette bir başlık olur; talimat o bölüme ne yazılacağını söyler." />
        <Card className="shadow-none dark:ring-0">
          <CardContent className="flex flex-col gap-4">
            <Field label="Ad">
              <Input value={edit.title} onChange={(e) => setEdit({ ...edit, title: e.target.value })} />
            </Field>
            <Field label="Ne zaman kullanılır">
              <Input placeholder="ör. müşteriyle yapılan keşif görüşmeleri" value={edit.context} onChange={(e) => setEdit({ ...edit, context: e.target.value })} />
            </Field>
          </CardContent>
        </Card>
        <AnimatePresence initial={false}>
          {edit.sections.map((s, i) => (
            <motion.div key={i} layout initial={{ opacity: 0, y: 8 }} animate={{ opacity: 1, y: 0 }} exit={{ opacity: 0, height: 0 }} transition={SPRING}>
              <Card className="shadow-none dark:ring-0">
                <CardContent className="flex flex-col gap-3">
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs text-muted-foreground">{String(i + 1).padStart(2, "0")}</span>
                    <Input placeholder="Bölüm başlığı" value={s.title} onChange={(e) => setSection(i, { title: e.target.value })} />
                    {edit.sections.length > 1 && (
                      <Button
                        size="icon-sm"
                        variant="ghost"
                        aria-label="Bölümü kaldır"
                        onClick={() => setEdit({ ...edit, sections: edit.sections.filter((_, j) => j !== i) })}
                      >
                        <XIcon />
                      </Button>
                    )}
                  </div>
                  <textarea className={TEXTAREA} placeholder="Bu bölüme ne yazılsın?" value={s.instructions} onChange={(e) => setSection(i, { instructions: e.target.value })} />
                </CardContent>
              </Card>
            </motion.div>
          ))}
        </AnimatePresence>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" onClick={() => setEdit({ ...edit, sections: [...edit.sections, { title: "", instructions: "" }] })}>
            <PlusIcon /> Bölüm ekle
          </Button>
          <Button onClick={save}>Kaydet</Button>
          <Button variant="ghost" onClick={() => setEdit(null)}>
            Vazgeç
          </Button>
        </div>
        {error && <p className="text-sm text-destructive">{error}</p>}
      </div>
    );
  }

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <PageTitle
        title="Şablonlar"
        description="Özetin hangi bölümlerden oluşacağını belirler. Transkripti değiştirmez."
        actions={
          <Button size="sm" onClick={() => setEdit(EMPTY)}>
            <PlusIcon /> Yeni şablon
          </Button>
        }
      />
      <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
        {list.map((t, i) => (
          <FadeIn key={t.id} delay={i * 0.04}>
            <Card className="h-full shadow-none dark:ring-0">
              <CardHeader>
                <CardTitle className="flex items-center gap-2">
                  {t.title}
                  {t.built_in && <Badge variant="secondary">hazır</Badge>}
                </CardTitle>
                {t.context && <CardDescription>{t.context}</CardDescription>}
              </CardHeader>
              <CardContent className="flex flex-1 flex-col justify-between gap-3">
                <div className="flex flex-wrap gap-1">
                  {t.sections.map((s) => (
                    <Badge key={s.title} variant="outline">
                      {s.title}
                    </Badge>
                  ))}
                </div>
                <div className="flex gap-1">
                  <Button size="sm" variant="ghost" onClick={() => setEdit({ ...t, id: "", built_in: false, title: `${t.title} (kopya)` })}>
                    <CopyIcon /> Kopyala
                  </Button>
                  {!t.built_in && (
                    <>
                      <Button size="sm" variant="ghost" onClick={() => setEdit(t)}>
                        <PencilIcon /> Düzenle
                      </Button>
                      <Button size="sm" variant="ghost" className="text-destructive" onClick={() => api.deleteTemplate(t.id).then(load)}>
                        <Trash2Icon /> Sil
                      </Button>
                    </>
                  )}
                </div>
              </CardContent>
            </Card>
          </FadeIn>
        ))}
      </div>
    </div>
  );
}
