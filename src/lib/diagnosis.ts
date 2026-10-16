import { invoke } from "@tauri-apps/api/core";
import type { Step } from "./services";

// Mirrors src-tauri/src/commands/diagnosis.rs.
export interface Reason {
  code: string;
  params: Record<string, string>;
}
export interface Fix {
  kind: "reinstall" | "restart" | "disable" | "enable" | "configure" | "fix-broken" | "install" | "remove-links" | "remove-autostart";
  target: string;
  // system asks for the password; user is the user's own files and units.
  scope: "system" | "user";
  steps: Step[];
}
export interface Finding {
  id: string;
  subject: "unit" | "program" | "system";
  name: string;
  kind: "repairable" | "failing" | "observed" | "ordinary";
  count: number;
  firstUnix: number | null;
  lastUnix: number | null;
  thisBoot: boolean;
  boots: number;
  samples: string[];
  context: string[];
  reasons: Reason[];
  fixes: Fix[];
}

export type DiagnosisRange = "boot" | "day" | "week";

export const diagnose = (range: DiagnosisRange) => invoke<Finding[]>("diagnose", { range });
