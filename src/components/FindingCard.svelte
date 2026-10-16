<script lang="ts">
  import { _, locale } from "svelte-i18n";
  import { Copy, Wrench } from "lucide-svelte";
  import { toast } from "../lib/ui";
  import type { Finding, Fix, Reason } from "../lib/diagnosis";

  // A finding: what was measured, and what can be repaired.
  export let f: Finding;
  export let acting = false;
  export let onFix: (fix: Fix) => void;
  export let onLogs: () => void;

  $: title = f.subject === "system" ? $_(`diagnosis.system.${f.name}`) : f.name;
  // Counts are numbers for the plural rules; the phase is a word of the dictionary.
  $: reasonText = (r: Reason) => {
    const values: Record<string, string | number> = { ...r.params };
    for (const key of ["count", "boots"]) if (key in values) values[key] = Number(values[key]);
    if (values.phase) values.phase = $_(`diagnosis.phase.${values.phase}`);
    return $_(`diagnosis.reason.${r.code}`, { values });
  };
  $: stamp = (unix: number) => new Date(unix * 1000).toLocaleString($locale ?? undefined, { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" });
  $: stepText = (s: { unit: string; action: string }) => $_(`diagnosis.step.${s.action}`, { values: { unit: s.unit } });

  const BADGE: Record<string, string> = {
    repairable: "bg-primary/15 text-primary",
    failing: "bg-danger/15 text-danger",
  };

  async function copy(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      toast($_("diagnosis.copied"));
    } catch (error) {
      console.error("Could not copy", error);
    }
  }
</script>

  <div class="rounded-xl border border-border bg-surface px-4 py-3">
    <div class="flex flex-wrap items-center gap-2">
      <b class="text-[13px] text-text-bright">{title}</b>
      <span class="rounded-full px-2 py-px text-[10.5px] font-semibold {BADGE[f.kind]}">{$_(`diagnosis.kinds.${f.kind}`)}</span>
      {#if f.count > 0}
        <span class="ml-auto text-[11px] text-text-muted">{$_("diagnosis.times", { values: { count: f.count } })} · {f.thisBoot ? $_("diagnosis.thisBoot") : $_("diagnosis.earlier")}</span>
      {/if}
    </div>
    {#if f.reasons.length}
      <ul class="mt-1.5 list-disc pl-5 text-text">
        {#each f.reasons as r}<li>{reasonText(r)}</li>{/each}
      </ul>
    {/if}
    {#if f.firstUnix && f.lastUnix}
      <p class="mt-2 text-[10.5px] text-text-muted">{stamp(f.firstUnix)} → {stamp(f.lastUnix)}</p>
    {/if}

    {#each f.fixes as fix}
      <div class="mt-3 rounded-lg border border-primary/40 bg-primary/5 px-3 py-2.5">
        <p class="text-[10.5px] font-semibold tracking-[0.07em] text-text-muted uppercase">{$_("diagnosis.change")}</p>
        {#each fix.steps as s}<p class="mt-1 text-[11.5px] text-text-bright">{stepText(s)}</p>{/each}
        <button class="mt-2.5 flex items-center gap-1.5 rounded-md border border-primary bg-primary px-3 py-1 font-semibold text-white hover:bg-primary-hover disabled:opacity-40" disabled={acting} on:click={() => onFix(fix)}>
          <Wrench size={13} />{$_(`diagnosis.fix.${fix.kind}`, { values: { target: fix.target } })}
        </button>
      </div>
    {/each}
    {#if !f.fixes.length}
      <p class="mt-2 text-[11px] text-text-muted">{$_("diagnosis.noRepair")}</p>
    {/if}

    {#if f.context.length}
      <div class="mt-3">
        <p class="text-[11px] text-text-muted">{$_("diagnosis.context")}:</p>
        <pre class="mt-1 whitespace-pre-wrap break-words rounded-lg border border-border bg-[#161618] px-2.5 py-1.5 font-mono text-[11px] text-text-muted">{f.context.join("\n")}</pre>
      </div>
    {/if}
    {#each f.samples as sample}
      <div class="mt-2 flex items-start gap-2 rounded-lg border border-border bg-[#161618] px-2.5 py-1.5">
        <code class="min-w-0 flex-1 whitespace-pre-wrap break-words font-mono text-[11.5px] text-[#d1d5db]">{sample}</code>
        <button class="shrink-0 text-text-muted hover:text-text-bright" title={$_("diagnosis.copy")} aria-label={$_("diagnosis.copy")} on:click={() => copy(sample)}><Copy size={13} /></button>
      </div>
    {/each}
    {#if f.subject !== "system"}
      <div class="mt-2 flex">
        <button class="ml-auto text-[11px] text-primary hover:underline" on:click={onLogs}>{$_("diagnosis.logs")} →</button>
      </div>
    {/if}
  </div>
