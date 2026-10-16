import { invoke } from "@tauri-apps/api/core";

// Mirrors src-tauri/src/commands/environment.rs.
export interface EnvironmentInfo {
  desktopEnvironment: string;
  displayProtocol: string;
}

const DESKTOPS: Record<string, string> = { gnome: "GNOME", kde: "Plasma", xfce: "Xfce" };
const PROTOCOLS: Record<string, string> = { wayland: "Wayland", x11: "X11" };

export const readEnvironment = () => invoke<EnvironmentInfo>("get_environment_info");

// "Xfce · X11", or an empty string when neither is known.
export function sessionLabel(env: EnvironmentInfo | null): string {
  if (!env) return "";
  return [DESKTOPS[env.desktopEnvironment], PROTOCOLS[env.displayProtocol]].filter(Boolean).join(" · ");
}
