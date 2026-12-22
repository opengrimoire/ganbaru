<script lang="ts">
  import Folder from "@lucide/svelte/icons/folder";
  import { projectIconAssetUrl } from "$lib/api/project-icons";
  import { getEventColor } from "$lib/calendar/utils";
  import { BUNDLED_PROJECT_ICONS } from "$lib/projects/icons/bundled-icons";
  import {
    parseProjectIcon,
    projectIconColorToEventColor,
  } from "$lib/projects/icons/values";
  import { loadLucideIconNode, readyLucideIconNode, type LucideIconDrawing } from "$lib/projects/icons/lucide-node";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import LucideNodeIcon from "$lib/components/icon-picker/LucideNodeIcon.svelte";

  let {
    name,
    size = 14,
    strokeWidth = 1.75,
    emojiScale = 1,
    class: className = "",
  }: {
    name?: string;
    size?: number;
    strokeWidth?: number;
    emojiScale?: number;
    class?: string;
  } = $props();

  const projects = useProjects();
  const theme = getTheme();

  let assetUrl = $state<string | null>(null);
  let lucideNode = $state.raw<LucideIconDrawing>(null);
  let assetRequestId = 0;
  let lucideRequestId = 0;

  const parsedIcon = $derived(parseProjectIcon(name));
  const customEmoji = $derived(
    parsedIcon.kind === "custom-emoji"
      ? projects.customEmojis.find((emoji) => emoji.id === parsedIcon.id)
      : undefined,
  );
  const relativeAssetPath = $derived(
    parsedIcon.kind === "asset"
      ? parsedIcon.relativePath
      : parsedIcon.kind === "custom-emoji"
        ? customEmoji?.assetPath
        : undefined,
  );
  const Icon = $derived(
    parsedIcon.kind === "lucide"
      ? BUNDLED_PROJECT_ICONS[parsedIcon.slug] ?? null
      : null,
  );
  /** The drawing of an icon that is not bundled but already loaded, so it shows in the first frame. */
  const readyNode = $derived(
    parsedIcon.kind === "lucide"
      ? readyLucideIconNode(parsedIcon.slug)
      : null,
  );
  const resolvedLucideNode = $derived(readyNode ?? lucideNode);
  const eventIconColor = $derived(
    parsedIcon.kind === "lucide"
      ? projectIconColorToEventColor(parsedIcon.color)
      : undefined,
  );
  const iconStyle = $derived(
    parsedIcon.kind === "lucide" && eventIconColor !== undefined
      ? `color: ${getEventColor(eventIconColor, theme.current).bg};`
      : undefined,
  );
  const emojiFontSize = $derived(Math.max(1, size * emojiScale));

  $effect(() => {
    const currentPath = relativeAssetPath;
    const requestId = ++assetRequestId;
    assetUrl = null;
    if (!currentPath) return;
    void projectIconAssetUrl(currentPath)
      .then((url) => {
        if (requestId === assetRequestId) assetUrl = url;
      })
      .catch(() => {
        if (requestId === assetRequestId) assetUrl = null;
      });
  });

  $effect(() => {
    const currentIcon = parsedIcon;
    const requestId = ++lucideRequestId;
    lucideNode = null;
    if (currentIcon.kind !== "lucide" || BUNDLED_PROJECT_ICONS[currentIcon.slug] || readyNode !== undefined) return;
    void loadLucideIconNode(currentIcon.slug)
      .then((drawing) => {
        if (requestId === lucideRequestId) lucideNode = drawing;
      })
      .catch(() => {
        if (requestId === lucideRequestId) lucideNode = null;
      });
  });
</script>

{#if parsedIcon.kind === "none"}
  <span class={className} style={`display: inline-block; width: ${size}px; height: ${size}px;`} aria-hidden="true"></span>
{:else if parsedIcon.kind === "emoji"}
  <span
    class={className}
    style={`display: inline-flex; width: ${size}px; height: ${size}px; align-items: center; justify-content: center; overflow: visible; font-size: ${emojiFontSize}px; line-height: 1;`}
    aria-hidden="true"
  >
    {parsedIcon.emoji}
  </span>
{:else if relativeAssetPath && assetUrl}
  <img
    src={assetUrl}
    alt=""
    class={className}
    style={`width: ${size}px; height: ${size}px; object-fit: cover; border-radius: 0.25rem;`}
  />
{:else if Icon}
  <Icon {size} {strokeWidth} class={className} style={iconStyle} />
{:else if resolvedLucideNode}
  <LucideNodeIcon iconNode={resolvedLucideNode} {size} {strokeWidth} class={className} style={iconStyle} />
{:else}
  <Folder {size} {strokeWidth} class={className} style={iconStyle} />
{/if}
