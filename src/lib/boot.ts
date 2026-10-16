import { writable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import type { BootPart } from "./overview";

// Mirrors src-tauri/src/commands/boot.rs.
export interface BootAnalysis {
  time: { totalMs: number; parts: BootPart[] } | null;
  slowest: { name: string; timeMs: number }[];
  chain: { name: string; atMs: number; tookMs: number | null }[];
}

export const boot = writable<BootAnalysis | null>(null);
let loadedAt = 0;

// The boot does not change until the next restart: read again only when more
// than a minute old, or when forced.
export async function loadBoot(force = false) {
  if (!force && Date.now() - loadedAt < 60_000) return;
  boot.set(await invoke<BootAnalysis>("boot_analysis"));
  loadedAt = Date.now();
}

// Mirrors src-tauri/src/commands/boot.rs: how long each earlier boot took, as
// systemd logged it. Oldest first.
export interface BootRecord {
  atUnix: number;
  totalMs: number;
  parts: BootPart[];
  current: boolean;
}

export const bootHistory = writable<BootRecord[]>([]);
export const loadBootHistory = async () => bootHistory.set(await invoke<BootRecord[]>("boot_history"));

// Average, best and worst of a set of boots.
export function bootStats(records: BootRecord[]) {
  const totals = records.map((r) => r.totalMs);
  return { average: totals.reduce((a, b) => a + b, 0) / Math.max(1, totals.length), best: Math.min(...totals), worst: Math.max(...totals) };
}
