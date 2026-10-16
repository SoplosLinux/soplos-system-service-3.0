<script lang="ts">
  import { getContext, onMount } from "svelte";
  import { _, locale } from "svelte-i18n";
  import { AlertTriangle, ShieldCheck, Clock } from "lucide-svelte";
  import { summary, loadSummary, summaryIsFresh, summaryHasData, formatDuration } from "../lib/overview";
  import { services, selectedService, keyOf, type Scope } from "../lib/services";
  import { history, when, type HistoryEntry } from "../lib/history";
  import { bootHistory, bootStats } from "../lib/boot";
  import { timers, FREQUENT_SECS } from "../lib/timers";
  import { formatBytes, formatInterval, formatRelativeTime, formatUptime } from "../lib/format";
  import { busy, reloadTick } from "../lib/ui";
  import Card from "../components/Card.svelte";
  import HealthRing from "../components/HealthRing.svelte";

  const navigate = getContext<(id: string) => void>("navigate");

  $: o = $summary.overview;
  $: sys = $summary.system;
  $: journal = $summary.journal;

  // Bars start empty and grow to their value the first time the data is
  // measured; coming back within a minute shows it already in place.
  let grown = false;
  let measured = false;
  async function measure() {
    busy.set(true);
    try {
      await loadSummary();
    } finally {
      measured = true;
      busy.set(false);
      // Two frames, so the browser draws the empty state before the growth.
      requestAnimationFrame(() => requestAnimationFrame(() => (grown = true)));
    }
  }
  onMount(() => {
    // Data already on hand (even a minute old) is shown in place at once, so the
    // bars and the ring never flash empty; a fresh measurement then updates it.
    if (summaryHasData()) grown = true;
    if (!(summaryIsFresh() && summaryHasData())) measure();
  });

  // Reload (F5 or the hero button) measures everything again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    measure();
  }

  const shade = (share: number) => (share >= 0.5 ? "bg-danger" : share >= 0.25 ? "bg-warning" : "bg-success");

  $: total = o ? o.active + o.inactive + o.failed : 0;
  $: healthy = total ? ((total - (o?.failed ?? 0)) / total) * 100 : 100;
  $: states = o
    ? [
        { label: $_("overview.active"), n: o.active, tone: "text-success" },
        { label: $_("overview.inactive"), n: o.inactive, tone: "text-text-bright" },
        { label: $_("overview.failed"), n: o.failed, tone: o.failed ? "text-danger" : "text-text-bright" },
        { label: $_("overview.enabledAtBoot"), n: o.enabled, tone: "text-text-bright" },
      ]
    : [];

  $: topMemory = [...$services].filter((s) => s.memoryBytes).sort((a, b) => (b.memoryBytes ?? 0) - (a.memoryBytes ?? 0)).slice(0, 8);
  $: memoryMax = Math.max(1, topMemory[0]?.memoryBytes ?? 1);
  $: nextTimers = $timers.filter((t) => t.nextUnix && t.active === "active").sort((a, b) => (a.nextUnix ?? 0) - (b.nextUnix ?? 0)).slice(0, 4);
  $: frequentTimers = $timers.filter((t) => t.periodSecs !== null && t.periodSecs <= FREQUENT_SECS);
  $: slowestMax = Math.max(1, ...(o?.slowest ?? []).map((s) => s.timeMs));
  $: journalMax = Math.max(1, journal?.top[0]?.count ?? 1);

  $: memUsed = sys ? sys.memTotal - sys.memAvailable : 0;
  $: swapUsed = sys ? sys.swapTotal - sys.swapFree : 0;

  const percent = (part: number, whole: number) => (whole ? Math.min(100, (part / whole) * 100) : 0);
  $: rel = (unix: number) => formatRelativeTime(unix, $locale ?? "en");
  $: every = (secs: number) => $_("timers.every", { values: { interval: formatInterval(secs, $locale ?? "en") } });

  $: bootStatsOfAll = $bootHistory.length > 1 ? bootStats($bootHistory) : null;
  $: recent = $history.slice(0, 4);
  $: recentText = (e: HistoryEntry) =>
    e.source === "optimization" ? $_("history.optimization", { values: { count: e.steps.length } }) : `${$_(`services.actions.${e.steps[0].action}`)} · ${e.steps[0].unit}`;

  function openService(name: string, scope: Scope) {
    selectedService.set(`${scope}:${name}`);
    navigate("services");
  }
