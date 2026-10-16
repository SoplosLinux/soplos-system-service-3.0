<script lang="ts">
  import { onMount } from "svelte";
  import { _, locale } from "svelte-i18n";
  import { Search, X } from "lucide-svelte";
  import { history, loadHistory, canUndo, undoSteps, undoEntry, when, type HistoryEntry } from "../lib/history";
  import { loadServices } from "../lib/services";
  import { loadTimers } from "../lib/timers";
  import { busy, reloadTick, toast } from "../lib/ui";
  import Modal from "../components/Modal.svelte";

  let query = "";
  let loaded = false;
  let failedToRead = false;
  let acting = false;
  let pending: HistoryEntry | null = null;

  async function load() {
    busy.set(true);
    try {
      await loadHistory();
      failedToRead = false;
    } catch (error) {
      console.error("Failed to read the history", error);
      failedToRead = $history.length === 0;
    } finally {
      loaded = true;
      busy.set(false);
    }
  }
  onMount(load);

  // Reload (F5 or the hero button) reads the history again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    load();
  }

  // What the entry did, in words: the action, or the group it belongs to.
  $: actionText = (e: HistoryEntry) => {
    if (e.source === "optimization") return $_("history.optimization", { values: { count: e.steps.length } });
    const label = $_(`services.actions.${e.steps[0].action}`);
    return e.source === "undo" ? `${$_("history.undo")} · ${label.toLowerCase()}` : label;
  };
  const unitsText = (e: HistoryEntry) => {
    const names = [...new Set(e.steps.map((s) => s.unit))];
    return names.length > 2 ? `${names.slice(0, 2).join(", ")}, …` : names.join(", ");
  };
  const failureOf = (e: HistoryEntry) => e.steps.find((s) => !s.ok && s.message)?.message ?? "";

  $: rows = $history.filter((e) => {
    const q = query.trim().toLowerCase();
    return !q || e.steps.some((s) => s.unit.toLowerCase().includes(q)) || actionText(e).toLowerCase().includes(q);
  });
  const PILL: Record<string, string> = { ok: "bg-success/15 text-success", partial: "bg-warning/15 text-warning", failed: "bg-danger/15 text-danger", cancelled: "bg-text-muted/15 text-text-muted" };

  async function undo(e: HistoryEntry) {
    pending = null;
    acting = true;
    busy.set(true);
    try {
      const results = await undoEntry(e.id);
      const failed = results.find((r) => !r.ok);
      toast(failed ? `${$_("history.undoFailed")}${failed.message ? `: ${failed.message}` : ""}` : $_("history.undoDone"), failed ? 8000 : 3000);
    } catch (error) {
      toast(error === "cancelled" ? $_("services.cancelled") : String(error), 6000);
    } finally {
      await Promise.all([loadHistory(), loadServices(true).catch(() => {}), loadTimers(true).catch(() => {})]);
      acting = false;
      busy.set(false);
    }
  }
</script>

<!-- The search stays put; only the table scrolls. -->
<div class="flex min-h-0 flex-1 flex-col gap-3">
  <div class="flex shrink-0 flex-wrap items-center gap-2">
    <span class="text-[11px] text-text-muted">{$_("history.shown", { values: { shown: rows.length, total: $history.length } })}</span>
    <label class="ml-auto flex w-[260px] items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2 py-1.5 text-text-muted">
      <Search size={13} />
      <input bind:value={query} placeholder={$_("history.search")} class="min-w-0 flex-1 bg-transparent text-text-bright outline-none" />
      {#if query}
        <button class="grid h-4 w-4 shrink-0 place-items-center rounded-full hover:text-text-bright" title={$_("common.clear")} aria-label={$_("common.clear")} on:click={() => (query = "")}><X size={13} /></button>
      {/if}
    </label>
  </div>

  {#if failedToRead}
    <p class="py-16 text-center text-text-muted">{$_("history.error")}</p>
  {:else if !loaded}
    <p class="py-16 text-center text-text-muted">{$_("history.loading")}</p>
  {:else}
    <div class="content-scroll min-h-0 flex-1 overflow-y-auto rounded-xl border border-border bg-surface pr-3">
      <table class="w-full table-fixed border-collapse">
        <thead>
          <tr class="text-left text-[10.5px] tracking-[0.06em] text-text-muted uppercase">
            <th class="sticky top-0 z-10 w-[150px] border-b border-border bg-surface px-3 py-1.5 font-medium">{$_("history.cols.date")}</th>
            <th class="sticky top-0 z-10 w-[220px] border-b border-border bg-surface px-3 py-1.5 font-medium">{$_("history.cols.action")}</th>
            <th class="sticky top-0 z-10 border-b border-border bg-surface px-3 py-1.5 font-medium">{$_("history.cols.unit")}</th>
            <th class="sticky top-0 z-10 w-[120px] border-b border-border bg-surface px-3 py-1.5 font-medium">{$_("history.cols.result")}</th>
            <th class="sticky top-0 z-10 w-[110px] border-b border-border bg-surface"></th>
          </tr>
        </thead>
        <tbody>
          {#each rows as e (e.id)}
            <tr class="hover:bg-surface-2">
              <td class="border-b border-border px-3 py-2 text-text-muted">{when(e.atUnix, $locale ?? "en", $_("history.today"), $_("history.yesterday"))}</td>
              <td class="truncate border-b border-border px-3 py-2">{actionText(e)}</td>
              <td class="truncate border-b border-border px-3 py-2 font-semibold text-text-bright" title={e.steps.map((s) => s.unit).join(", ")}>{unitsText(e)}</td>
              <td class="border-b border-border px-3 py-2">
                <span class="rounded-full px-2 py-px text-[10.5px] font-semibold {PILL[e.result]}" title={failureOf(e)}>{$_(`history.results.${e.result}`)}</span>
              </td>
              <td class="border-b border-border px-3 py-2 text-right">
                {#if canUndo(e)}
                  <button class="rounded-md border border-border bg-surface-2 px-2.5 py-0.5 text-text-bright hover:border-primary disabled:opacity-40" disabled={acting} on:click={() => (pending = e)}>{$_("history.undo")}</button>
                {:else if e.undone}
                  <span class="text-[11px] text-text-muted">{$_("history.undone")}</span>
                {/if}
              </td>
            </tr>
          {:else}
            <tr><td colspan="5" class="p-[18px] text-center text-text-muted">{$_("history.empty")}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    <p class="shrink-0 border-l-2 border-primary bg-primary/5 px-2.5 py-2 text-[11px] text-text-muted">{$_("history.note")}</p>
  {/if}
</div>

{#if pending}
  <Modal variant="confirm" title={$_("history.confirmTitle")} confirmLabel={$_("history.undo")} onClose={() => (pending = null)} onConfirm={() => pending && undo(pending)}>
    <p>{$_("history.confirmBody")}</p>
    <ul class="mt-2 list-disc pl-5">
      {#each undoSteps(pending) as s}<li>{s.unit} <span class="text-text-muted">({$_(`services.actions.${s.action}`).toLowerCase()})</span></li>{/each}
    </ul>
  </Modal>
{/if}
