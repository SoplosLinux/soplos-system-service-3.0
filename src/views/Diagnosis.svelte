<script lang="ts">
  import { onMount, getContext } from "svelte";
  import { _ } from "svelte-i18n";
  import { ShieldCheck } from "lucide-svelte";
  import { diagnose, type DiagnosisRange, type Finding, type Fix } from "../lib/diagnosis";
  import { runAction, runActions, loadServices, type ActionResult } from "../lib/services";
  import { busy, reloadTick, toast } from "../lib/ui";
  import Modal from "../components/Modal.svelte";
  import FindingCard from "../components/FindingCard.svelte";

  const navigate = getContext<(id: string) => void>("navigate");
  const RANGES: DiagnosisRange[] = ["boot", "day", "week"];

  let range: DiagnosisRange = "day";
  let findings: Finding[] = [];
  let loaded = false;
  let failedToRead = false;
  let acting = false;
  let pending: { finding: Finding; fix: Fix } | null = null;

  // Only the answer to the latest request is shown: a slow one (7 days) must not
  // overwrite the answer to a period chosen after it.
  let request = 0;
  async function load() {
    const mine = ++request;
    loaded = false;
    busy.set(true);
    try {
      const result = await diagnose(range);
      if (mine !== request) return;
      findings = result;
      failedToRead = false;
    } catch (error) {
      if (mine !== request) return;
      console.error("Diagnosis failed", error);
      findings = [];
      failedToRead = true;
    } finally {
      if (mine === request) {
        loaded = true;
        busy.set(false);
      }
    }
  }
  onMount(load);

  // Reload (F5 or the hero button) analyses the journal again.
  let seenTick = $reloadTick;
  $: if ($reloadTick !== seenTick) {
    seenTick = $reloadTick;
    load();
  }

  function pick(r: DiagnosisRange) {
    range = r;
    load();
  }

  // Only what was measured as broken or repairable asks for attention. Errors in the
  // log with nothing wrong behind them are a count, not a warning.
  $: attention = findings.filter((f) => f.kind === "repairable" || f.kind === "failing");
  $: quiet = findings.filter((f) => f.kind === "observed" || f.kind === "ordinary").filter((f) => f.id !== "system:logcheck");
  $: logcheckHint = findings.find((f) => f.id === "system:logcheck");
  $: repairable = attention.filter((f) => f.kind === "repairable").length;

  $: title = (f: Finding) => (f.subject === "system" ? $_(`diagnosis.system.${f.name}`) : f.name);
  $: stepText = (s: { unit: string; action: string }) => $_(`diagnosis.step.${s.action}`, { values: { unit: s.unit } });

  const segBtn = (on: boolean) => `border-r border-border px-2.5 py-1.5 last:border-0 ${on ? "bg-primary/15 font-semibold text-primary" : "text-text-muted hover:bg-surface-2"}`;

  async function repair(fix: Fix) {
    pending = null;
    acting = true;
    busy.set(true);
    try {
      // The user's own files and units need no password; the system's go in one request.
      let results: ActionResult[];
      if (fix.scope === "user") {
        results = [];
        for (const step of fix.steps) results.push(await runAction(step.unit, step.action, "user", "diagnosis"));
      } else {
        results = await runActions(fix.steps, "diagnosis");
      }
      const failed = results.find((r) => !r.ok);
      toast(failed ? `${$_("diagnosis.failed")}${failed.message ? `: ${failed.message}` : ""}` : $_("diagnosis.done"), failed ? 8000 : 3500);
    } catch (error) {
      toast(error === "cancelled" ? $_("services.cancelled") : String(error), 6000);
    } finally {
      acting = false;
      await Promise.all([load(), loadServices(true).catch(() => {})]);
    }
  }
</script>

