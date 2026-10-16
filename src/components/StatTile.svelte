<script lang="ts">
  import type { ComponentType } from "svelte";

  // A figure with an icon: the summary row at the top of a section.
  export let icon: ComponentType;
  export let tone: "primary" | "success" | "warning" | "danger" | "neutral" = "primary";
  export let value: string | number;
  export let label: string;

  const tones = {
    primary: "bg-primary/15 text-primary",
    success: "bg-success/15 text-success",
    warning: "bg-warning/15 text-warning",
    danger: "bg-danger/15 text-danger",
    neutral: "bg-surface-2 text-text-muted",
  };
</script>

<div class="flex items-center gap-3 rounded-xl border border-border bg-surface px-3.5 py-3">
  <div class="grid h-9 w-9 shrink-0 place-items-center rounded-[10px] {tones[tone]}"><svelte:component this={icon} size={16} /></div>
  <div class="min-w-0">
    <b class="block text-[20px] leading-none text-text-bright">{value}</b>
    <small class="mt-1 block text-[11px] text-text-muted">{label}</small>
  </div>
</div>
