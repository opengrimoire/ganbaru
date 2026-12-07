<script lang="ts">
  import Minus from "@lucide/svelte/icons/minus";
  import Square from "@lucide/svelte/icons/square";
  import X from "@lucide/svelte/icons/x";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, type Snippet } from "svelte";
  import WindowResizeHandles from "$lib/components/WindowResizeHandles.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { isCloseWindowShortcut } from "$lib/windows/title-bar-shortcuts";

  /**
   * The desktop window around every onboarding screen: a draggable title bar with the window buttons, resize handles
   * while the window is not maximized, and the close shortcut, which quits since no workspace is open yet. With
   * `onClose`, the close button and shortcut call it instead of quitting, for the temporary tour replay over an open
   * workspace during development.
   */
  let {
    class: className = "",
    onClose,
    children,
  }: { class?: string; onClose?: () => void; children: Snippet } = $props();

  const { t } = getLocalization();
  const appWindow = getCurrentWindow();
  let isMaximized = $state(true);

  function requestQuit(): void {
    if (onClose) onClose();
    else void invoke("force_quit");
  }

  onMount(() => {
    let disposed = false;
    let cleanupResize: (() => void) | undefined;
    function handleGlobalShortcut(event: KeyboardEvent): void {
      if (!isCloseWindowShortcut(event)) return;
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      requestQuit();
    }

    void appWindow.isMaximized().then((value) => {
      if (!disposed) isMaximized = value;
    });
    void appWindow.onResized(() => {
      if (disposed) return;
      void appWindow.isMaximized().then((value) => {
        if (!disposed) isMaximized = value;
      });
    }).then((unlisten) => {
      if (disposed) unlisten();
      else cleanupResize = unlisten;
    });
    window.addEventListener("keydown", handleGlobalShortcut, { capture: true });
    return () => {
      disposed = true;
      cleanupResize?.();
      window.removeEventListener("keydown", handleGlobalShortcut, { capture: true });
    };
  });
</script>

<main class={cn("relative h-screen w-screen overflow-hidden bg-background text-foreground", className)}>
  <div class="flex h-full min-h-0 flex-col">
    <header data-tauri-drag-region class="flex h-(--titlebar-h) shrink-0 items-center justify-end bg-background text-foreground">
      <div data-tauri-drag-region class="min-w-0 flex-1 self-stretch"></div>
      <div class="flex h-full">
        <button
          type="button"
          aria-label={t("common.minimize")}
          onclick={() => void appWindow.minimize()}
          class="flex h-full w-10 items-center justify-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
        >
          <Minus size={14} strokeWidth={1.8} />
        </button>
        <button
          type="button"
          aria-label={isMaximized ? t("common.restore") : t("common.maximize")}
          onclick={() => void appWindow.toggleMaximize()}
          class="flex h-full w-10 items-center justify-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
        >
          <Square size={12} strokeWidth={1.8} />
        </button>
        <button
          type="button"
          aria-label={t("window.close")}
          onclick={requestQuit}
          class="flex h-full w-10 items-center justify-center text-muted-foreground transition-colors hover:bg-destructive hover:text-destructive-foreground"
        >
          <X size={15} strokeWidth={2} />
        </button>
      </div>
    </header>
    <div class="min-h-0 flex-1 bg-background">
      {@render children()}
    </div>
  </div>
  <WindowResizeHandles disabled={isMaximized} />
</main>
