<script lang="ts">
  import {
    PROJECT_VIEW_TYPE_ICONS,
    projectViewTypeLabel,
  } from "$lib/components/projects/sidebar/project-view-presentation";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { COMPACT_IDENTITY_ICON_SIZE, COMPACT_IDENTITY_ICON_STROKE_WIDTH } from "$lib/icon-sizing";
  import type { ProjectViewType } from "$lib/projects/types";

  /**
   * The open view of the Novel project in a desktop welcome scene's breadcrumb, with the separator before it, drawn as
   * the project view crumb draws it.
   */
  let { view, terminal = false }: {
    view: ProjectViewType;
    /** Whether the breadcrumb ends at the view. */
    terminal?: boolean;
  } = $props();

  const { t } = getLocalization();
  const Icon = $derived(PROJECT_VIEW_TYPE_ICONS[view]);
</script>

<span class="shrink-0 px-0.5 font-semibold text-muted-foreground">/</span>
<span class="flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5">
  <Icon size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="shrink-0" />
  <span class="truncate">{projectViewTypeLabel(t, view)}</span>
  {#if terminal}
    <WorkspaceBreadcrumbTerminalIcon kind="chevron" class="shrink-0 text-muted-foreground" />
  {/if}
</span>
