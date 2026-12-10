<script lang="ts">
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Brush from "@lucide/svelte/icons/brush";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Eraser from "@lucide/svelte/icons/eraser";
  import Highlighter from "@lucide/svelte/icons/highlighter";
  import LassoSelect from "@lucide/svelte/icons/lasso-select";
  import Pen from "@lucide/svelte/icons/pen";
  import Redo2 from "@lucide/svelte/icons/redo-2";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import WelcomeQuickNotesSketch from "$lib/components/vault/welcome/WelcomeQuickNotesSketch.svelte";
  import { cn } from "$lib/utils";
  import { QUICK_NOTES_DRAWING_HEIGHT, QUICK_NOTES_DRAWING_WIDTH } from "$lib/vault/welcome-quick-notes-scene";

  /**
   * The welcome scene's drawing editor, drawn as the drawing editor draws itself over the whole screen: its top bar with
   * the back arrow that brings the drawing into the note, the page the sketch is drawn on `progress` of the way with the
   * pen's tip named for the pointer or finger to follow, and the tools along the bottom with the pen chosen.
   */
  let { opacity, progress, mobile, doneHovered }: { opacity: number; progress: number; mobile: boolean; doneHovered: boolean } = $props();

  /** The pen's color, which underlines the chosen pen, as the toolbar draws it. */
  const PEN_COLOR = "#202124";
  /** The top bar's controls and the bottom toolbar's tools, at a touch size on a phone, as the editor draws them. */
  const CONTROL_CLASS = $derived(cn("flex shrink-0 items-center justify-center rounded-floating-item text-muted-foreground", mobile ? "size-11" : "size-8"));
  const TOOL_CLASS = $derived(cn("relative flex shrink-0 items-center justify-center rounded-floating-item text-muted-foreground", mobile ? "size-11" : "size-10"));
  const TOOLS = [
    { name: "select", icon: LassoSelect },
    { name: "eraser", icon: Eraser },
    { name: "pen", icon: Pen },
    { name: "marker", icon: Brush },
    { name: "highlighter", icon: Highlighter },
  ] as const;
</script>

<div data-scene-cover class="absolute inset-0 z-40 flex flex-col bg-background text-foreground" style:opacity={opacity < 1 ? opacity : undefined}>
  <div class="flex h-12 shrink-0 items-center gap-1 px-2">
    <span data-cursor="quick-notes-drawing-done" data-scene-hover="drawing-done" class={cn(CONTROL_CLASS, doneHovered && "bg-accent text-accent-foreground")}><ArrowLeft class="size-5" strokeWidth={1.5} /></span>
    <span class="min-w-0 flex-1"></span>
    <!-- Undo turns on once something is drawn; nothing is undone, so Redo stays off. -->
    <span class={cn(CONTROL_CLASS, progress <= 0 && "opacity-40")}><Undo2 class="size-5" strokeWidth={1.5} /></span>
    <span class={cn(CONTROL_CLASS, "opacity-40")}><Redo2 class="size-5" strokeWidth={1.5} /></span>
    <span class={CONTROL_CLASS}><EllipsisVertical class="size-5" strokeWidth={1.5} /></span>
  </div>
  <!-- The page keeps its shape within the room it has, centered on the muted canvas. -->
  <div class="welcome-drawing-canvas relative flex min-h-0 flex-1 items-center justify-center bg-muted" style:--page-aspect={QUICK_NOTES_DRAWING_WIDTH / QUICK_NOTES_DRAWING_HEIGHT}>
    <WelcomeQuickNotesSketch class="welcome-drawing-page shadow-sm" {progress} pen />
  </div>
  <div class="flex shrink-0 justify-center px-2 py-1.5">
    <div class="flex items-center gap-1">
      {#each TOOLS as tool (tool.name)}
        {@const active = tool.name === "pen"}
        <span class={cn(TOOL_CLASS, active && "bg-accent text-accent-foreground")}>
          <tool.icon class="size-5" strokeWidth={1.5} />
          {#if active}<span class="absolute inset-x-2.5 bottom-1 h-0.5 rounded-full" style:background-color={PEN_COLOR}></span>{/if}
        </span>
      {/each}
    </div>
  </div>
</div>

<style>
  /* The page fits the canvas both ways at its own shape, with a margin around it. */
  .welcome-drawing-canvas { container-type:size; }
  .welcome-drawing-canvas :global(.welcome-drawing-page) { width:min(100cqw - 2rem, (100cqh - 2rem) * var(--page-aspect)); }
</style>
