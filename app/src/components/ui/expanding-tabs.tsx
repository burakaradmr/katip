"use client";
// npm install framer-motion @phosphor-icons/react
/**
 * Displays a pill-shaped tab list with icon-only inactive tabs.
 * Selecting a tab expands it to reveal its label with layout animation.
 *
 * `ExpandingTabList` is the controlled, reusable form used by the app;
 * the default export is the original self-contained demo.
 */

import { useState, type ComponentType } from "react";
import { AnimatePresence, motion } from "framer-motion";
import {
  Bell,
  CalendarBlank,
  EnvelopeSimple,
  MagnifyingGlass,
  type IconProps,
} from "@phosphor-icons/react";
import { cn } from "@/lib/utils";

const SPRING = {
  type: "spring" as const,
  stiffness: 420,
  damping: 30,
  mass: 0.7,
};

export interface ExpandingTab {
  value: string;
  label: string;
  icon: ComponentType<IconProps>;
  /** Small count shown next to the label when the tab is active. */
  badge?: number;
}

export function ExpandingTabList({
  tabs,
  value,
  onValueChange,
  ariaLabel = "Sekmeler",
  className,
}: {
  tabs: ExpandingTab[];
  value: string;
  onValueChange: (value: string) => void;
  ariaLabel?: string;
  className?: string;
}) {
  return (
    <motion.div
      layout
      transition={SPRING}
      role="tablist"
      aria-label={ariaLabel}
      className={cn(
        "flex max-w-full items-center gap-2 rounded-full border border-black/[0.035] bg-black/[0.03] p-1.5 shadow-[inset_0_1px_0_rgba(255,255,255,0.98)] dark:border-white/[0.055] dark:bg-white/[0.025] dark:shadow-[inset_0_1px_0_rgba(255,255,255,0.16)]",
        className,
      )}
    >
      {tabs.map((tab) => {
        const Icon = tab.icon;
        const isActive = value === tab.value;

        return (
          <motion.button
            key={tab.value}
            layout
            type="button"
            role="tab"
            aria-selected={isActive}
            aria-label={tab.label}
            onClick={() => onValueChange(tab.value)}
            whileHover={isActive ? undefined : { scale: 1.045 }}
            whileTap={{ scale: 0.94 }}
            transition={SPRING}
            className={cn(
              "relative flex h-10 shrink-0 cursor-pointer items-center justify-start overflow-hidden rounded-full pl-2.5 outline-none focus-visible:ring-2 focus-visible:ring-black/70 focus-visible:ring-offset-2 focus-visible:ring-offset-background dark:focus-visible:ring-white/80",
              isActive
                ? "gap-2 bg-[#FCFCFD] pr-4 shadow-[0_7px_18px_rgba(32,32,36,0.14),0_1px_2px_rgba(32,32,36,0.08),inset_0_2px_0_rgba(255,255,255,0.98)] dark:bg-[#29292C] dark:shadow-[0_7px_18px_rgba(0,0,0,0.34),inset_0_1px_0_rgba(255,255,255,0.06),inset_0_2px_0_rgba(255,255,255,0.18)]"
                : "w-10 bg-[#F8F8FA] shadow-[0_3px_9px_rgba(32,32,36,0.09),0_1px_1px_rgba(32,32,36,0.06),inset_0_2px_0_rgba(255,255,255,0.92)] dark:bg-[#202023] dark:shadow-[0_3px_9px_rgba(0,0,0,0.25),inset_0_1px_0_rgba(255,255,255,0.035),inset_0_2px_0_rgba(255,255,255,0.15)]",
            )}
          >
            <motion.span
              animate={{ scale: isActive ? 1.03 : 1, opacity: isActive ? 1 : 0.78 }}
              transition={SPRING}
              className="flex shrink-0 items-center justify-center text-[#161618] dark:text-[#F3F3F4]"
            >
              <Icon size="1.18em" weight="regular" aria-hidden="true" />
            </motion.span>

            <AnimatePresence initial={false}>
              {isActive && (
                <motion.span
                  layout
                  initial={{ opacity: 0, x: -7 }}
                  animate={{ opacity: 1, x: 0 }}
                  exit={{ opacity: 0, x: -7 }}
                  transition={SPRING}
                  className="flex items-center gap-1.5 whitespace-nowrap text-sm font-semibold tracking-[0.01em] text-[#161618] dark:text-[#F3F3F4]"
                >
                  {tab.label}
                  {!!tab.badge && (
                    <span className="rounded-full bg-black/[0.06] px-1.5 text-[11px] font-medium tabular-nums dark:bg-white/10">
                      {tab.badge}
                    </span>
                  )}
                </motion.span>
              )}
            </AnimatePresence>
          </motion.button>
        );
      })}
    </motion.div>
  );
}

const tabs: ExpandingTab[] = [
  { value: "Inbox", label: "Inbox", icon: EnvelopeSimple },
  { value: "Calendar", label: "Calendar", icon: CalendarBlank },
  { value: "Alerts", label: "Alerts", icon: Bell },
  { value: "Search", label: "Search", icon: MagnifyingGlass },
];

export default function ExpandingTabs() {
  const [activeTab, setActiveTab] = useState("Inbox");

  return (
    <div className="flex min-h-screen w-full items-center justify-center bg-[#E3E3E8] dark:bg-[#0E0E0F]">
      <ExpandingTabList tabs={tabs} value={activeTab} onValueChange={setActiveTab} ariaLabel="Mail navigation" />
    </div>
  );
}
