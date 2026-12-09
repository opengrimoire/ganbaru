<script lang="ts">
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { getEventColor } from "$lib/calendar/utils";
  import type { EventColor } from "$lib/calendar/types";
  import ChatIconTile from "$lib/components/chat/identity/ChatIconTile.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";

  /** The ninth event color, a warm yellow that reads as a warning beside the device avatars. */
  const SYNC_WARNING_COLOR: EventColor = 8;

  /** Profile-picture-like tile with a warning sign, shown beside each sync warning where devices are listed. */
  let { label, size = 24 }: { label: string; size?: number } = $props();

  const theme = getTheme();
  const color = $derived(getEventColor(SYNC_WARNING_COLOR, theme.current));
</script>

<ChatIconTile {size} {label} background={color.bg} color={color.text}>
  <TriangleAlert size={Math.round(size * 0.58)} aria-hidden="true" />
</ChatIconTile>