<!-- The controls stay put; only the list scrolls. -->
<div class="flex min-h-0 flex-1 flex-col gap-3">
  <div class="flex shrink-0 flex-wrap items-center gap-2">
    <div class="flex overflow-hidden rounded-md border border-border">
      {#each RANGES as r}
        <button class={segBtn(range === r)} on:click={() => pick(r)}>{$_(`diagnosis.range.${r}`)}</button>
      {/each}
    </div>
    {#if loaded && !failedToRead && attention.length}
      <span class="text-[11px] text-text-muted">{$_("diagnosis.summary", { values: { attention: attention.length, repairable } })}</span>
    {/if}
  </div>

  <div class="content-scroll min-h-0 flex-1 overflow-y-auto pr-3">
    {#if failedToRead}
      <p class="py-16 text-center text-text-muted">{$_("diagnosis.error")}</p>
    {:else if !loaded}
      <p class="py-16 text-center text-text-muted">{$_("diagnosis.scanning")}</p>
    {:else}
      <div class="flex flex-col gap-3">
        {#if attention.length === 0}
          <div class="flex flex-col items-center rounded-xl border border-border bg-surface px-6 py-8 text-center">
            <div class="grid h-14 w-14 place-items-center rounded-full bg-success/15 text-success"><ShieldCheck size={28} /></div>
            <p class="mt-3 text-[16px] font-semibold text-text-bright">{$_("diagnosis.healthy.title")}</p>
            <p class="mt-1 text-text-muted">{$_("diagnosis.healthy.text")}</p>
          </div>
        {/if}
        {#each attention as f (f.id)}
          <FindingCard {f} {acting} onFix={(fix) => (pending = { finding: f, fix })} onLogs={() => navigate("logs")} />
        {/each}
        {#if quiet.length || logcheckHint}
          <details class="rounded-xl border border-border bg-surface px-4 py-3">
            <summary class="cursor-pointer text-[12px] text-text-muted">{$_("diagnosis.quiet.title", { values: { count: quiet.reduce((n, f) => n + f.count, 0) } })}</summary>
            <p class="mt-2 text-[11.5px] text-text-muted">{$_("diagnosis.quiet.text")}</p>
            <ul class="mt-2 flex flex-col gap-1">
              {#each quiet as f (f.id)}
                <li class="flex flex-wrap items-baseline gap-x-2 text-[11.5px]">
                  <span class="font-mono text-text">{f.name}</span>
                  <span class="text-text-muted">{$_("diagnosis.times", { values: { count: f.count } })} · {f.thisBoot ? $_("diagnosis.thisBoot") : $_("diagnosis.earlier")}{f.kind === "ordinary" ? ` · ${$_("diagnosis.reason.logcheck_ordinary")}` : ""}</span>
                </li>
              {/each}
            </ul>
            {#if logcheckHint}
              <div class="mt-3 border-t border-border pt-3">
                <p class="text-[11.5px] text-text-muted">{$_("diagnosis.reason.logcheck_missing")}</p>
                {#each logcheckHint.fixes as fix}
                  <button class="mt-2 flex items-center gap-1.5 rounded-md border border-border px-3 py-1 text-text hover:bg-surface-2 disabled:opacity-40" disabled={acting} on:click={() => (pending = { finding: logcheckHint, fix })}>
                    {$_(`diagnosis.fix.${fix.kind}`, { values: { target: fix.target } })}
                  </button>
                {/each}
              </div>
            {/if}
            <div class="mt-3 flex">
              <button class="ml-auto text-[11px] text-primary hover:underline" on:click={() => navigate("logs")}>{$_("diagnosis.logs")} →</button>
            </div>
          </details>
        {/if}
      </div>
    {/if}
  </div>
</div>

{#if pending}
  <Modal variant="confirm" title={$_("diagnosis.confirmTitle")} confirmLabel={$_(`diagnosis.fix.${pending.fix.kind}`, { values: { target: pending.fix.target } })} onClose={() => (pending = null)} onConfirm={() => pending && repair(pending.fix)}>
    <p class="font-semibold text-text-bright">{title(pending.finding)}</p>
    <p class="mt-2">{$_("diagnosis.confirmBody")}</p>
    <ul class="mt-1 list-disc pl-5">
      {#each pending.fix.steps as s}<li>{stepText(s)}</li>{/each}
    </ul>
  </Modal>
{/if}
