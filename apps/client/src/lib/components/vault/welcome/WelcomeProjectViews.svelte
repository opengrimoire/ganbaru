<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import Settings from "@lucide/svelte/icons/settings";
  import { projectViewTypeLabel } from "$lib/components/projects/sidebar/project-view-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { ProjectViewType } from "$lib/projects/types";
  import { cn } from "$lib/utils";

  /**
   * The views of the Novel project in a desktop welcome scene's workspace header, drawn as the project view strip draws
   * them: the views a new project starts with, the buttons that add a view and open the project settings, and the
   * divider before the header's own actions. The views give up their room first in a narrow header.
   */
  let {
    active,
    settingsOpen = false,
    settingsCursor,
  }: {
    /** The type of the view that is showing. */
    active: ProjectViewType;
    /** Whether the project settings are open, which marks their button. */
    settingsOpen?: boolean;
    /** The name the scene's pointer finds the settings button by. */
    settingsCursor?: string;
  } = $props();

  const { t } = getLocalization();
  const VIEWS = ["dashboard", "list", "notes", "chat"] as const satisfies readonly ProjectViewType[];
  const ICON_SIZE = 14;
  const ICON_STROKE_WIDTH = 1.75;
</script>

<div class="flex min-w-14.5 shrink-3 items-center gap-0.5">
  <div class="flex min-w-0 items-center gap-0.5 overflow-hidden">
    {#each VIEWS as view (view)}
      <span
        class={cn(
          "flex h-6 max-w-40 shrink-0 items-center rounded-md px-2 text-xs font-medium",
          view === active ? "text-foreground" : "text-muted-foreground",
        )}
      >
        <span class="truncate">{projectViewTypeLabel(t, view)}</span>
      </span>
    {/each}
  </div>
  <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground">
    <Plus size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
  </span>
  <span data-cursor={settingsCursor} class={cn("relative flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground", settingsOpen && "bg-accent")}>
    <Settings size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
  </span>
</div>
<span class="mx-1 h-4 w-px shrink-0 bg-border"></span>
