<!--
  @component
  The phone player page exists only in the phone build, so desktop shows nothing here.
-->
<script lang="ts">
  import type { MusicMobileSheetProps } from "./sheet-props";

  // The bindings are declared so the panel can bind them in either build.
  let { panel = $bindable(null), soundscapeControl = $bindable(null) }: MusicMobileSheetProps = $props();
</script>
