import { writable } from "svelte/store";

// Goes up each time the user reloads (F5 or the hero button); the section on
// screen measures its data again.
export const reloadTick = writable(0);

// True while the section on screen is measuring, so the reload button can show it.
export const busy = writable(false);

// Dialogs open right now. The keyboard shortcuts stay quiet while one is
// open, so nothing reloads or quits behind a confirmation.
export const modalDepth = writable(0);

export const toastMessage = writable<string | null>(null);
let toastTimer: ReturnType<typeof setTimeout> | undefined;

export function toast(message: string, ms = 2800) {
  toastMessage.set(message);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => toastMessage.set(null), ms);
}

// Whether the notes panel is shown next to the page. Off on every launch; the
// Notes button in the hero (or Ctrl+I) toggles it.
export const showNotes = writable(false);