</script>

{#if !o && !sys}
  <p class="py-16 text-center text-text-muted">{measured ? $_("overview.error") : $_("overview.loading")}</p>
{:else}
  <div class="flex flex-col gap-3">
    <!-- Only as tall as what needs a look. -->
    <Card title={$_("overview.attention")}>
      {#each o?.failedServices ?? [] as s}
        <div class="flex items-center gap-2.5 border-b border-border py-2 first:pt-0 last:border-0 last:pb-0">
          <div class="grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-danger/15 text-danger"><AlertTriangle size={14} /></div>
          <div class="min-w-0 flex-1">
            <b class="block truncate text-text-bright">{s.name}</b>
            <span class="block truncate text-[11px] text-text-muted">{s.description}</span>
          </div>
          {#if s.result}<span class="shrink-0 font-mono text-[11px] text-text-muted">{s.result}{s.exitStatus && s.exitStatus !== "0" ? ` · ${s.exitStatus}` : ""}</span>{/if}
          <span class="shrink-0 rounded-full bg-danger/15 px-2 py-px text-[10.5px] font-semibold text-danger">{$_("overview.failed")}</span>
          <button class="shrink-0 rounded-md border border-border bg-surface-2 px-2 py-1 text-[11px] text-text-bright hover:border-primary" on:click={() => openService(s.name, s.scope)}>{$_("tabs.services")} →</button>
        </div>
      {/each}
      {#each frequentTimers as t}
        <div class="flex items-center gap-2.5 border-b border-border py-2 first:pt-0 last:border-0 last:pb-0">
          <div class="grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-warning/15 text-warning"><Clock size={14} /></div>
          <div class="min-w-0 flex-1">
            <b class="block truncate text-text-bright">{t.name}</b>
            <span class="block truncate text-[11px] text-text-muted">{$_("overview.runsOften", { values: { interval: every(t.periodSecs ?? 0) } })}</span>
          </div>
          <button class="shrink-0 rounded-md border border-border bg-surface-2 px-2 py-1 text-[11px] text-text-bright hover:border-primary" on:click={() => navigate("timers")}>{$_("tabs.timers")} →</button>
        </div>
      {/each}
      {#if !o?.failedServices.length && !frequentTimers.length}
        <div class="flex items-center gap-2.5 text-success"><ShieldCheck size={18} />{$_("overview.allGood")}</div>
      {/if}
    </Card>

    <div class="grid gap-3 [grid-template-columns:repeat(3,minmax(0,1fr))]">
      <Card title={$_("overview.healthLabel")}>
        <button slot="title" class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => navigate("services")}>{$_("tabs.services")} →</button>
        {#if o}
          <div class="flex items-center gap-4">
            <div class="h-[104px] w-[104px] shrink-0"><HealthRing value={grown ? healthy : 0} label={$_("overview.healthLabel")} /></div>
            <div class="min-w-0 flex-1">
              {#each states as s}
                <div class="flex items-baseline justify-between gap-2 py-[3px]"><span class="truncate text-text-muted">{s.label}</span><b class={s.tone}>{s.n}</b></div>
              {/each}
            </div>
          </div>
          <p class="mt-2 text-[11px] text-text-muted">{$_("overview.healthNote")}</p>
        {/if}
      </Card>

      <Card title={$_("overview.boot")}>
        <button slot="title" class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => navigate("boot")}>{$_("tabs.boot")} →</button>
        {#if o?.boot}
          <b class="block text-[20px] leading-none text-text-bright">{formatDuration(o.boot.totalMs)}</b>
          <p class="mb-2 mt-1 text-[11px] text-text-muted">{#if bootStatsOfAll}{$_("overview.bootStats", { values: { avg: formatDuration(bootStatsOfAll.average), best: formatDuration(bootStatsOfAll.best), count: $bootHistory.length } })}{:else}&nbsp;{/if}</p>
          <div class="flex h-2.5 overflow-hidden rounded bg-surface-2">
            {#each o.boot.parts as p, i}
              <div class="h-full transition-[width] duration-700 ease-out motion-reduce:transition-none {shade(p.ms / o.boot.totalMs)}" style="width: {grown ? (p.ms / o.boot.totalMs) * 100 : 0}%; transition-delay: {i * 80}ms" title="{$_(`overview.parts.${p.kind}`)}: {formatDuration(p.ms)}"></div>
            {/each}
          </div>
          <div class="mt-2 flex flex-wrap gap-x-3 gap-y-1 text-[11px] text-text-muted">
            {#each o.boot.parts as p}
              <span class="flex items-center gap-1.5"><i class="h-2 w-2 rounded-sm {shade(p.ms / o.boot.totalMs)}"></i>{$_(`overview.parts.${p.kind}`)} <b class="text-text-bright">{formatDuration(p.ms)}</b></span>
            {/each}
          </div>
          {#if o.slowest.length}
            <p class="mb-1 mt-3 text-[11px] text-text-muted">{$_("overview.slowest")}</p>
            {#each o.slowest as s, i}
              <div class="flex items-center gap-2.5 py-0.5">
                <span class="w-[130px] shrink-0 truncate text-text-bright" title={s.name}>{s.name}</span>
                <div class="h-1.5 flex-1 overflow-hidden rounded bg-surface-2"><div class="h-full rounded bg-primary transition-[width] duration-700 ease-out motion-reduce:transition-none" style="width: {grown ? (s.timeMs / slowestMax) * 100 : 0}%; transition-delay: {i * 80}ms"></div></div>
                <span class="w-12 shrink-0 text-right text-text-muted">{formatDuration(s.timeMs)}</span>
              </div>
            {/each}
          {/if}
        {:else if o}
          <p class="py-4 text-center text-text-muted">{$_("overview.bootUnavailable")}</p>
        {/if}
      </Card>

      <Card title={$_("overview.timersTitle")}>
        <button slot="title" class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => navigate("timers")}>{$_("tabs.timers")} →</button>
        {#if $timers.length}
          <b class="mb-2 block text-[20px] leading-none text-text-bright">{$timers.length}</b>
          <p class="mb-1 text-[11px] text-text-muted">{$_("overview.nextRuns")}</p>
          {#each nextTimers as t}
            <div class="flex items-center justify-between gap-2 py-[3px]">
              <span class="min-w-0 flex-1 truncate text-text-bright" title={t.name}>{t.name}</span>
              <span class="shrink-0 text-text-muted">{t.nextUnix ? rel(t.nextUnix) : "—"}</span>
            </div>
          {/each}
        {:else}
          <p class="py-4 text-center text-text-muted">{$_("overview.timersNone")}</p>
        {/if}
      </Card>
    </div>

    <div class="grid gap-3 [grid-template-columns:repeat(3,minmax(0,1fr))]">
      <Card title={$_("overview.topMemory")}>
        <button slot="title" class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => navigate("services")}>{$_("tabs.services")} →</button>
        {#each topMemory as s, i}
          <div class="flex items-center gap-2.5 py-[3px]">
            <span class="w-[110px] shrink-0 truncate text-text-bright" title={s.name}>{s.name.replace(/\.service$/, "")}</span>
            <div class="h-1.5 flex-1 overflow-hidden rounded bg-surface-2"><div class="h-full rounded bg-primary transition-[width] duration-700 ease-out motion-reduce:transition-none" style="width: {grown ? ((s.memoryBytes ?? 0) / memoryMax) * 100 : 0}%; transition-delay: {i * 60}ms"></div></div>
            <span class="w-[72px] shrink-0 whitespace-nowrap text-right text-text-muted">{formatBytes(s.memoryBytes ?? 0)}</span>
          </div>
        {:else}
          <p class="py-4 text-center text-text-muted">{$_("overview.noMemory")}</p>
        {/each}
      </Card>

      <Card title={$_("overview.journalTitle")}>
        <button slot="title" class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => navigate("logs")}>{$_("tabs.logs")} →</button>
        {#if journal}
          {#if journal.total}
            <b class="mb-2 block text-[20px] leading-none text-text-bright">{journal.capped ? `${journal.total}+` : journal.total}</b>
            {#each journal.top as e, i}
              <div class="flex items-center gap-2.5 py-[3px]">
                <span class="w-[120px] shrink-0 truncate text-text-bright" title={e.source}>{e.source.replace(/\.service$/, "")}</span>
                <div class="h-1.5 flex-1 overflow-hidden rounded bg-surface-2"><div class="h-full rounded bg-danger transition-[width] duration-700 ease-out motion-reduce:transition-none" style="width: {grown ? (e.count / journalMax) * 100 : 0}%; transition-delay: {i * 60}ms"></div></div>
                <span class="w-9 shrink-0 text-right text-text-muted">{e.count}</span>
              </div>
            {/each}
          {:else}
            <div class="flex items-center gap-2.5 py-2 text-success"><ShieldCheck size={18} />{$_("overview.journalNone")}</div>
          {/if}
        {/if}
      </Card>

      <Card title={$_("overview.system")}>
        {#if sys}
          <dl class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1.5">
            <dt class="text-text-muted">{$_("overview.distro")}</dt><dd class="truncate text-right text-text-bright" title={sys.distro}>{sys.distro}</dd>
            <dt class="text-text-muted">{$_("overview.kernel")}</dt><dd class="truncate text-right text-text-bright" title={sys.kernel}>{sys.kernel}</dd>
            {#if $summary.session}<dt class="text-text-muted">{$_("overview.session")}</dt><dd class="text-right text-text-bright">{$summary.session}</dd>{/if}
            <dt class="text-text-muted">{$_("overview.uptime")}</dt><dd class="text-right text-text-bright">{formatUptime(sys.uptimeSecs)}</dd>
            <dt class="text-text-muted">{$_("overview.cpu")}</dt><dd class="truncate text-right text-text-bright" title={sys.cpuModel}>{$_("overview.threads", { values: { count: sys.cpuThreads } })}</dd>
          </dl>
          {#if sys.cpuUsage !== null}
            <div class="mt-2.5">
              <div class="flex justify-between"><span class="text-text-muted">{$_("overview.cpuUsage")}</span><b class="text-text-bright">{Math.round(sys.cpuUsage)} %</b></div>
              <div class="mt-1 h-1.5 overflow-hidden rounded bg-surface-2"><div class="h-full rounded bg-primary transition-[width] duration-700 ease-out motion-reduce:transition-none" style="width: {grown ? sys.cpuUsage : 0}%"></div></div>
            </div>
          {/if}
          <div class="mt-2.5">
            <div class="flex justify-between"><span class="text-text-muted">{$_("overview.memory")}</span><b class="text-text-bright">{formatBytes(memUsed)} / {formatBytes(sys.memTotal)}</b></div>
            <div class="mt-1 h-1.5 overflow-hidden rounded bg-surface-2"><div class="h-full rounded bg-primary transition-[width] duration-700 ease-out motion-reduce:transition-none" style="width: {grown ? percent(memUsed, sys.memTotal) : 0}%"></div></div>
          </div>
          {#if sys.swapTotal}
            <div class="mt-2.5">
              <div class="flex justify-between"><span class="text-text-muted">{$_("overview.swap")}</span><b class="text-text-bright">{formatBytes(swapUsed)} / {formatBytes(sys.swapTotal)}</b></div>
              <div class="mt-1 h-1.5 overflow-hidden rounded bg-surface-2"><div class="h-full rounded bg-primary transition-[width] duration-700 ease-out motion-reduce:transition-none" style="width: {grown ? percent(swapUsed, sys.swapTotal) : 0}%"></div></div>
            </div>
          {/if}
        {/if}
      </Card>
    </div>

    <Card title={$_("overview.activityTitle")}>
      <button slot="title" class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => navigate("history")}>{$_("tabs.history")} →</button>
      {#each recent as e}
        <div class="flex items-center gap-2.5 py-[3px]">
          <span class="h-2 w-2 shrink-0 rounded-full {e.result === 'ok' ? 'bg-success' : e.result === 'cancelled' ? 'bg-text-muted' : e.result === 'partial' ? 'bg-warning' : 'bg-danger'}"></span>
          <span class="min-w-0 flex-1 truncate text-text-bright" title={e.steps.map((x) => x.unit).join(", ")}>{recentText(e)}</span>
          <span class="shrink-0 text-text-muted">{when(e.atUnix, $locale ?? "en", $_("history.today"), $_("history.yesterday"))}</span>
        </div>
      {:else}
        <p class="py-2 text-text-muted">{$_("overview.noActivity")}</p>
      {/each}
    </Card>
  </div>
{/if}
