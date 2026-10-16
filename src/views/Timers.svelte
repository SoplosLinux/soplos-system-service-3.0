<script lang="ts">
  import { onMount } from "svelte";
  import { _, locale } from "svelte-i18n";
  import { Search, X, ChevronUp, ChevronDown, Clock } from "lucide-svelte";
  import { timers, loadTimers, FREQUENT_SECS, type TimerInfo } from "../lib/timers";
  import { runAction, type Action, type Scope } from "../lib/services";
  import { formatInterval, formatRelativeTime } from "../lib/format";
  import { busy, reloadTick, toast } from "../lib/ui";
  import Modal from "../components/Modal.svelte";

  type SortKey = "name" | "next" | "last" | "frequency";
  const COLUMNS: { key: SortKey | null; label: string; cls: string }[] = [
    { key: "name", label: "timer", cls: "" },
    { key: null, label: "unit", cls: "w-[22%]" },
    { key: "next", label: "next", cls: "w-[200px]" },
    { key: "last", label: "last", cls: "w-[110px]" },
    { key: "frequency", label: "freq", cls: "w-[120px]" },
    { key: null, label: "", cls: "w-[64px]" },
  ];

  let query = "";
  let sortKey: SortKey = "next";
  let sortAsc = true;
  let loaded = false;
  let failedToRead = false;
  let acting = false;
  let pending: TimerInfo | null = null;

  async function load(force: boolean) {
    busy.set(true);
    try {
      await loadTimers(force);
      failedToRead = false;
    } catch (error) {
      console.error("Failed to list timers", error);
      failedToRead = $timers.length === 0;
    } finally {
      loaded = true;
      busy.set(false);
    }
  }
  onMount(() => load(false));

  // Reload (F5 or the hero button) reads the list again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    load(true);
  }

  // Everything the list depends on is passed in, so it is recomputed whenever
  // the search or the sort changes. Timers with no value always go last.
  function visibleRows(list: TimerInfo[], text: string, key: SortKey, asc: boolean): TimerInfo[] {
    const q = text.trim().toLowerCase();
    const sign = asc ? 1 : -1;
    const value = (t: TimerInfo): string | number | null =>
      key === "name" ? t.name : key === "next" ? t.nextUnix : key === "last" ? t.lastUnix : t.periodSecs;
    return list
      .filter((t) => !q || t.name.toLowerCase().includes(q) || t.unit.toLowerCase().includes(q) || t.description.toLowerCase().includes(q))
      .sort((a, b) => {
        const [x, y] = [value(a), value(b)];
        if (x === null || y === null) return x === y ? 0 : x === null ? 1 : -1;
        return sign * (typeof x === "string" ? x.localeCompare(String(y)) : x - Number(y));
      });
  }

  function sortBy(key: SortKey) {
    sortAsc = sortKey === key ? !sortAsc : true;
    sortKey = key;
  }

  $: rows = visibleRows($timers, query, sortKey, sortAsc);

  $: every = (secs: number) => $_("timers.every", { values: { interval: formatInterval(secs, $locale ?? "en") } });
  $: frequency = (t: TimerInfo) => {
    if (t.kind === "boot") return $_("timers.afterBoot");
    const p = t.periodSecs;
    if (p === null) return "—";
    if (p >= 28 * 86400) return $_("timers.monthly");
    if (Math.abs(p - 604800) < 3600) return $_("timers.weekly");
    if (Math.abs(p - 86400) < 60) return $_("timers.daily");
    return every(p);
  };
  const isFrequent = (t: TimerInfo) => t.periodSecs !== null && t.periodSecs <= FREQUENT_SECS;

  $: absolute = (unix: number) =>
    new Date(unix * 1000).toLocaleString($locale ?? undefined, { weekday: "short", day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
  $: relative = (unix: number) => formatRelativeTime(unix, $locale ?? "en");
  $: bootLabel = (state: string) => (state ? $_(`services.boots.${state}`, { default: state }) : "—");

  // Both are immediate: the timer starts or stops now, and keeps that after a reboot.
  // Disabling asks first; enabling does not.
  function request(t: TimerInfo) {
    if (t.enabled === "disabled") perform(t.name, "enable-now", t.scope);
    else pending = t;
  }

  async function perform(unit: string, action: Action, scope: Scope) {
    pending = null;
    acting = true;
    busy.set(true);
    try {
      const result = await runAction(unit, action, scope, "timers");
      if (result.ok) toast($_(`services.done.${action}`, { values: { unit } }));
      else toast(`${$_("services.failedTo", { values: { action: $_(`services.actions.${action}`).toLowerCase(), unit } })}${result.message ? `: ${result.message}` : ""}`, 8000);
      await loadTimers(true);
    } catch (error) {
      toast(error === "cancelled" ? $_("services.cancelled") : String(error), 6000);
    } finally {
      acting = false;
      busy.set(false);
    }
  }
</script>

<!-- Search stays put; only the table scrolls. -->
<div class="flex min-h-0 flex-1 flex-col gap-3">
  <div class="flex shrink-0 flex-wrap items-center gap-2">
    <span class="text-[11px] text-text-muted">{$_("timers.shown", { values: { shown: rows.length, total: $timers.length } })}</span>
    <label class="ml-auto flex w-[260px] items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2 py-1.5 text-text-muted">
      <Search size={13} />
      <input bind:value={query} placeholder={$_("timers.search")} class="min-w-0 flex-1 bg-transparent text-text-bright outline-none" />
      {#if query}
        <button class="grid h-4 w-4 shrink-0 place-items-center rounded-full text-text-muted hover:text-text-bright" title={$_("common.clear")} aria-label={$_("common.clear")} on:click={() => (query = "")}><X size={13} /></button>
      {/if}
    </label>
  </div>

  {#if failedToRead}
    <p class="py-16 text-center text-text-muted">{$_("timers.error")}</p>
  {:else if !loaded && $timers.length === 0}
    <p class="py-16 text-center text-text-muted">{$_("timers.loading")}</p>
  {:else}
    <div class="content-scroll min-h-0 flex-1 overflow-y-auto rounded-xl border border-border bg-surface pr-3">
      <table class="w-full table-fixed border-collapse">
        <thead>
          <tr class="text-left text-[10.5px] tracking-[0.06em] text-text-muted uppercase">
            {#each COLUMNS as c}
              <th class="sticky top-0 z-10 border-b border-border bg-surface p-0 font-medium {c.cls}" aria-sort={c.key && sortKey === c.key ? (sortAsc ? "ascending" : "descending") : "none"}>
                {#if c.key}
                  {@const key = c.key}
                  <button class="flex w-full items-center gap-1 px-2 py-1.5 text-left uppercase hover:text-text-bright {sortKey === key ? 'text-primary' : ''}" on:click={() => sortBy(key)}>
                    {$_(`timers.cols.${c.label}`)}
                    {#if sortKey === key}<svelte:component this={sortAsc ? ChevronUp : ChevronDown} size={12} />{/if}
                  </button>
                {:else if c.label}
                  <span class="block px-2 py-1.5">{$_(`timers.cols.${c.label}`)}</span>
                {/if}
              </th>
            {/each}
          </tr>
        </thead>
        <tbody>
          {#each rows as t (`${t.scope}:${t.name}`)}
            <tr class="hover:bg-surface-2" title={t.schedule}>
              <td class="border-b border-border px-2 py-2">
                <div class="flex items-center gap-2.5">
                  <div class="grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-surface-2 text-text-muted"><Clock size={14} /></div>
                  <div class="min-w-0">
                    <div class="flex items-center gap-1.5">
                      <b class="truncate text-text-bright" title={t.name}>{t.name}</b>
                      {#if t.scope === "user"}<span class="shrink-0 rounded border border-border px-1 text-[9.5px] text-text-muted">{$_("services.userTag")}</span>{/if}
                    </div>
                    {#if t.description}<span class="block truncate text-[11px] text-text-muted">{t.description}</span>{/if}
                  </div>
                </div>
              </td>
              <td class="truncate border-b border-border px-2 py-2 text-text-muted" title={t.unit}>{t.unit || "—"}</td>
              <td class="border-b border-border px-2 py-2">
                {#if t.nextUnix}
                  {absolute(t.nextUnix)} <span class="text-text-muted">({relative(t.nextUnix)})</span>
                {:else}
                  <span class="text-text-muted">—</span>
                {/if}
              </td>
              <td class="border-b border-border px-2 py-2 text-text-muted">{t.lastUnix ? relative(t.lastUnix) : $_("timers.never")}</td>
              <td class="border-b border-border px-2 py-2">
                {#if isFrequent(t)}
                  <span class="rounded-full bg-warning/15 px-2 py-px text-[10.5px] font-semibold text-warning" title={$_("timers.frequentHint")}>{frequency(t)}</span>
                {:else}
                  {frequency(t)}
                {/if}
              </td>
              <td class="border-b border-border px-2 py-2">
                {#if t.enabled === "enabled" || t.enabled === "disabled"}
                  <button
                    role="switch"
                    aria-checked={t.enabled === "enabled"}
                    aria-label={bootLabel(t.enabled)}
                    title={bootLabel(t.enabled)}
                    disabled={acting}
                    class="relative h-[17px] w-[30px] rounded-full border disabled:opacity-40 {t.enabled === 'enabled' ? 'border-primary bg-primary/30' : 'border-border bg-surface-2'}"
                    on:click={() => request(t)}
                  >
                    <span class="absolute top-[2px] h-[11px] w-[11px] rounded-full transition-all {t.enabled === 'enabled' ? 'left-[15px] bg-primary' : 'left-[2px] bg-text-muted'}"></span>
                  </button>
                {:else}
                  <span class="text-[10.5px] text-text-muted">{bootLabel(t.enabled)}</span>
                {/if}
              </td>
            </tr>
          {:else}
            <tr><td colspan="6" class="p-[18px] text-center text-text-muted">{$_("timers.empty")}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</div>

{#if pending}
  <Modal
    variant="danger"
    title={$_("services.confirmTitle")}
    confirmLabel={$_("services.actions.disable-now")}
    onClose={() => (pending = null)}
    onConfirm={() => pending && perform(pending.name, "disable-now", pending.scope)}
  >
    {$_("timers.confirmDisable", { values: { unit: pending.name } })}
  </Modal>
{/if}
