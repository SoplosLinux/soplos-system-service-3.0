import { writable } from "svelte/store";
import { invoke } from "@tauri-apps/api/core";

// Mirrors src-tauri/src/commands/services.rs.
// Whose systemd a unit belongs to: the system's (root) or the user's own.
export type Scope = "system" | "user";

export interface ServiceInfo {
  scope: Scope;
  name: string;
  description: string;
  active: string;
  sub: string;
  enabled: string;
  memoryBytes: number | null;
  protected: boolean;
}
export interface ServiceDetails {
  // The autostart entry of the user this unit is made from, if it is one (its file name).
  autostartEntry: string;
  mainPid: number;
  memoryBytes: number | null;
  sinceUnix: number | null;
  fragmentPath: string;
  package: string;
  requires: string[];
  wantedBy: string[];
  status: string;
}

export const services = writable<ServiceInfo[]>([]);

// Two scopes can hold a unit of the same name, so a service is identified by
// "scope:name".
export const keyOf = (s: { scope: Scope; name: string }) => `${s.scope}:${s.name}`;
export const splitKey = (key: string): { scope: Scope; name: string } => {
  const i = key.indexOf(":");
  return { scope: key.slice(0, i) as Scope, name: key.slice(i + 1) };
};

// The service open in the detail (by key); kept when the user visits another section.
export const selectedService = writable<string | null>(null);
let loadedAt = 0;

// The list is read again only when it is more than a minute old, or when forced.
export async function loadServices(force = false) {
  if (!force && Date.now() - loadedAt < 60_000) return;
  services.set(await invoke<ServiceInfo[]>("list_services"));
  loadedAt = Date.now();
}

export const readDetails = (unit: string, scope: Scope = "system") => invoke<ServiceDetails>("service_details", { unit, scope });

export type Action = "start" | "stop" | "restart" | "enable" | "disable" | "enable-now" | "disable-now" | "package-reinstall" | "package-install" | "dpkg-configure" | "apt-fix-broken" | "remove-link" | "remove-autostart" | "add-journal-group";
export interface ActionResult {
  ok: boolean;
  // systemctl's own reason when it failed.
  message: string;
}

// Rejects with "cancelled" when the password dialog was dismissed.
// A system unit asks for the password (pkexec); a user's own does not. `source`
// says which section made the change, for the history.
export type Source = "services" | "timers" | "optimization" | "diagnosis" | "boot";
export const runAction = (unit: string, action: Action, scope: Scope = "system", source: Source = "services") =>
  invoke<ActionResult>(scope === "user" ? "run_user_action" : "run_action", { unit, action, source });

// Several steps in one pkexec call: one password for all of them.
export interface Step {
  unit: string;
  action: Action;
}
export const runActions = (steps: Step[], source: Source = "services") => invoke<ActionResult[]>("run_actions", { steps, source });
