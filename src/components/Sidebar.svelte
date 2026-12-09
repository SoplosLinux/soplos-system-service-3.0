<script lang="ts">
  import type { ComponentType } from "svelte";
  import { Sun, Moon, Globe } from "lucide-svelte";
  import { _, locale } from "svelte-i18n";
  import { theme, toggleTheme } from "../lib/theme";
  import { sessionLabel, type EnvironmentInfo } from "../lib/environment";
  import { SUPPORTED_LOCALES, LOCALE_NAMES, setLocale, type SupportedLocale } from "../i18n";

  export let tabs: { id: string; icon: ComponentType; label: string; group?: string }[];
  export let active: string;
  export let onSelect: (id: string) => void;
  export let appVersion = "";
  export let envInfo: EnvironmentInfo | null = null;
  export let onAbout: () => void;

  // "3.0.0-1" is shown as "3.0.0" and "3.0.0-1-beta" as "3.0.0-beta":
  // the package revision stays out.
  $: cleanVersion = appVersion.replace(/-\d+(?=-|$)/, "");
  $: footerLabel = [sessionLabel(envInfo), cleanVersion].filter(Boolean).join(" · ") || "Soplos System Service";

  const onLanguageChange = (e: Event) => setLocale((e.currentTarget as HTMLSelectElement).value as SupportedLocale);
</script>

<aside class="flex w-[214px] shrink-0 flex-col gap-px overflow-auto border-r border-border bg-panel px-2 py-2.5" data-tauri-drag-region>
  <div class="flex items-center gap-2 px-2 pb-2 pt-1 text-[15px] font-bold text-text-bright">
    <img src="/assets/icons/org.soplos.systemservice.png" alt="Soplos" class="h-6 w-6 shrink-0 object-contain" />
    <span class="whitespace-nowrap">{$_("app.name")}</span>
  </div>

  <nav class="flex min-h-0 flex-1 flex-col gap-px overflow-y-auto">
    {#each tabs as tab, i}
      {#if tab.group && tab.group !== tabs[i - 1]?.group}
        <p class="px-2 pb-[3px] pt-2.5 text-[10px] tracking-[0.08em] text-text-muted uppercase">{tab.group}</p>
      {/if}
      <button
        class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left transition-colors
          {active === tab.id ? 'bg-primary/15 font-semibold text-primary' : 'text-text-muted hover:bg-surface-2'}"
        on:click={() => onSelect(tab.id)}
      >
        <svelte:component this={tab.icon} size={15} class="shrink-0" />
        <span class="min-w-0 flex-1 leading-tight">{tab.label}</span>
      </button>
    {/each}
  </nav>

  <div class="mt-3 flex flex-col gap-2.5">
    <div class="flex items-center gap-1.5 px-1">
      <Globe size={13} class="shrink-0 text-text-muted" />
      <select
        class="min-w-0 flex-1 appearance-none rounded border border-border bg-surface-2 px-1.5 py-1 text-[0.68rem] text-text-bright outline-none focus-visible:ring-2 focus-visible:ring-primary/60"
        value={$locale}
        title={$_("sidebar.language")}
        on:change={onLanguageChange}
      >
        {#each SUPPORTED_LOCALES as code}
          <option value={code}>{LOCALE_NAMES[code]}</option>
        {/each}
      </select>
    </div>
    <div class="flex items-center gap-2 border-t border-border px-1 pt-2.5">
      <button
        class="shrink-0 rounded p-1 text-text-muted hover:bg-surface hover:text-text-bright"
        on:click={toggleTheme}
        title={$theme === "dark" ? $_("sidebar.switchToLight") : $_("sidebar.switchToDark")}
      >
        <svelte:component this={$theme === "dark" ? Moon : Sun} size={14} />
      </button>
      <button class="text-[0.62rem] text-text-muted hover:text-text-bright hover:underline" title={$_("sidebar.aboutTooltip")} on:click={onAbout}>
        {footerLabel}
      </button>
    </div>
  </div>
</aside>
