<script lang="ts">
  import { getMobileBackStack } from "../../stores/mobile-back-stack.svelte";

  let { onBack }: { onBack: () => void } = $props();

  const mobileBackStack = getMobileBackStack();

  $effect(() => mobileBackStack.activate({ handle: () => onBack() }));
</script>
