<!--
  @component
  Keeps the speech models of this device in step with the languages the user dictates in, wherever they chose them.
-->
<script lang="ts">
  import { untrack } from "svelte";
  import { getDictationLanguages } from "$lib/stores/dictation-languages.svelte";

  let { host }: {
    /** Whether this window asks for the downloads. The other windows only follow them. */
    host: boolean;
  } = $props();

  const languages = getDictationLanguages();
  const wanted = $derived(languages.enabled.join(" "));

  void languages.follow();

  $effect(() => {
    void wanted;
    if (host) untrack(() => void languages.download());
  });
</script>

<svelte:window ononline={() => { if (host) void languages.download(); }} />
