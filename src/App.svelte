<script lang="ts">
  import { onMount, setContext, type ComponentType } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { _ } from "svelte-i18n";
  import { Eye, RefreshCw, Stethoscope, LayoutDashboard, Server, Clock, ScrollText, Zap, Timer, History } from "lucide-svelte";
  import Sidebar from "./components/Sidebar.svelte";
  import { readEnvironment, type EnvironmentInfo } from "./lib/environment";
  import { busy, modalDepth, reloadTick, showNotes } from "./lib/ui";
  import { NOTES } from "./lib/notes";
  import Overview from "./views/Overview.svelte";
  import Services from "./views/Services.svelte";
  import Timers from "./views/Timers.svelte";
  import Logs from "./views/Logs.svelte";
  import Optimization from "./views/Optimization.svelte";
  import Boot from "./views/Boot.svelte";
  import HistoryView from "./views/History.svelte";
  import Diagnosis from "./views/Diagnosis.svelte";
  import NotesPanel from "./components/NotesPanel.svelte";
  import Toast from "./components/Toast.svelte";
  import AboutDialog from "./components/AboutDialog.svelte";
  import Hero from "./components/Hero.svelte";

  const DEFS: { id: string; icon: ComponentType; group?: string }[] = [
    { id: "overview", icon: LayoutDashboard },
    { id: "services", icon: Server, group: "manage" },
    { id: "timers", icon: Clock, group: "manage" },
    { id: "logs", icon: ScrollText, group: "manage" },
    { id: "diagnosis", icon: Stethoscope, group: "manage" },
    { id: "optimization", icon: Zap, group: "performance" },
    { id: "boot", icon: Timer, group: "performance" },
    { id: "history", icon: History, group: "activity" },
  ];

  $: tabs = DEFS.map((d) => ({
    id: d.id,
    icon: d.icon,
    label: $_(`tabs.${d.id}`),
    description: $_(`descriptions.${d.id}`),
    group: d.group ? $_(`groups.${d.group}`) : undefined,
  }));

  let active = "overview";
  let appVersion = "";
  let aboutOpen = false;
  let envInfo: EnvironmentInfo | null = null;

  onMount(async () => {
    try {
      appVersion = await getVersion();
    } catch {
      appVersion = "";
    }
    try {
      envInfo = await readEnvironment();
    } catch (error) {
      console.error("Failed to read the desktop environment", error);
    }
  });

  // Views jump to another section through this (a "see all" link).
  setContext("navigate", (id: string) => (active = id));

  $: activeTab = tabs.find((t) => t.id === active)!;

  function reload() {
    reloadTick.update((n) => n + 1);
  }

  // F1 -> About, F5 -> reload, Ctrl+I -> notes, Ctrl+Q -> quit, Ctrl+Tab / Ctrl+Shift+Tab -> cycle sections.
  // Quiet while the About dialog is open (it closes itself with Esc/Enter).
  function handleKeydown(e: KeyboardEvent) {
    if (aboutOpen || $modalDepth > 0) return;
    if (e.key === "F1") {
      e.preventDefault();
      aboutOpen = true;
      return;
    }
    if (e.key === "F5") {
      e.preventDefault();
      reload();
      return;
    }
    if (!e.ctrlKey) return;
    if (e.key === "i" || e.key === "I") {
      e.preventDefault();
      if (active in NOTES) showNotes.update((v) => !v);
    } else if (e.key === "q" || e.key === "Q") {
      e.preventDefault();
      getCurrentWindow().close();
    } else if (e.code === "Tab") {
      e.preventDefault();
      const i = tabs.findIndex((t) => t.id === active);
      active = tabs[(i + (e.shiftKey ? -1 : 1) + tabs.length) % tabs.length].id;
    }
  }
  import WindowControls from "./components/WindowControls.svelte";
  import { frameless, maximized } from "./lib/window";
</script>

<svelte:window on:keydown={handleKeydown} />

<div class="relative h-screen bg-dark {$frameless && !$maximized ? 'window-card' : ''}">
{#if $frameless}
  <div class="absolute right-2 top-[5px] z-40"><WindowControls /></div>
{/if}
<div class="flex h-full overflow-hidden">
  <Sidebar {tabs} {active} onSelect={(id) => (active = id)} {appVersion} {envInfo} onAbout={() => (aboutOpen = true)} />

  <main class="flex min-w-0 flex-1 flex-col overflow-hidden">
    <Hero title={activeTab.label} description={activeTab.description} icon={activeTab.icon}>
      {#if active in NOTES}
        <button
          class="flex items-center gap-1.5 rounded-md border bg-black/45 px-[9px] py-1 hover:bg-black/60 {$showNotes ? 'border-primary text-primary' : 'border-white/25 text-white'}"
          aria-pressed={$showNotes}
          title="{$_('shell.notes')} (Ctrl+I)"
          on:click={() => showNotes.update((v) => !v)}
        >
          <Eye size={13} />
          {$_("shell.notes")}
        </button>
      {/if}
      <button
        class="rounded-md border border-white/25 bg-black/45 p-1.5 text-white hover:bg-black/60"
        title="{$_('shell.reload')} (F5)"
        on:click={reload}
      >
        <RefreshCw size={13} class={$busy ? "animate-spin" : ""} />
      </button>
    </Hero>
    <div class="grid min-h-0 flex-1 gap-3 p-4 [grid-template-rows:minmax(0,1fr)] {$showNotes && active in NOTES ? '[grid-template-columns:minmax(0,1fr)_290px]' : ''}">
      <div class="content-scroll -mr-4 flex min-h-0 min-w-0 flex-col overflow-y-auto pr-4">
        {#key active}
          {#if active === "overview"}
            <Overview />
          {:else if active === "services"}
            <Services />
          {:else if active === "timers"}
            <Timers />
          {:else if active === "logs"}
            <Logs />
          {:else if active === "optimization"}
            <Optimization />
          {:else if active === "boot"}
            <Boot />
          {:else if active === "history"}
            <HistoryView />
          {:else if active === "diagnosis"}
            <Diagnosis />
          {/if}
        {/key}
      </div>
      {#if $showNotes && active in NOTES}
        <NotesPanel page={active} />
      {/if}
    </div>
  </main>
</div>

{#if aboutOpen}
  <AboutDialog onClose={() => (aboutOpen = false)} />
{/if}

<Toast />
</div>
