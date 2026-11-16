<script lang="ts">
  import { onMount } from "svelte";
  import { _, locale } from "svelte-i18n";
  import { Clock, Cpu, Power, Settings, HardDrive, Zap, UserPlus, RotateCcw } from "lucide-svelte";
  import { boot, loadBoot, bootHistory, loadBootHistory, bootStats, journalAccess, loadJournalAccess } from "../lib/boot";
  import { runAction } from "../lib/services";
  import { timers, loadTimers, FREQUENT_SECS } from "../lib/timers";
  import { formatDuration } from "../lib/overview";
  import { formatInterval } from "../lib/format";
  import { busy, reloadTick, toast } from "../lib/ui";
  import Card from "../components/Card.svelte";
  import StatTile from "../components/StatTile.svelte";

  let failedToRead = false;
  let grown = false;

  async function load(force: boolean) {
    busy.set(true);
    try {
      await Promise.all([loadBoot(force), loadBootHistory().catch(() => {}), loadJournalAccess().catch(() => {}), loadTimers(force).catch(() => {})]);
      failedToRead = false;
    } catch (error) {
      console.error("Failed to read the boot", error);
      failedToRead = $boot === null;
    } finally {
      busy.set(false);
      // Two frames, so the browser draws the empty bars before they grow.
      requestAnimationFrame(() => requestAnimationFrame(() => (grown = true)));
    }
  }
  onMount(() => load(false));

  // Without the journal group only this session's own entries are readable,
  // so the earlier boots are missing. One password adds the user; it counts
  // from the next login.
  let granting = false;
  async function grantJournal() {
    const user = $journalAccess?.user;
    if (!user || granting) return;
    granting = true;
    try {
      const result = await runAction(user, "add-journal-group", "system", "boot");
      if (result.ok) {
        toast($_("boot.access.done"), 8000);
        await loadJournalAccess().catch(() => {});
      } else {
        toast($_("boot.access.failed", { values: { reason: result.message } }), 8000);
      }
    } catch (error) {
      toast(error === "cancelled" ? $_("services.cancelled") : String(error), 6000);
    } finally {
      granting = false;
    }
  }

  // Reload (F5 or the hero button) reads everything again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    load(true);
  }

  // The heavier a phase of the boot, the redder: green below a quarter of the
  // total, orange from a quarter, red from half.
  const toneOf = (share: number) => (share >= 0.5 ? "danger" : share >= 0.25 ? "warning" : "success");
  const PHASE_ICON = { firmware: Cpu, loader: Power, kernel: Settings, initrd: HardDrive, userspace: Zap };

  // A unit that took 3 s or more is slow; 1 s or more is worth a look.
  const barColor = (ms: number) => (ms >= 3000 ? "bg-danger" : ms >= 1000 ? "bg-warning" : "bg-primary");

  $: time = $boot?.time ?? null;
  $: records = $bootHistory;
  $: stats = records.length ? bootStats(records) : null;
  $: tallest = Math.max(1, ...records.map((r) => r.totalMs));
  $: stamp = (unix: number) => new Date(unix * 1000).toLocaleString($locale ?? undefined, { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });
  $: slowestMax = Math.max(1, ...($boot?.slowest ?? []).map((s) => s.timeMs));
  $: frequent = $timers.filter((t) => t.periodSecs !== null && t.periodSecs <= FREQUENT_SECS).sort((a, b) => (a.periodSecs ?? 0) - (b.periodSecs ?? 0));
  $: every = (secs: number) => $_("timers.every", { values: { interval: formatInterval(secs, $locale ?? "en") } });
  $: at = (ms: number) => `@ ${formatDuration(ms)}`;
</script>

