// Svelte action: focuses the element when it mounts (when `enabled`), so
// Enter presses that button right away.
export function autofocus(node: HTMLElement, enabled = true) {
  if (enabled) node.focus();
}
