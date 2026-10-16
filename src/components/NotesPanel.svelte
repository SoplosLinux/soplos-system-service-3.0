<script lang="ts">
  import { _ } from "svelte-i18n";
  import { NOTES } from "../lib/notes";
  import Card from "./Card.svelte";

  // Explanation of the page on screen, shown beside it when Notes is on.
  export let page: string;

  $: notes = NOTES[page];
</script>

{#if notes}
  <div class="content-scroll flex min-h-0 min-w-0 flex-col gap-3 overflow-y-auto">
    <Card title={$_("notes.whatTitle")}>
      <p>{$_(notes.what)}</p>
    </Card>
    <Card title={$_("notes.stepsTitle")}>
      <ol class="list-inside list-decimal space-y-1.5 text-[11.5px]">
        {#each notes.steps as step}
          <li>{$_(step)}</li>
        {/each}
      </ol>
    </Card>
    <Card title={$_("notes.knowTitle")}>
      <p class="text-[11.5px]">{$_(notes.know)}</p>
    </Card>
  </div>
{/if}
