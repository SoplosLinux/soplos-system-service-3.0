<script lang="ts">
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { _ } from "svelte-i18n";
  import { HelpCircle, ShieldAlert } from "lucide-svelte";
  import { modalDepth } from "../lib/ui";
  import { autofocus } from "../lib/autofocus";

  // Confirmation dialog. "danger" paints the icon and the confirm button red,
  // and puts the focus on Cancel so a stray Enter never confirms it.
  export let variant: "confirm" | "danger" = "confirm";
  export let title = "";
  export let confirmLabel: string;
  export let onClose: () => void;
  export let onConfirm: () => void;

  onMount(() => {
    modalDepth.update((n) => n + 1);
    return () => modalDepth.update((n) => Math.max(0, n - 1));
  });

  $: danger = variant === "danger";
</script>

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4"
  role="button"
  tabindex="-1"
  transition:fade|global={{ duration: 120 }}
  on:click={onClose}
  on:keydown={(e) => e.key === "Escape" && onClose()}
>
  <div
    class="flex max-h-[85vh] w-full max-w-[440px] flex-col overflow-hidden rounded-xl border border-border bg-surface shadow-2xl"
    role="presentation"
    transition:scale|global={{ duration: 140, start: 0.96 }}
    on:click|stopPropagation
  >
    <div class="flex items-start gap-3 px-5 pb-3 pt-5">
      <div class="grid h-9 w-9 shrink-0 place-items-center rounded-full {danger ? 'bg-danger/15 text-danger' : 'bg-primary/15 text-primary'}">
        <svelte:component this={danger ? ShieldAlert : HelpCircle} size={19} />
      </div>
      <h3 class="min-w-0 flex-1 pt-1 text-[1rem] font-semibold leading-snug text-text-bright">{title}</h3>
    </div>

    <div class="px-5 pb-4 text-[0.85rem] leading-relaxed text-text"><slot /></div>

    <div class="flex justify-end gap-2 border-t border-border bg-surface-2/50 px-5 py-3.5">
      <button class="rounded border border-border px-4 py-2 text-[0.85rem] text-text hover:bg-surface-2" use:autofocus={danger} on:click={onClose}>{$_("common.cancel")}</button>
      <button
        class="rounded px-5 py-2 text-[0.85rem] font-semibold text-text-bright {danger ? 'bg-danger hover:bg-danger/85' : 'bg-primary hover:bg-primary-hover'}"
        use:autofocus={!danger}
        on:click={onConfirm}
      >
        {confirmLabel}
      </button>
    </div>
  </div>
</div>
