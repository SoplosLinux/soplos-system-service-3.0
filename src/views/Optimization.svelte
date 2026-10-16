<script lang="ts">
  import { onMount } from "svelte";
  import { _, locale } from "svelte-i18n";
  import { Zap, MemoryStick, Timer, ShieldCheck, Check } from "lucide-svelte";
  import { scan, loadScan, type Candidate, type Finding } from "../lib/optimization";
  import { runAction, runActions, loadServices, type ActionResult, type Step } from "../lib/services";
  import { formatBytes } from "../lib/format";
  import { formatDuration } from "../lib/overview";
  import { busy, reloadTick, toast } from "../lib/ui";
  import Modal from "../components/Modal.svelte";
  import StatTile from "../components/StatTile.svelte";

  let selected = new Set<string>();
  let category = "all";
  let loaded = false;
  let failedToRead = false;
  let applying = false;
  let confirming = false;

  // The safe findings start ticked; the ones to review never do.
  const preselect = (findings: Finding[]) => new Set(findings.filter((f) => f.risk === "safe").map((f) => f.id));
  // Candidates are never ticked for the user, and share the selection under their own key.
  const key = (c: Candidate) => `unit:${c.scope}:${c.name}`;

  async function load(force: boolean) {
    busy.set(true);
    try {
      await loadScan(force);
      failedToRead = false;
      if (force || !loaded) selected = preselect($scan?.findings ?? []);
    } catch (error) {
      console.error("Optimization scan failed", error);
      failedToRead = $scan === null;
    } finally {
      loaded = true;
      busy.set(false);
    }
  }
  onMount(() => load(false));

  // Reload (F5 or the hero button) scans again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    load(true);
  }

  $: findings = $scan?.findings ?? [];
  $: categories = [...new Set(findings.map((f) => f.category))];
  $: if (category !== "all" && !categories.includes(category as Finding["category"])) category = "all";
  $: visible = findings.filter((f) => category === "all" || f.category === category);
  $: chosen = findings.filter((f) => selected.has(f.id));
  $: candidates = $scan?.candidates ?? [];
  $: chosenCandidates = candidates.filter((c) => selected.has(key(c)));

  const sum = (list: Finding[], key: "ramBytes" | "bootMs") => list.reduce((n, f) => n + f[key], 0);
  $: ramAll = sum(findings, "ramBytes") + candidates.reduce((n, c) => n + (c.ramBytes ?? 0), 0);
  $: bootAll = sum(findings, "bootMs") + candidates.reduce((n, c) => n + (c.bootMs ?? 0), 0);
  $: chosenRam = sum(chosen, "ramBytes") + chosenCandidates.reduce((n, c) => n + (c.ramBytes ?? 0), 0);
  $: chosenBoot = sum(chosen, "bootMs") + chosenCandidates.reduce((n, c) => n + (c.bootMs ?? 0), 0);
  $: chosenCount = chosen.length + chosenCandidates.length;
  $: gain = (ram: number, boot: number) =>
    [ram > 0 ? `~${formatBytes(ram)} RAM` : "", boot > 0 ? `−${(boot / 1000).toFixed(1)} s ${$_("optimization.boot")}` : ""].filter(Boolean).join(" · ");

  function toggle(id: string) {
    if (selected.has(id)) selected.delete(id);
    else selected.add(id);
    selected = selected;
  }

  async function apply() {
    confirming = false;
    applying = true;
    busy.set(true);
    // One pkexec call for the whole batch: one password.
    // The system's units go in one pkexec call (one password); the user's own are
    // changed right away, with no password.
    const steps: Step[] = [
      ...chosen.flatMap((f) => f.units.map((u) => ({ unit: u.name, action: f.action }))),
      ...chosenCandidates.filter((c) => c.scope === "system").map((c): Step => ({ unit: c.name, action: "disable-now" })),
    ];
    try {
      const results: ActionResult[] = await runActions(steps, "optimization");
      for (const c of chosenCandidates.filter((c) => c.scope === "user")) results.push(await runAction(c.name, "disable-now", "user", "optimization"));
      const ok = results.filter((r) => r.ok).length;
      const failed = results.find((r) => !r.ok);
      toast(
        $_("optimization.done", { values: { ok, total: results.length } }) + (failed?.message ? `: ${failed.message}` : ""),
        failed ? 8000 : 3500,
      );
      await Promise.all([load(true), loadServices(true).catch(() => {})]);
    } catch (error) {
      toast(error === "cancelled" ? $_("services.cancelled") : String(error), 6000);
    } finally {
      applying = false;
      busy.set(false);
    }
  }

  const tagTone = { safe: "text-success", review: "text-warning" };
  const segBtn = (on: boolean) => `border-r border-border px-2.5 py-1.5 last:border-0 ${on ? "bg-primary/15 font-semibold text-primary" : "text-text-muted hover:bg-surface-2"}`;
  $: title = (id: string) => $_(`optimization.items.${id}.title`);
  $: text = (f: Finding) => $_(`optimization.items.${f.id}.text`, { values: f.facts });
