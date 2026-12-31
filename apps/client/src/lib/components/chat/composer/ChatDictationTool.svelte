<!-- @component The microphone among the tools of a Chat composer, which becomes the dictation pill while it listens. -->
<script lang="ts">
  import DictationControl from "$lib/components/dictation/DictationControl.svelte";

  let { place, disabled, disabledReason }: {
    /** The editor that takes the words. */
    place: HTMLElement | undefined;
    disabled: boolean;
    disabledReason?: string;
  } = $props();
</script>

<DictationControl
  {place}
  {disabled}
  {disabledReason}
  iconSize={15}
  buttonClass="tool-button grid size-(--composer-button-size,1.9rem) shrink-0 place-items-center rounded-lg text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-45 pointer-coarse:size-11"
/>
