<script lang="ts">
  import Monitor from "@lucide/svelte/icons/monitor";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import type { EnrolledDevice } from "$lib/api/sync-devices";

  /** The heading of an add device modal: the other device's icon and name. A device of unknown kind shows as a computer. */
  let { id, kind, label }: { id: string; kind: EnrolledDevice["kind"]; label: string } = $props();
</script>

<h2 {id} class="flex w-full min-w-0 items-center justify-center gap-2 text-base font-semibold text-foreground">
  {#if kind === "phone"}
    <Smartphone size={18} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
  {:else}
    <Monitor size={18} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
  {/if}
  <span class="min-w-0 truncate" dir="auto">{label}</span>
</h2>
