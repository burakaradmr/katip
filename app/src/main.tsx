import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import App from "./App";
import { Pill } from "./Pill";
import { Prompt } from "./Prompt";
import { TooltipProvider } from "@/components/ui/tooltip";
import { getAccount, isTauri } from "./bridge";
import { LoginScreen } from "./AccountView";
import { ShareView } from "./ShareView";

// Follow the Windows light/dark setting.
const dark = window.matchMedia("(prefers-color-scheme: dark)");
const applyTheme = () => document.documentElement.classList.toggle("dark", dark.matches);
applyTheme();
dark.addEventListener("change", applyTheme);

const VIEWS: Record<string, React.ReactNode> = { pill: <Pill />, prompt: <Prompt /> };
const shared = /^\/s\/([0-9a-f]+)$/.exec(location.pathname)?.[1];

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider>{shared ? <ShareView token={shared} /> : !isTauri && !getAccount() ? <LoginScreen /> : (VIEWS[new URLSearchParams(location.search).get("view") ?? ""] ?? <App />)}</TooltipProvider>
  </React.StrictMode>,
);
