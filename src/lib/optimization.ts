import { writable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";
import type { Scope } from "./services";

// Mirrors src-tauri/src/commands/optimization.rs.
export interface FindingUnit {
  name: string;
  active: string;
  enabled: string;
  ramBytes: number | null;
  bootMs: number | null;
}
export interface Finding {
  id: string;
  category: "hardware" | "unused" | "boot" | "maintenance";
  risk: "safe" | "review";
  action: "disable-now" | "enable-now";
  facts: Record<string, string>;
  units: FindingUnit[];
  ramBytes: number;
  bootMs: number;
}
export interface Candidate {
  name: string;
  description: string;
  package: string;
  active: string;
  enabled: string;
  ramBytes: number | null;
  cpuMs: number | null;
  bootMs: number | null;
  onDemand: boolean;
  scope: Scope;
}
export interface Coverage {
  total: number;
  system: number;
  idle: number;
  needed: number;
  cheap: number;
}
export interface Scan {
  coverage: Coverage;
  candidates: Candidate[];
  findings: Finding[];
  checked: string[];
}

export const scan = writable<Scan | null>(null);
let scannedAt = 0;

// The scan is repeated only when more than a minute old, or when forced.
export async function loadScan(force = false) {
  if (!force && Date.now() - scannedAt < 60_000) return;
  scan.set(await invoke<Scan>("scan_optimization"));
  scannedAt = Date.now();
}
