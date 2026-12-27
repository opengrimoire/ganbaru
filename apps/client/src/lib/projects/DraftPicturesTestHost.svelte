<script lang="ts">
  import { createDraftPictures } from "./draft-pictures.svelte";

  /** Gives a test the draft pictures of a component it can unmount. */
  let { onReady }: { onReady: (drafts: ReturnType<typeof createDraftPictures<string>>) => void } = $props();

  // svelte-ignore state_referenced_locally
  onReady(createDraftPictures<string>(() => 18));
</script>
