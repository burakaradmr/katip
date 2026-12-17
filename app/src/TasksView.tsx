import { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { CheckSquareIcon } from "lucide-react";
import { api, formatDate, TaskWithMeeting } from "@/api";
import { cn } from "@/lib/utils";
import { Card } from "@/components/ui/card";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { EmptyState, PageTitle, SPRING, Toggle } from "@/components/app-ui";
import { DueDate } from "./DueDate";

export function TasksView(props: { onOpenMeeting: (id: string) => void; onChanged: () => void }) {
  const [tasks, setTasks] = useState<TaskWithMeeting[]>([]);
  const [showDone, setShowDone] = useState(false);
  const load = () => api.allTasks(showDone).then(setTasks);
  useEffect(() => {
    load();
  }, [showDone]);

  return (
    <div className="mx-auto flex w-full max-w-4xl flex-col gap-4">
      <PageTitle
        title="Görevler"
        description="Tüm toplantılardan çıkan işler."
        actions={<Toggle checked={showDone} onChange={setShowDone} label="Tamamlananları göster" />}
      />
      {tasks.length === 0 ? (
        <EmptyState icon={<CheckSquareIcon />} title="Açık görev yok">
          Toplantılardan çıkan görevler burada toplanır.
        </EmptyState>
      ) : (
        <Card className="gap-0 py-1 shadow-none dark:ring-0">
          <ul>
            <AnimatePresence initial={false}>
              {tasks.map((t, i) => (
                <motion.li
                  key={t.id}
                  layout
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0, transition: { ...SPRING, delay: Math.min(i, 10) * 0.02 } }}
                  exit={{ opacity: 0, height: 0 }}
                  className="group flex items-center gap-3 border-b px-4 py-2.5 last:border-b-0"
                >
                  <input
                    type="checkbox"
                    className="size-4 accent-foreground"
                    checked={t.done}
                    aria-label="Tamamlandı"
                    onChange={(e) => api.setTaskDone(t.id, e.target.checked).then(() => (load(), props.onChanged()))}
                  />
                  <span className={cn("flex-1 text-sm", t.done && "text-muted-foreground line-through")}>{t.text}</span>
                  <DueDate due={t.due} done={t.done} onChange={(due) => api.setTaskDue(t.id, due).then(load)} />
                  {t.assignee && <Badge variant="outline">{t.assignee}</Badge>}
                  {t.meeting_id && (
                    <Button variant="link" size="sm" className="h-auto px-0 text-xs text-muted-foreground" onClick={() => props.onOpenMeeting(t.meeting_id!)}>
                      {t.meeting_title}
                      {t.meeting_started_at && ` · ${formatDate(t.meeting_started_at)}`}
                    </Button>
                  )}
                </motion.li>
              ))}
            </AnimatePresence>
          </ul>
        </Card>
      )}
    </div>
  );
}
