<script lang="ts" module>
  /** Avatar size beside a Settings row label, matching its two-line name and detail. */
  export const SETTINGS_ROW_AVATAR_SIZE = 32;
</script>

<script lang="ts">
  import Monitor from "@lucide/svelte/icons/monitor";
  import RadioTower from "@lucide/svelte/icons/radio-tower";
  import Server from "@lucide/svelte/icons/server";
  import Smartphone from "@lucide/svelte/icons/smartphone";
  import { getEventColor } from "$lib/calendar/utils";
  import type { EventColor } from "$lib/calendar/types";
  import ChatIconTile from "$lib/components/chat/identity/ChatIconTile.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import type { OtherDeviceKind } from "./updates-control";

  /** The 20th event color, shared by every device avatar so they read as one group beside the CLI logos. */
  const DEVICE_AVATAR_COLOR: EventColor = 19;

  /** Profile-picture-like tile with the icon of a device, server, or relay, shown wherever devices are listed. */
  let { kind, label, size = 24 }: { kind: OtherDeviceKind; label: string; size?: number } = $props();

  const theme = getTheme();
  const color = $derived(getEventColor(DEVICE_AVATAR_COLOR, theme.current));
  const Icon = $derived(kind === "phone" ? Smartphone : kind === "server" ? Server : kind === "relay" ? RadioTower : Monitor);
</script>

<ChatIconTile {size} {label} background={color.bg} color={color.text}>
  <Icon size={Math.round(size * 0.58)} aria-hidden="true" />
</ChatIconTile>