</script>

<div class="flex min-h-0 flex-1 flex-col gap-3">
  <div class="grid shrink-0 grid-cols-4 gap-3">
    <StatTile icon={ShieldCheck} tone="success" value={$scan ? findings.length : "…"} label={$_("optimization.found")} />
    <StatTile icon={Zap} tone="warning" value={$scan ? candidates.length : "…"} label={$_("optimization.candidates")} />
    <StatTile icon={MemoryStick} tone="primary" value={ramAll > 0 ? `~${formatBytes(ramAll)}` : "0 MB"} label={$_("optimization.ramFreed")} />
    <StatTile icon={Timer} tone="success" value={bootAll > 0 ? `−${(bootAll / 1000).toFixed(1)} s` : "0 s"} label={$_("optimization.bootGained")} />
  </div>

  {#if categories.length > 1}
    <div class="flex shrink-0 overflow-hidden self-start rounded-md border border-border">
      <button class={segBtn(category === "all")} on:click={() => (category = "all")}>{$_("optimization.filterAll")}</button>
      {#each categories as c}
        <button class={segBtn(category === c)} on:click={() => (category = c)}>{$_(`optimization.categories.${c}`)}</button>
      {/each}
    </div>
  {/if}

  <div class="content-scroll min-h-0 flex-1 overflow-y-auto pr-3">
    {#if failedToRead}
      <p class="py-16 text-center text-text-muted">{$_("optimization.error")}</p>
    {:else if !$scan}
      <p class="py-16 text-center text-text-muted">{$_("optimization.scanning")}</p>
    {:else}
      {#if $scan.coverage.total}
        <p class="mb-2 text-[11px] text-text-muted">{$_("optimization.coverage", { values: $scan.coverage })}</p>
      {/if}

      {#if findings.length > 0}
        <h3 class="mb-1.5 text-[10.5px] font-semibold tracking-[0.07em] text-text-muted uppercase">{$_("optimization.sections.safe")}</h3>
        <div class="mb-3 rounded-xl border border-border bg-surface">
          {#each visible as f (f.id)}
            <label class="flex cursor-pointer items-start gap-3 border-b border-border py-2.5 pl-3.5 pr-4 last:border-0 hover:bg-surface-2">
              <input type="checkbox" class="mt-1 accent-[#ff7d2e]" checked={selected.has(f.id)} on:change={() => toggle(f.id)} />
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <b class="text-text-bright">{title(f.id)}</b>
                  <span class="rounded border border-current px-1.5 text-[10px] font-semibold {tagTone[f.risk]}" title={$_(`optimization.riskHint.${f.risk}`)}>{$_(`optimization.risks.${f.risk}`)}</span>
                </div>
                <p class="mt-0.5 text-[11.5px] text-text-muted">{text(f)}</p>
                <div class="mt-1.5 flex flex-wrap gap-1.5">
                  <span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_(`optimization.categories.${f.category}`)}</span>
                  {#each f.units as u}<span class="rounded bg-surface-2 px-1.5 font-mono text-[10.5px] text-text-muted" title="{u.active} · {u.enabled}">{u.name}</span>{/each}
                  {#if f.ramBytes}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">RAM −{formatBytes(f.ramBytes)}</span>{/if}
                  {#if f.bootMs}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_("optimization.boot")} −{(f.bootMs / 1000).toFixed(1)} s</span>{/if}
                </div>
              </div>
              <span class="shrink-0 text-text-muted" title={$_(`optimization.effect.${f.action}`)}>{$_(`optimization.action.${f.action}`)}</span>
            </label>
          {/each}
        </div>
      {/if}

      {#if candidates.length > 0}
        <h3 class="mb-1.5 text-[10.5px] font-semibold tracking-[0.07em] text-text-muted uppercase">{$_("optimization.sections.candidates")}</h3>
        <div class="rounded-xl border border-border bg-surface">
          {#each candidates as c (key(c))}
            <label class="flex cursor-pointer items-start gap-3 border-b border-border py-2.5 pl-3.5 pr-4 last:border-0 hover:bg-surface-2">
              <input type="checkbox" class="mt-1 accent-[#ff7d2e]" checked={selected.has(key(c))} on:change={() => toggle(key(c))} />
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <b class="text-text-bright">{c.name}</b>
                  {#if c.scope === "user"}<span class="rounded border border-border px-1 text-[9.5px] text-text-muted">{$_("services.userTag")}</span>{/if}
                  <span class="rounded border border-current px-1.5 text-[10px] font-semibold text-warning" title={$_("optimization.candidateHint")}>{$_("optimization.risks.review")}</span>
                </div>
                <p class="mt-0.5 text-[11.5px] text-text-muted">{c.description}</p>
                <div class="mt-1.5 flex flex-wrap gap-1.5">
                  <span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_("optimization.noDependents")}</span>
                  {#if c.onDemand}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_("optimization.onDemand")}</span>{/if}
                  {#if c.package}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_("optimization.package", { values: { name: c.package } })}</span>{/if}
                  {#if c.cpuMs !== null}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_("optimization.cpuUsed", { values: { time: formatDuration(c.cpuMs) } })}</span>{/if}
                  {#if c.ramBytes}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">RAM −{formatBytes(c.ramBytes)}</span>{/if}
                  {#if c.bootMs}<span class="rounded bg-surface-2 px-1.5 text-[10.5px] text-text-muted">{$_("optimization.boot")} −{(c.bootMs / 1000).toFixed(1)} s</span>{/if}
                </div>
              </div>
              <span class="shrink-0 text-text-muted" title={$_("optimization.effect.disable-now")}>{$_("optimization.action.disable-now")}</span>
            </label>
          {/each}
        </div>
      {/if}

      {#if findings.length === 0 && candidates.length === 0}
        <div class="flex flex-col items-center rounded-xl border border-border bg-surface px-6 py-8 text-center">
          <div class="grid h-14 w-14 place-items-center rounded-full bg-success/15 text-success"><ShieldCheck size={28} /></div>
          <p class="mt-3 text-[16px] font-semibold text-text-bright">{$_("optimization.allGood")}</p>
          <p class="mt-1 text-text-muted">{$_("optimization.empty")}</p>
          {#if $scan.checked.length}
            <p class="mb-2 mt-5 text-[10.5px] font-semibold tracking-[0.07em] text-text-muted uppercase">{$_("optimization.checked")}</p>
            <ul class="space-y-1.5 text-left">
              {#each $scan.checked as id}
                <li class="flex items-center gap-2"><Check size={14} class="text-success" />{title(id)}</li>
              {/each}
            </ul>
          {/if}
        </div>
      {/if}
    {/if}
  </div>

  {#if findings.length > 0 || candidates.length > 0}
    <div class="flex shrink-0 items-center gap-3 rounded-xl border border-primary bg-panel px-3.5 py-2.5 shadow-[0_-6px_20px_rgba(0,0,0,0.3)]">
      <b class="text-text-bright">{$_("optimization.selectedN", { values: { count: chosenCount } })}</b>
      <span class="text-text-muted">{applying ? $_("optimization.applying") : gain(chosenRam, chosenBoot)}</span>
      <span class="ml-auto text-text-muted">{$_("optimization.onePassword")}</span>
      <button
        class="rounded-md border border-primary bg-primary px-3 py-1 font-semibold text-white hover:bg-primary-hover disabled:cursor-not-allowed disabled:opacity-40"
        disabled={chosenCount === 0 || applying}
        on:click={() => (confirming = true)}>{$_("optimization.applySelection")}</button
      >
    </div>
  {/if}
</div>

{#if confirming}
  <Modal variant="confirm" title={$_("optimization.confirmTitle")} confirmLabel={$_("optimization.apply")} onClose={() => (confirming = false)} onConfirm={apply}>
    <p>{$_("optimization.confirmBody")}</p>
    <ul class="mt-2 list-disc pl-5">
      {#each chosen as f}<li>{title(f.id)} <span class="text-text-muted">({$_(`optimization.action.${f.action}`).toLowerCase()})</span></li>{/each}
      {#each chosenCandidates as c}<li>{c.name} <span class="text-text-muted">({$_("optimization.action.disable-now").toLowerCase()})</span></li>{/each}
    </ul>
  </Modal>
{/if}
