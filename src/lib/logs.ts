import { writable } from "svelte/store";
import type { Scope } from "./services";

// Mirrors src-tauri/src/commands/logs.rs.
export interface LogLine {
  tsMs: number;
  priority: number;
  source: string;
  message: string;
}

export type LogRange = "boot" | "day" | "week";

// The filters of the Logs section. Kept here so coming back to it finds what
// was there, and so another section (Services) can open it on one service.
export const logsState = writable<{ unit: string; scope: Scope | null; priority: number; range: LogRange; text: string }>({
  unit: "",
  // Set when another section opens a user's service; otherwise found from the name.
  scope: null,
  priority: 4,
  range: "day",
  text: "",
});
