<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { _, locale } from "svelte-i18n";
  import { Search, X, Download } from "lucide-svelte";
  import { logsState, type LogLine, type LogRange } from "../lib/logs";
  import { services, loadServices } from "../lib/services";
  import { busy, reloadTick, toast } from "../lib/ui";

  const LEVELS = [0, 3, 4, 6, 7];
  const RANGES: LogRange[] = ["boot", "day", "week"];
  const LEVEL_KEY: Record<number, string> = { 0: "emerg", 3: "error", 4: "warn", 6: "info", 7: "debug" };

  let lines: LogLine[] = [];
  let loading = false;
  let loaded = false;
  let failed = false;
  let live = false;
  let box: HTMLElement;
  // Follow the newest line, unless the user scrolled up to read.
  let stick = true;
  let requestId = 0;
  let debounce: ReturnType<typeof setTimeout> | undefined;
  let timer: ReturnType<typeof setInterval> | undefined;

  // A service a section opened keeps its scope; one typed by name is found in the list
  // (the system's first).
  function scopeOf(unit: string): "system" | "user" {
    const st = $logsState;
    if (st.scope && st.unit.trim() === unit) return st.scope;
    const name = unit.includes(".") ? unit : `${unit}.service`;
    return $services.find((x) => x.name === name && x.scope === "system") ? "system" : $services.find((x) => x.name === name) ? "user" : "system";
  }

  // `quiet` is the live refresh: it does not flash the reload button.
  async function load(quiet = false) {
    const unit = $logsState.unit.trim();
    const id = ++requestId;
    loading = true;
    if (!quiet) busy.set(true);
    try {
      const result = await invoke<LogLine[]>("query_logs", {
        query: { unit: unit || null, scope: scopeOf(unit), priority: $logsState.priority, range: $logsState.range, text: $logsState.text || null },
      });
      // A newer request already replaced this one.
      if (id !== requestId) return;
      lines = result;
      failed = false;
      await tick();
      if (stick && box) box.scrollTop = box.scrollHeight;
    } catch (error) {
      console.error("Failed to read the journal", error);
      if (id === requestId) {
        lines = [];
        failed = true;
      }
    } finally {
      if (id === requestId) {
        loading = false;
        loaded = true;
        busy.set(false);
      }
    }
  }

  onMount(() => {
    loadServices(false).catch(() => {});
    load();
  });
  onDestroy(() => {
    clearInterval(timer);
    clearTimeout(debounce);
  });

  // Reload (F5 or the hero button) reads the journal again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    stick = true;
    load();
  }

  // Text and unit wait for the typing to stop; the other filters act at once.
  function typed() {
    logsState.update((st) => ({ ...st, scope: null }));
    clearTimeout(debounce);
    debounce = setTimeout(() => {
      stick = true;
      load();
    }, 350);
  }
  function choose(update: Partial<{ priority: number; range: LogRange }>) {
    logsState.update((s) => ({ ...s, ...update }));
    stick = true;
    load();
  }
  function clear(field: "unit" | "text") {
    logsState.update((s) => ({ ...s, [field]: "" }));
    stick = true;
    load();
  }
  function setLive(on: boolean) {
    live = on;
    clearInterval(timer);
    if (on) {
      stick = true;
      timer = setInterval(() => !loading && load(true), 3000);
    }
  }
  const onScroll = () => (stick = box.scrollTop + box.clientHeight >= box.scrollHeight - 24);

  $: errors = lines.filter((l) => l.priority <= 3).length;
  $: warnings = lines.filter((l) => l.priority === 4).length;
  const tone = (p: number) => (p <= 3 ? "text-danger" : p === 4 ? "text-warning" : p >= 7 ? "text-[#9ca3af]" : "text-[#d1d5db]");
  $: stamp = (ms: number) => new Date(ms).toLocaleString($locale ?? undefined, { month: "short", day: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const segBtn = (on: boolean) => `border-r border-border px-2.5 py-1.5 last:border-0 ${on ? "bg-primary/15 font-semibold text-primary" : "text-text-muted hover:bg-surface-2"}`;

  async function exportLog() {
    try {
      const contents = lines.map((l) => `${new Date(l.tsMs).toISOString()} [${l.priority}] ${l.source}: ${l.message}`).join("\n") + "\n";
      const saved = await invoke<boolean>("export_log", { contents, fileName: `${$logsState.unit.trim() || "system"}.log` });
      if (saved) toast($_("logs.exported"));
    } catch (error) {
      console.error("Failed to export the log", error);
      toast($_("logs.exportFailed"));
    }
  }
</script>

<!-- The filters stay put; only the log scrolls. -->
<div class="flex min-h-0 flex-1 flex-col gap-3">
  <div class="flex shrink-0 flex-wrap items-center gap-2">
    <label class="flex w-[260px] items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2 py-1.5 text-text-muted">
      <Search size={13} />
      <input list="log-units" bind:value={$logsState.unit} on:input={typed} placeholder={$_("logs.unit")} class="min-w-0 flex-1 bg-transparent text-text-bright outline-none" />
      {#if $logsState.unit}
        <button class="grid h-4 w-4 shrink-0 place-items-center rounded-full hover:text-text-bright" title={$_("common.clear")} aria-label={$_("common.clear")} on:click={() => clear("unit")}><X size={13} /></button>
      {/if}
    </label>
    <datalist id="log-units">
      {#each [...new Set($services.map((s) => s.name))] as name}<option value={name}></option>{/each}
    </datalist>

    <div class="flex overflow-hidden rounded-md border border-border">
      {#each LEVELS as l}
        <button class={segBtn($logsState.priority === l)} on:click={() => choose({ priority: l })}>{$_(`logs.levels.${LEVEL_KEY[l]}`)}</button>
      {/each}
    </div>
    <div class="flex overflow-hidden rounded-md border border-border">
      {#each RANGES as r}
        <button class={segBtn($logsState.range === r)} on:click={() => choose({ range: r })}>{$_(`logs.range.${r}`)}</button>
      {/each}
    </div>

    <label class="flex min-w-[160px] flex-1 items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2 py-1.5 text-text-muted">
      <Search size={13} />
      <input bind:value={$logsState.text} on:input={typed} placeholder={$_("logs.text")} class="min-w-0 flex-1 bg-transparent text-text-bright outline-none" />
      {#if $logsState.text}
        <button class="grid h-4 w-4 shrink-0 place-items-center rounded-full hover:text-text-bright" title={$_("common.clear")} aria-label={$_("common.clear")} on:click={() => clear("text")}><X size={13} /></button>
      {/if}
    </label>

    <label class="flex items-center gap-1.5 px-1 text-text-muted">
      <input type="checkbox" checked={live} on:change={(e) => setLive(e.currentTarget.checked)} class="accent-[#ff7d2e]" />{$_("logs.live")}
    </label>
    <button class="flex items-center gap-1.5 rounded-md border border-border bg-surface-2 px-2.5 py-1.5 text-text-bright hover:border-primary disabled:opacity-40" disabled={lines.length === 0} on:click={exportLog}>
      <Download size={13} />{$_("logs.export")}
    </button>
  </div>

  <div class="flex min-h-0 flex-1 flex-col rounded-xl border border-border bg-surface p-3.5">
    <div bind:this={box} on:scroll={onScroll} class="content-scroll min-h-0 flex-1 overflow-y-auto rounded-lg border border-border bg-[#161618] p-2.5 pr-4 font-mono text-[11.5px] leading-[1.55]">
      {#each lines as l}
        <div class="whitespace-pre-wrap break-words"><span class="text-[#6b7280]">{stamp(l.tsMs)}</span> <span class={tone(l.priority)}>{l.source ? `${l.source}: ` : ""}{l.message}</span></div>
      {:else}
        <p class="py-10 text-center font-sans text-text-muted">
          {#if failed}{$_("logs.error")}{:else if loading || !loaded}{$_("logs.loading")}{:else}{$_("logs.empty")}{/if}
        </p>
      {/each}
    </div>
    <p class="mt-2 shrink-0 text-[11px] text-text-muted">
      {$_("logs.lines", { values: { count: lines.length } })} · {$_("logs.errors", { values: { count: errors } })} · {$_("logs.warnings", { values: { count: warnings } })}
    </p>
  </div>
</div>
