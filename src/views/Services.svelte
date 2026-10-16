<script lang="ts">
  import { getContext, onMount } from "svelte";
  import { get } from "svelte/store";
  import { _, locale } from "svelte-i18n";
  import { Search, X, ChevronUp, ChevronDown, Play, Square, RotateCw, Shield, Settings, AlertTriangle, Trash2 } from "lucide-svelte";
  import { services, selectedService, keyOf, splitKey, loadServices, readDetails, runAction, type Action, type Scope, type ServiceInfo, type ServiceDetails } from "../lib/services";
  import { formatBytes, formatRelativeTime } from "../lib/format";
  import { busy, reloadTick, toast } from "../lib/ui";
  import { logsState } from "../lib/logs";
  import Modal from "../components/Modal.svelte";
  import StatTile from "../components/StatTile.svelte";
  import { iconFor } from "../lib/serviceIcon";

  type Filter = "all" | "active" | "failed" | "inactive";
  const FILTERS: Filter[] = ["all", "active", "failed", "inactive"];
  type SortKey = "name" | "active" | "enabled" | "memory";
  const COLUMNS: { key: SortKey; label: string; cls: string }[] = [
    { key: "name", label: "service", cls: "" },
    { key: "active", label: "state", cls: "w-[84px]" },
    { key: "enabled", label: "boot", cls: "w-[76px]" },
    { key: "memory", label: "ram", cls: "w-[60px] text-right" },
  ];

  type ScopeFilter = "all" | "system" | "user";
  const SCOPES: ScopeFilter[] = ["all", "system", "user"];
  let scopeFilter: ScopeFilter = "all";
  let filter: Filter = "all";
  let query = "";
  let sortKey: SortKey = "name";
  let sortAsc = true;
  // Coming back to this section keeps the service that was open.
  let selected: string | null = get(selectedService);
  let details: ServiceDetails | null = null;
  let detailsFailed = false;
  let failedToRead = false;
  let loaded = false;

  async function load(force: boolean) {
    busy.set(true);
    try {
      await loadServices(force);
      failedToRead = false;
    } catch (error) {
      console.error("Failed to list services", error);
      failedToRead = $services.length === 0;
    } finally {
      loaded = true;
      busy.set(false);
    }
  }
  onMount(async () => {
    // The detail of a remembered service is read again; it is not kept.
    if (selected) select(selected);
    await load(false);
    ensureSelection();
  });

  // Reload (F5 or the hero button) reads the list and the open detail again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    load(true).then(() => (selected && $services.some((s) => keyOf(s) === selected) ? select(selected) : ensureSelection()));
  }

  async function select(key: string) {
    const { scope, name } = splitKey(key);
    selected = key;
    selectedService.set(key);
    // Never show the previous service's data under the new name.
    details = null;
    detailsFailed = false;
    try {
      const result = await readDetails(name, scope);
      // Ignore the answer if another service was picked meanwhile.
      if (selected === key) details = result;
    } catch (error) {
      console.error("Failed to read the service", error);
      if (selected === key) {
        details = null;
        detailsFailed = true;
      }
    }
  }

  const navigate = getContext<(id: string) => void>("navigate");
  function openLogs(c: ServiceInfo) {
    logsState.update((l) => ({ ...l, unit: c.name, scope: c.scope }));
    navigate("logs");
  }

  // Stopping, restarting or disabling asks first; starting and enabling do not.
  let acting = false;
  let pending: { unit: string; action: Action; scope: Scope } | null = null;

  function request(action: Action, svc: ServiceInfo) {
    if (action === "start" || action === "enable") perform(svc.name, action, svc.scope);
    else pending = { unit: svc.name, action, scope: svc.scope };
  }

  async function perform(unit: string, action: Action, scope: Scope) {
    pending = null;
    acting = true;
    busy.set(true);
    try {
      const result = await runAction(unit, action, scope);
      if (result.ok) toast($_(`services.done.${action}`, { values: { unit } }));
      else toast(`${$_("services.failedTo", { values: { action: $_(`services.actions.${action}`).toLowerCase(), unit } })}${result.message ? `: ${result.message}` : ""}`, 8000);
      await loadServices(true);
      // What was removed no longer exists: another service is opened instead.
      if (action === "remove-autostart") ensureSelection();
      else await select(`${scope}:${unit}`);
    } catch (error) {
      toast(error === "cancelled" ? $_("services.cancelled") : String(error), 6000);
    } finally {
      acting = false;
      busy.set(false);
    }
  }

  // Everything the list depends on is passed in, so Svelte recomputes it
  // whenever the filter, the search or the sort changes.
  function visibleRows(list: ServiceInfo[], by: Filter, ofScope: ScopeFilter, text: string, key: SortKey, asc: boolean): ServiceInfo[] {
    const q = text.trim().toLowerCase();
    const sign = asc ? 1 : -1;
    return list
      .filter((s) => (by === "all" || s.active === by) && (ofScope === "all" || s.scope === ofScope) && (!q || s.name.toLowerCase().includes(q) || s.description.toLowerCase().includes(q)))
      .sort((a, b) => {
        // Services with no memory figure always go last.
        if (key === "memory") {
          if (a.memoryBytes === null || b.memoryBytes === null) return a.memoryBytes === b.memoryBytes ? 0 : a.memoryBytes === null ? 1 : -1;
          return sign * (a.memoryBytes - b.memoryBytes);
        }
        return sign * (a[key].localeCompare(b[key]) || a.name.localeCompare(b.name));
      });
  }

  function sortBy(key: SortKey) {
    sortAsc = sortKey === key ? !sortAsc : true;
    sortKey = key;
  }

  $: rows = visibleRows($services, filter, scopeFilter, query, sortKey, sortAsc);
  // Measured from the list itself.
  $: counts = {
    total: $services.length,
    active: $services.filter((s) => s.active === "active").length,
    failed: $services.filter((s) => s.active === "failed").length,
    protectedCount: $services.filter((s) => s.protected).length,
  };
  $: current = $services.find((s) => keyOf(s) === selected) ?? null;

  // Opens the first failed service, or the first one, when nothing (valid) is
  // open, so the detail is never an empty box. A plain function, not a `$:`
  // block: a selection made inside a reactive block would not refresh `current`.
  function ensureSelection() {
    if (!$services.length || ($services.some((s) => keyOf(s) === selected) && selected)) return;
    const first = $services.find((s) => s.active === "failed") ?? [...$services].sort((a, b) => a.name.localeCompare(b.name))[0];
    select(keyOf(first));
  }

  const PILL: Record<string, string> = {
    active: "bg-success/15 text-success",
    failed: "bg-danger/15 text-danger",
    activating: "bg-warning/15 text-warning",
    deactivating: "bg-warning/15 text-warning",
  };
  const pill = (state: string) => PILL[state] ?? "bg-text-muted/15 text-text-muted";

  // Declared with $: so the labels follow a language change.
  $: stateLabel = (state: string) => $_(`services.states.${state}`, { default: state });
  $: bootLabel = (state: string) => (state ? $_(`services.boots.${state}`, { default: state }) : "—");
  $: filterLabel = (f: Filter) => $_(`services.filters.${f}`);
