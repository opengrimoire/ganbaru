<script lang="ts">
  import MobileKeptPlace from "./MobileKeptPlace.svelte";
  import KeptPlaceBackLayer from "./KeptPlaceBackLayer.test.svelte";

  let { hidden, onBack }: { hidden: () => boolean; onBack: () => void } = $props();
</script>

<MobileKeptPlace place="projects" hidden={hidden()}>
  <KeptPlaceBackLayer {onBack} />
</MobileKeptPlace>
