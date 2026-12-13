<script lang="ts">
  import { tick, type Snippet } from "svelte";
  import Crop from "@lucide/svelte/icons/crop";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import Trash2 from "@lucide/svelte/icons/trash";
  import type { EventColor } from "$lib/calendar/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getTheme } from "$lib/stores/theme.svelte";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { anchoredPanelStyle } from "$lib/utils/anchored-panel";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  /** The choices behind a picture: an image with its crop, and the color shown without one. */
  let {
    anchor,
    label,
    align = "end",
    hasImage,
    useImage,
    color,
    busy = false,
    onUpload,
    onAdjust,
    onRemove,
    onUseImageChange,
    onColorChange,
    onClose,
    children,
  }: {
    anchor: HTMLElement;
    /** Names the panel, such as whose picture it edits. */
    label: string;
    /** The edge of the anchor the panel lines up with. */
    align?: "start" | "end";
    hasImage: boolean;
    useImage: boolean;
    /** The current color, or null while the picture keeps the neutral surface. */
    color: EventColor | null;
    busy?: boolean;
    onUpload: () => void;
    onAdjust: () => void;
    onRemove: () => void;
    onUseImageChange: (useImage: boolean) => void;
    onColorChange: (color: EventColor) => void;
    onClose: () => void;
    /** More choices about what the picture stands for, after the color. */
    children?: Snippet;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
  /** Touch keeps the wider panel so swatches stay large enough to tap. */
  const panelWidth = mobileShell ? FLOATING_WIDTH.lg : FLOATING_WIDTH.sm;

  /** Set while turning the switch on without an image starts an upload; it shows on until the picker settles. */
  let uploadRequested = $state(false);

  function toggleUseImage(next: boolean): void {
    if (hasImage) {
      onUseImageChange(next);
      return;
    }
    if (!next || busy) return;
    uploadRequested = true;
    onUpload();
  }

  /** Anchor the panel to the picture and close it on outside pointer or Escape. */
  function floatPanel(node: HTMLDivElement) {
    const portaled = portal(node, anchor.closest<HTMLElement>("[data-floating-root]") ?? document.body);
    const place = () => {
      if (!anchor.isConnected) return;
      node.style.cssText = anchoredPanelStyle({
        triggerRect: anchor.getBoundingClientRect(),
        viewportWidth: window.innerWidth,
        viewportHeight: window.innerHeight,
        preferredWidth: panelWidth,
        contentHeight: node.scrollHeight,
        horizontalAlign: align,
      });
    };
    const outside = (event: Event) => {
      if (event.target instanceof Node && !node.contains(event.target) && !anchor.contains(event.target)) onClose();
    };
    // Above the dialog or screen that holds the picture, so Escape closes only the panel.
    const deactivateKeyboard = activateIsolatingKeyboardLayer((event) => {
      if (event.key !== "Escape") return trapModalTabKey(node, event);
      event.preventDefault();
      onClose();
      anchor.focus();
      return true;
    });
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(place);
    observer?.observe(node);
    observer?.observe(anchor);
    window.addEventListener("resize", place);
    window.addEventListener("scroll", place, true);
    window.addEventListener("pointerdown", outside, true);
    void tick().then(() => {
      place();
      node.focus({ preventScroll: true });
    });
    return {
      destroy() {
        observer?.disconnect();
        window.removeEventListener("resize", place);
        window.removeEventListener("scroll", place, true);
        window.removeEventListener("pointerdown", outside, true);
        deactivateKeyboard();
        portaled.destroy();
      },
    };
  }
</script>

<div
  use:floatPanel
  role="dialog"
  tabindex="-1"
  aria-label={label}
  aria-busy={busy}
  data-app-floating-surface
  class="surface-floating z-80 flex flex-col overflow-hidden focus:outline-none"
>
  <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto">
    <p class="menu-label">{t("settings.profileIdentity.imageHeading")}</p>
    <div class="flex min-h-(--panel-row-height) w-full min-w-0 items-center gap-2 px-2">
      <span class="min-w-0 flex-1 truncate">{t("settings.profileIdentity.useImage")}</span>
      <Switch
        size="compact"
        checked={hasImage ? useImage : uploadRequested && busy}
        ariaLabel={t("settings.profileIdentity.useImage")}
        onChange={toggleUseImage}
      />
    </div>
    <button type="button" class="menu-item" disabled={busy} onclick={() => { uploadRequested = false; onUpload(); }}>
      <ImagePlus strokeWidth={1.75} aria-hidden="true" />
      <span class="min-w-0 flex-1 truncate">
        {t(hasImage ? "settings.profileIdentity.replacePicture" : "settings.profileIdentity.uploadPicture")}
      </span>
    </button>
    {#if hasImage}
      <button type="button" class="menu-item" disabled={busy} onclick={onAdjust}>
        <Crop strokeWidth={1.75} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("settings.profileIdentity.adjustPicture")}</span>
      </button>
      <button type="button" class="menu-item menu-item-destructive" disabled={busy} onclick={onRemove}>
        <Trash2 strokeWidth={1.75} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("settings.profileIdentity.removePicture")}</span>
      </button>
    {/if}

    <div class="menu-separator" aria-hidden="true"></div>

    <p class="menu-label">{t("settings.profileIdentity.colorHeading")}</p>
    <div class="px-2 pt-1 pb-2">
      <ColorSwatchGrid
        selected={color}
        theme={theme.current}
        label={t("settings.profileIdentity.colorHeading")}
        swatchLabel={(_slot, index) => t("settings.profileIdentity.selectColor", index + 1)}
        touch={mobileShell}
        onSelect={(slot) => onColorChange(slot)}
      />
    </div>
    {@render children?.()}
  </div>
</div>