{#if failedToRead}
  <p class="py-16 text-center text-text-muted">{$_("boot.error")}</p>
{:else if !$boot}
  <p class="py-16 text-center text-text-muted">{$_("boot.loading")}</p>
{:else}
  <div class="flex flex-col gap-3">
    {#if time}
      <div class="grid gap-3" style="grid-template-columns: repeat({time.parts.length + 1}, minmax(0, 1fr))">
        <StatTile icon={Clock} tone="primary" value={formatDuration(time.totalMs)} label={$_("boot.total")} />
        {#each time.parts as p}
          <StatTile icon={PHASE_ICON[p.kind]} tone={toneOf(p.ms / time.totalMs)} value={formatDuration(p.ms)} label={$_(`overview.parts.${p.kind}`)} />
        {/each}
      </div>
    {:else}
      <Card><p class="py-4 text-center text-text-muted">{$_("boot.unavailable")}</p></Card>
    {/if}

    <Card title={$_("boot.history")}>
      {#if records.length > 1 && stats}
        <div class="flex items-end gap-[3px]" style="height: 96px">
          {#each records as r, i}
            <div
              class="flex-1 rounded-t-sm transition-[height] duration-700 ease-out motion-reduce:transition-none {r.current ? 'bg-primary' : 'bg-primary/40'}"
              style="height: {grown ? Math.max(4, (r.totalMs / tallest) * 100) : 0}%; transition-delay: {i * 20}ms"
              title="{stamp(r.atUnix)} · {formatDuration(r.totalMs)}{r.current ? ' · ' + $_('boot.thisBoot') : ''}"
            ></div>
          {/each}
        </div>
        <div class="mt-1.5 flex justify-between text-[10.5px] text-text-muted"><span>{stamp(records[0].atUnix)}</span><span>{stamp(records[records.length - 1].atUnix)}</span></div>
        <div class="mt-2.5 flex flex-wrap gap-x-6 gap-y-1">
          <span class="text-text-muted">{$_("boot.average")} <b class="text-text-bright">{formatDuration(stats.average)}</b></span>
          <span class="text-text-muted">{$_("boot.best")} <b class="text-success">{formatDuration(stats.best)}</b></span>
          <span class="text-text-muted">{$_("boot.worst")} <b class="text-warning">{formatDuration(stats.worst)}</b></span>
          <span class="ml-auto text-text-muted">{$_("boot.count", { values: { count: records.length } })}</span>
        </div>
      {:else if !$journalAccess || $journalAccess.granted}
        <p class="py-3 text-text-muted">{$_("boot.onlyCurrent")}</p>
      {/if}
      {#if $journalAccess && !$journalAccess.granted}
        {#if $journalAccess.pending}
          <div class="mt-2 flex items-center gap-2.5 border-l-2 border-warning bg-warning/5 px-2.5 py-2 text-[11.5px] text-text-muted">
            <RotateCcw size={14} class="shrink-0 text-warning" />
            <span>{$_("boot.access.restart")}</span>
          </div>
        {:else}
          <div class="mt-2 flex items-center gap-3 border-l-2 border-primary bg-primary/5 px-2.5 py-2">
            <span class="min-w-0 flex-1 text-[11.5px] text-text-muted">{$_("boot.access.note")}</span>
            <button class="flex shrink-0 items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2.5 py-1 text-text-bright hover:border-primary disabled:opacity-40" disabled={granting} on:click={grantJournal}><UserPlus size={13} />{$_("boot.access.grant")}</button>
          </div>
        {/if}
      {/if}
    </Card>

    <div class="grid gap-3 [grid-template-columns:minmax(0,2fr)_minmax(0,1fr)]">
      <Card title={$_("boot.slowest")}>
        {#each $boot.slowest as s, i}
          <div class="flex items-center gap-2.5 py-1">
            <span class="w-[210px] shrink-0 truncate text-text-bright" title={s.name}>{s.name}</span>
            <div class="h-1.5 flex-1 overflow-hidden rounded bg-surface-2">
              <div class="h-full rounded transition-[width] duration-700 ease-out motion-reduce:transition-none {barColor(s.timeMs)}" style="width: {grown ? (s.timeMs / slowestMax) * 100 : 0}%; transition-delay: {i * 50}ms"></div>
            </div>
            <span class="w-14 shrink-0 text-right text-text-bright">{formatDuration(s.timeMs)}</span>
          </div>
        {/each}
      </Card>

      <Card title={$_("boot.frequent")}>
        {#each frequent as t}
          <div class="flex items-center gap-2 py-1">
            <span class="min-w-0 flex-1 truncate text-text-bright" title={t.name}>{t.name}</span>
            <span class="shrink-0 rounded-full bg-warning/15 px-2 py-px text-[10.5px] font-semibold text-warning">{every(t.periodSecs ?? 0)}</span>
          </div>
        {:else}
          <p class="py-2 text-text-muted">{$_("boot.frequentNone")}</p>
        {/each}
        <p class="mt-3 border-l-2 border-primary bg-primary/5 px-2.5 py-2 text-[11px] text-text-muted">{$_("boot.frequentNote")}</p>
      </Card>
    </div>

    {#if $boot.chain.length}
      <Card title={$_("boot.chain")}>
        <p class="mb-2 text-[11px] text-text-muted">{$_("boot.chainHint")}</p>
        {#each $boot.chain as step, i}
          <div class="flex items-center gap-2.5 border-b border-border py-1.5 last:border-0">
            <span class="w-5 shrink-0 text-right text-[11px] text-text-muted">{i + 1}</span>
            <span class="min-w-0 flex-1 truncate text-text-bright" title={step.name}>{step.name}</span>
            {#if step.tookMs}<span class="shrink-0 rounded bg-surface-2 px-1.5 text-[10.5px] font-semibold {step.tookMs >= 1000 ? 'text-warning' : 'text-text-muted'}">+{formatDuration(step.tookMs)}</span>{/if}
            <span class="w-20 shrink-0 text-right text-[11px] text-text-muted">{at(step.atMs)}</span>
          </div>
        {/each}
      </Card>
    {/if}
  </div>
{/if}
