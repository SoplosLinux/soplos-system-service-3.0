import { writable, get } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import { loadServices, type Scope } from "./services";
import { loadTimers } from "./timers";
import { loadHistory } from "./history";
import { loadBootHistory } from "./boot";
import { readEnvironment, sessionLabel } from "./environment";

// Mirrors src-tauri/src/commands/overview.rs, system.rs and journal.rs.
export interface FailedService {
  name: string;
  description: string;
  result: string;
  exitStatus: string;
  scope: Scope;
}
export interface BootPart {
  kind: "firmware" | "loader" | "kernel" | "initrd" | "userspace";
  ms: number;
}
export interface Overview {
  active: number;
  inactive: number;
  failed: number;
  enabled: number;
  failedServices: FailedService[];
  boot: { totalMs: number; parts: BootPart[] } | null;
  slowest: { name: string; timeMs: number }[];
}
export interface SystemInfo {
  distro: string;
  kernel: string;
  uptimeSecs: number;
  memTotal: number;
  memAvailable: number;
  swapTotal: number;
  swapFree: number;
  cpuModel: string;
  cpuThreads: number;
  cpuUsage: number | null;
}
export interface JournalErrors {
  total: number;
  capped: boolean;
  top: { source: string; count: number }[];
}

// What the Summary shows. Each piece is put in place as soon as it arrives, so
// a slow one (the journal) never leaves the others blank. A piece that failed
// stays null. The services and the timers live in their own stores.
export interface SummaryData {
  overview: Overview | null;
  system: SystemInfo | null;
  session: string;
  journal: JournalErrors | null;
}

export const summary = writable<SummaryData>({ overview: null, system: null, session: "", journal: null });
let loadedAt = 0;

export const summaryIsFresh = () => Date.now() - loadedAt < 60_000;

const part = <T>(promise: Promise<T>): Promise<T | null> => promise.catch((error) => (console.error("Summary piece failed", error), null));

export async function loadSummary() {
  const keep = <K extends keyof SummaryData>(key: K) => (value: SummaryData[K] | null) =>
    summary.update((s) => ({ ...s, [key]: value ?? s[key] }));
  await Promise.all([
    part(invoke<Overview>("get_overview")).then(keep("overview")),
    part(invoke<SystemInfo>("get_system_info")).then(keep("system")),
    part(invoke<JournalErrors>("get_journal_errors")).then(keep("journal")),
    part(readEnvironment()).then((env) => summary.update((s) => ({ ...s, session: sessionLabel(env) || s.session }))),
    part(loadServices(true)),
    part(loadTimers(true)),
    part(loadHistory()),
    part(loadBootHistory()),
  ]);
  loadedAt = Date.now();
}

export const summaryHasData = () => get(summary).overview !== null;

// 850 -> "0.9 s", 63200 -> "1 min 3.2 s"
export function formatDuration(ms: number): string {
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  const minutes = Math.floor(ms / 60_000);
  return `${minutes} min ${((ms - minutes * 60_000) / 1000).toFixed(1)} s`;
}
