<script lang="ts">
  import { personSecondaryName, type NamedPerson } from "$lib/contacts/names";
  import { cn } from "$lib/utils";

  /**
   * A person's display name, with the full name they share as a muted second line when it differs. Rows that pick or
   * show contacts use it so people are recognizable by either name.
   */
  let { person, nameClass = "" }: { person: NamedPerson; nameClass?: string } = $props();

  const secondary = $derived(personSecondaryName(person));
</script>

<span class="flex min-w-0 flex-1 flex-col text-start">
  <span class={cn("truncate", nameClass)} dir="auto">{person.displayName}</span>
  {#if secondary}<span class="truncate text-panel-detail text-muted-foreground" dir="auto">{secondary}</span>{/if}
</span>
