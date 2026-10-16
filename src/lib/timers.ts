import { writable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import type { Scope } from "./services";

// Mirrors src-tauri/src/commands/timers.rs.
export interface TimerInfo {
  name: string;
  description: string;
  unit: string;
  active: string;
  enabled: string;
  nextUnix: number | null;
  lastUnix: number | null;
  schedule: string;
  kind: "calendar" | "interval" | "boot" | "unknown";
  periodSecs: number | null;
  scope: Scope;
}

export const timers = writable<TimerInfo[]>([]);
let loadedAt = 0;

// Read again only when more than a minute old, or when forced.
export async function loadTimers(force = false) {
  if (!force && Date.now() - loadedAt < 60_000) return;
  timers.set(await invoke<TimerInfo[]>("list_timers"));
  loadedAt = Date.now();
}

// A timer that fires every five minutes or less is worth a warning: it keeps
// waking the machine.
export const FREQUENT_SECS = 300;
