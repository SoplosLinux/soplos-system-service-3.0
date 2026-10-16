import { writable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import type { Action, Scope, ActionResult } from "./services";

// Mirrors src-tauri/src/commands/history.rs.
export interface HistoryStep {
  unit: string;
  action: Action;
  scope: Scope;
  ok: boolean;
  message: string;
}
export interface HistoryEntry {
  id: number;
  atUnix: number;
  source: "services" | "timers" | "optimization" | "diagnosis" | "undo";
  steps: HistoryStep[];
  result: "ok" | "partial" | "failed" | "cancelled";
  undone: boolean;
  undoes: number | null;
}

// Newest first. Reading the file is cheap, so it is read again every time.
export const history = writable<HistoryEntry[]>([]);
export const loadHistory = async () => history.set(await invoke<HistoryEntry[]>("history_list"));

// What reverts an action; a restart has nothing to go back to.
export const INVERSE: Partial<Record<Action, Action>> = {
  start: "stop",
  stop: "start",
  enable: "disable",
  disable: "enable",
  "enable-now": "disable-now",
  "disable-now": "enable-now",
};

// The steps that would revert an entry: only what worked, and only if it can be reverted.
export const undoSteps = (e: HistoryEntry) => e.steps.filter((s) => s.ok && INVERSE[s.action]).map((s) => ({ unit: s.unit, scope: s.scope, action: INVERSE[s.action] as Action }));
export const canUndo = (e: HistoryEntry) => !e.undone && (e.result === "ok" || e.result === "partial") && undoSteps(e).length > 0;

export const undoEntry = (id: number) => invoke<ActionResult[]>("undo_history", { id });

// "today 15:40", "yesterday 21:03", "11 Oct 09:18"
export function when(unix: number, locale: string, today: string, yesterday: string): string {
  const d = new Date(unix * 1000);
  const dayStart = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((dayStart(new Date()) - dayStart(d)) / 86_400_000);
  const time = d.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit" });
  if (days === 0) return `${today} ${time}`;
  if (days === 1) return `${yesterday} ${time}`;
  return `${d.toLocaleDateString(locale, { day: "2-digit", month: "short" })} ${time}`;
}