</script>

<!-- Search and filters stay put; only the list and the detail scroll. -->
<div class="flex min-h-0 flex-1 flex-col gap-3">
  <div class="grid shrink-0 grid-cols-4 gap-3">
    <StatTile icon={Settings} tone="primary" value={counts.total} label={$_("services.stat.total")} />
    <StatTile icon={Play} tone="success" value={counts.active} label={$_("overview.active")} />
    <StatTile icon={AlertTriangle} tone={counts.failed ? "danger" : "neutral"} value={counts.failed} label={$_("overview.failed")} />
    <StatTile icon={Shield} tone="warning" value={counts.protectedCount} label={$_("services.stat.protected")} />
  </div>

  <div class="flex shrink-0 flex-wrap items-center gap-2">
    <div class="flex overflow-hidden rounded-md border border-border">
      {#each FILTERS as f}
        <button
          class="border-r border-border px-2.5 py-1.5 last:border-0 {filter === f ? 'bg-primary/15 font-semibold text-primary' : 'text-text-muted hover:bg-surface-2'}"
          on:click={() => (filter = f)}>{filterLabel(f)}</button
        >
      {/each}
    </div>
    <div class="flex overflow-hidden rounded-md border border-border">
      {#each SCOPES as sc}
        <button
          class="border-r border-border px-2.5 py-1.5 last:border-0 {scopeFilter === sc ? 'bg-primary/15 font-semibold text-primary' : 'text-text-muted hover:bg-surface-2'}"
          on:click={() => (scopeFilter = sc)}>{$_(`services.scope.${sc}`)}</button
        >
      {/each}
    </div>
    <span class="text-[11px] text-text-muted">{$_("services.shown", { values: { shown: rows.length, total: $services.length } })}</span>
    <label class="ml-auto flex w-[260px] items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2 py-1.5 text-text-muted">
      <Search size={13} />
      <input bind:value={query} placeholder={$_("services.search")} class="min-w-0 flex-1 bg-transparent text-text-bright outline-none" />
      {#if query}
        <button class="grid h-4 w-4 shrink-0 place-items-center rounded-full text-text-muted hover:text-text-bright" title={$_("common.clear")} aria-label={$_("common.clear")} on:click={() => (query = "")}><X size={13} /></button>
      {/if}
    </label>
  </div>

  {#if failedToRead}
    <p class="py-16 text-center text-text-muted">{$_("services.error")}</p>
  {:else if !loaded && $services.length === 0}
    <p class="py-16 text-center text-text-muted">{$_("services.loading")}</p>
  {:else}
    <div class="grid min-h-0 flex-1 gap-3 [grid-template-columns:minmax(0,5fr)_minmax(0,6fr)]">
      <div class="content-scroll min-h-0 overflow-y-auto rounded-xl border border-border bg-surface pr-3">
        <table class="w-full table-fixed border-collapse">
          <thead>
            <tr class="text-left text-[10.5px] tracking-[0.06em] text-text-muted uppercase">
              {#each COLUMNS as c}
                <th class="sticky top-0 z-10 border-b border-border bg-surface p-0 font-medium {c.cls}" aria-sort={sortKey === c.key ? (sortAsc ? "ascending" : "descending") : "none"}>
                  <button class="flex w-full items-center gap-1 px-1.5 py-1.5 uppercase hover:text-text-bright {c.cls.includes('text-right') ? 'justify-end' : 'text-left'} {sortKey === c.key ? 'text-primary' : ''}" on:click={() => sortBy(c.key)}>
                    {$_(`services.cols.${c.label}`)}
                    {#if sortKey === c.key}<svelte:component this={sortAsc ? ChevronUp : ChevronDown} size={12} />{/if}
                  </button>
                </th>
              {/each}
              <th class="sticky top-0 z-10 w-[58px] border-b border-border bg-surface"></th>
            </tr>
          </thead>
          <tbody>
            {#each rows as s (keyOf(s))}
              <tr class="cursor-pointer {selected === keyOf(s) ? 'bg-primary/10' : 'hover:bg-surface-2'}" on:click={() => select(keyOf(s))}>
                <td class="border-b border-border px-1.5 py-1.5">
                  <div class="flex items-center gap-2.5">
                    <div class="grid h-7 w-7 shrink-0 place-items-center rounded-lg bg-surface-2 text-text-muted"><svelte:component this={iconFor(s.name)} size={14} /></div>
                    <div class="min-w-0 flex-1">
                      <div class="flex items-center gap-1.5">
                        <b class="truncate text-text-bright" title={s.name}>{s.name}</b>
                        {#if s.scope === "user"}<span class="shrink-0 rounded border border-border px-1 text-[9.5px] text-text-muted">{$_("services.userTag")}</span>{/if}
                      </div>
                      <div class="flex items-center gap-1.5">
                        <span class="truncate text-[11px] text-text-muted">{s.description}</span>
                        {#if s.protected}<span class="shrink-0 rounded border border-[#60a5fa] px-1 text-[9.5px] font-semibold text-[#60a5fa]" title={$_("services.protectedHint")}>{$_("services.protected")}</span>{/if}
                      </div>
                    </div>
                  </div>
                </td>
                                <td class="border-b border-border px-1.5 py-1.5"><span class="rounded-full px-2 py-px text-[10.5px] font-semibold {pill(s.active)}" title={s.sub}>{stateLabel(s.active)}</span></td>
                <td class="border-b border-border px-1.5 py-1.5">
                  {#if s.enabled === "enabled" || s.enabled === "disabled"}
                    <button
                      role="switch"
                      aria-checked={s.enabled === "enabled"}
                      aria-label={bootLabel(s.enabled)}
                      title={bootLabel(s.enabled)}
                      disabled={acting || (s.protected && s.enabled === "enabled")}
                      class="relative h-[17px] w-[30px] rounded-full border disabled:opacity-40 {s.enabled === 'enabled' ? 'border-primary bg-primary/30' : 'border-border bg-surface-2'}"
                      on:click|stopPropagation={() => request(s.enabled === "enabled" ? "disable" : "enable", s)}
                    >
                      <span class="absolute top-[2px] h-[11px] w-[11px] rounded-full transition-all {s.enabled === 'enabled' ? 'left-[15px] bg-primary' : 'left-[2px] bg-text-muted'}"></span>
                    </button>
                  {:else}
                    <span class="text-[10.5px] text-text-muted">{bootLabel(s.enabled)}</span>
                  {/if}
                </td>
                <td class="border-b border-border px-1.5 py-1.5 text-right text-text-muted">{s.memoryBytes ? formatBytes(s.memoryBytes) : "—"}</td>
                <td class="border-b border-border px-1 py-1.5">
                  <div class="flex justify-end gap-0.5">
                    {#if s.active !== "active"}
                      <button class="grid h-6 w-6 place-items-center rounded text-text-muted hover:bg-surface-2 hover:text-success disabled:pointer-events-none disabled:opacity-30" disabled={acting} title={$_("services.actions.start")} on:click|stopPropagation={() => request("start", s)}><Play size={13} /></button>
                    {:else if !s.protected}
                      <button class="grid h-6 w-6 place-items-center rounded text-text-muted hover:bg-surface-2 hover:text-danger disabled:pointer-events-none disabled:opacity-30" disabled={acting} title={$_("services.actions.stop")} on:click|stopPropagation={() => request("stop", s)}><Square size={13} /></button>
                      <button class="grid h-6 w-6 place-items-center rounded text-text-muted hover:bg-surface-2 hover:text-text-bright disabled:pointer-events-none disabled:opacity-30" disabled={acting} title={$_("services.actions.restart")} on:click|stopPropagation={() => request("restart", s)}><RotateCw size={13} /></button>
                    {/if}
                  </div>
                </td>
              </tr>
            {:else}
              <tr><td colspan="5" class="p-[18px] text-center text-text-muted">{$_("services.empty")}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>

      <div class="content-scroll min-h-0 overflow-y-auto rounded-xl border border-border bg-surface p-3.5 pr-5">
        {#if current}
          <div class="flex items-start gap-3">
            <div class="grid h-10 w-10 shrink-0 place-items-center rounded-xl bg-surface-2 text-text-muted"><svelte:component this={iconFor(current.name)} size={20} /></div>
            <div class="min-w-0 flex-1">
              <p class="flex items-center gap-2 truncate text-[15px] font-semibold text-text-bright">{current.name}{#if current.scope === "user"}<span class="shrink-0 rounded border border-border px-1 text-[9.5px] font-normal text-text-muted">{$_("services.userTag")}</span>{/if}</p>
              <p class="truncate text-text-muted">{current.description}</p>
            </div>
            <span class="shrink-0 rounded-full px-2 py-px text-[10.5px] font-semibold {pill(current.active)}">{stateLabel(current.active)}</span>
          </div>

          <div class="mt-3 flex flex-wrap items-center gap-1.5">
            {#if current.active !== "active"}
              <button class="flex items-center gap-1.5 rounded-md border border-primary bg-primary px-2.5 py-1 font-semibold text-white hover:bg-primary-hover disabled:opacity-40" disabled={acting} on:click={() => request("start", current)}><Play size={13} />{$_("services.actions.start")}</button>
            {:else if !current.protected}
              <button class="flex items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2.5 py-1 text-danger hover:border-danger disabled:opacity-40" disabled={acting} on:click={() => request("stop", current)}><Square size={13} />{$_("services.actions.stop")}</button>
              <button class="flex items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2.5 py-1 hover:border-primary disabled:opacity-40" disabled={acting} on:click={() => request("restart", current)}><RotateCw size={13} />{$_("services.actions.restart")}</button>
            {/if}
            {#if current.enabled === "disabled"}
              <button class="rounded-md border border-border bg-surface-2 px-2.5 py-1 hover:border-primary disabled:opacity-40" disabled={acting} on:click={() => request("enable", current)}>{$_("services.actions.enable")}</button>
            {:else if current.enabled === "enabled" && !current.protected}
              <button class="rounded-md border border-border bg-surface-2 px-2.5 py-1 hover:border-primary disabled:opacity-40" disabled={acting} on:click={() => request("disable", current)}>{$_("services.actions.disable")}</button>
            {/if}
            {#if details?.autostartEntry && current.active === "failed"}
              <button class="flex items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2.5 py-1 text-danger hover:border-danger disabled:opacity-40" disabled={acting} on:click={() => details && (pending = { unit: details.autostartEntry, action: "remove-autostart", scope: "user" })}><Trash2 size={13} />{$_("services.actions.remove-autostart")}</button>
            {/if}
            {#if current.protected}
              <span class="flex items-center gap-1 text-[11px] text-warning" title={$_("services.protectedHint")}><Shield size={12} />{$_("services.protected")}</span>
            {/if}
          </div>

          <dl class="mt-3 grid grid-cols-[110px_1fr] gap-x-3 gap-y-1.5">
            <dt class="text-text-muted">{$_("services.cols.state")}</dt>
            <dd class="text-text-bright">{stateLabel(current.active)} ({current.sub})</dd>
            <dt class="text-text-muted">{$_("services.cols.boot")}</dt>
            <dd class="text-text-bright">{bootLabel(current.enabled)}</dd>
            {#if details}
              {#if details.sinceUnix && current.active === "active"}
                <dt class="text-text-muted">{$_("services.since")}</dt>
                <dd class="text-text-bright">{formatRelativeTime(details.sinceUnix, $locale ?? "en")}</dd>
              {/if}
              {#if details.mainPid}
                <dt class="text-text-muted">{$_("services.pid")}</dt>
                <dd class="text-text-bright">{details.mainPid}</dd>
              {/if}
              {#if details.memoryBytes}
                <dt class="text-text-muted">{$_("services.memory")}</dt>
                <dd class="text-text-bright">{formatBytes(details.memoryBytes)}</dd>
              {/if}
              {#if details.package}
                <dt class="text-text-muted">{$_("services.package")}</dt>
                <dd class="text-text-bright">{details.package}</dd>
              {/if}
              {#if details.fragmentPath}
                <dt class="text-text-muted">{$_("services.file")}</dt>
                <dd class="break-all font-mono text-[11.5px] text-text-bright">{details.fragmentPath}</dd>
              {/if}
              {#if details.requires.length}
                <dt class="text-text-muted">{$_("services.requires")}</dt>
                <dd class="break-words text-text-bright">{details.requires.join(", ")}</dd>
              {/if}
              {#if details.wantedBy.length}
                <dt class="text-text-muted">{$_("services.wantedBy")}</dt>
                <dd class="break-words text-text-bright">{details.wantedBy.join(", ")}</dd>
              {/if}
            {/if}
          </dl>

          <h3 class="mb-2 mt-4 flex items-center text-[11px] font-semibold tracking-[0.07em] text-text-muted uppercase">
            {$_("services.status")}
            <button class="ml-auto font-normal normal-case tracking-normal text-primary hover:underline" on:click={() => openLogs(current)}>{$_("tabs.logs")} →</button>
          </h3>
          {#if details}
            <pre class="overflow-x-auto whitespace-pre-wrap break-words rounded-lg border border-border bg-[#161618] p-2.5 font-mono text-[11.5px] leading-[1.55] text-[#d1d5db]">{details.status}</pre>
          {:else if detailsFailed}
            <p class="text-text-muted">{$_("services.detailsError")}</p>
          {:else}
            <p class="text-text-muted">{$_("services.loading")}</p>
          {/if}
        {:else}
          <p class="py-10 text-center text-text-muted">{$_("services.pick")}</p>
        {/if}
      </div>
    </div>
  {/if}
</div>

{#if pending}
  <Modal
    variant={pending.action === "restart" ? "confirm" : "danger"}
    title={$_("services.confirmTitle")}
    confirmLabel={$_(`services.actions.${pending.action}`)}
    onClose={() => (pending = null)}
    onConfirm={() => pending && perform(pending.unit, pending.action, pending.scope)}
  >
    {$_(`services.confirm.${pending.action}`, { values: { unit: pending.unit } })}
  </Modal>
{/if}
