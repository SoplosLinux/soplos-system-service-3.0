<script lang="ts">
  // Bordered panel with a small uppercase title, the base of every section.
  export let title = "";
</script>

<div class="flex min-w-0 flex-col rounded-xl border border-border bg-surface p-3.5">
  {#if title || $$slots.title}
    <h3 class="mb-2.5 flex items-center gap-1.5 text-[11px] font-semibold tracking-[0.07em] text-text-muted uppercase">
      {title}<slot name="title" />
    </h3>
  {/if}
  <div class="flex min-h-0 flex-1 flex-col"><slot /></div>
</div>
