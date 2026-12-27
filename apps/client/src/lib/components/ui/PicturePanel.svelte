<script lang="ts" module>
  /** The icon a picture can show in place of the initials. */
  export interface PicturePanelIconChoice {
    /** Name of the chosen icon, or null before one is chosen. */
    icon: string | null;
    /** Whether the picture shows the icon. */
    shown: boolean;
    /** Receives the chosen icon and whether it shows. */
    onChange: (icon: string, shown: boolean) => void;
  }
</script>

<script lang="ts">
  import { tick } from "svelte";
  import Crop from "@lucide/svelte/icons/crop";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import Trash2 from "@lucide/svelte/icons/trash";
  import type { EventColor } from "$lib/calendar/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import PictureIconButton from "$lib/components/ui/PictureIconButton.svelte";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import Switch from "$lib/components/ui/Switch.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { anchoredPanelStyle } from "$lib/utils/anchored-panel";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  /** The choices behind a picture: an image with its crop, an icon where the picture can have one, and the color shown without an image. */
  let {
    anchor,
    label,
    align = "end",
    hasImage,
    useImage,
    iconChoice = null,
    color,
    busy = false,
    onUpload,
    onAdjust,
    onRemove,
    onUseImageChange,
    onColorChange,
    onClose,
  }: {
    anchor: HTMLElement;
    /** Names the panel, such as whose picture it edits. */
    label: string;
    /** The edge of the anchor the panel lines up with. */
    align?: "start" | "end";
    hasImage: boolean;
    useImage: boolean;
    /** The icon of a project or a group. A person has none, so the panel leaves the choice out. */
    iconChoice?: PicturePanelIconChoice | null;
    /** The current color, or null while the picture keeps the neutral surface. */
    color: EventColor | null;
    busy?: boolean;
    onUpload: () => void;
    onAdjust: () => void;
    onRemove: () => void;
    onUseImageChange: (useImage: boolean) => void;
    onColorChange: (color: EventColor) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
  const mobileShell = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const mobileBackStack = getMobileBackStack();
  const androidSystemBackAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back");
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

  let iconButton = $state<ReturnType<typeof PictureIconButton> | null>(null);
  let iconPickerOpen = $state(false);

  function toggleUseIcon(choice: PicturePanelIconChoice, next: boolean): void {
    if (choice.icon !== null) choice.onChange(choice.icon, next);
    else if (next) iconButton?.open();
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
      // The icon picker inside the panel closes first.
      if (iconPickerOpen) return false;
      event.preventDefault();
      onClose();
      anchor.focus();
      return true;
    });
    const deactivateMobileBack = androidSystemBackAvailable
      ? mobileBackStack.activate({ handle: () => onClose() })
      : () => undefined;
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
        deactivateMobileBack();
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
  data-floating-root
  class="surface-floating z-80 flex flex-col overflow-hidden focus:outline-none"
>
  <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto">
    <p class="menu-label">{t("settings.profileIdentity.imageHeading")}</p>
    <label class="menu-item cursor-pointer">
      <span class="min-w-0 flex-1 truncate">{t("settings.profileIdentity.useImage")}</span>
      <Switch
        size="compact"
        checked={hasImage ? useImage : uploadRequested && busy}
        ariaLabel={t("settings.profileIdentity.useImage")}
        onChange={toggleUseImage}
      />
    </label>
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

    {#if iconChoice}
      <p class="menu-label">{t("settings.profileIdentity.iconHeading")}</p>
      <label class="menu-item cursor-pointer">
        <span class="min-w-0 flex-1 truncate">{t("settings.profileIdentity.useIcon")}</span>
        <Switch
          size="compact"
          checked={iconChoice.shown}
          ariaLabel={t("settings.profileIdentity.useIcon")}
          onChange={(next) => toggleUseIcon(iconChoice, next)}
        />
      </label>
      <!-- The picker wraps its button in a span, which takes the row's width. -->
      <div class="flex flex-col *:w-full">
        <PictureIconButton
          bind:this={iconButton}
          icon={iconChoice.icon}
          class="menu-item"
          onChange={(chosen) => iconChoice.onChange(chosen, true)}
          onOpenChange={(open) => (iconPickerOpen = open)}
        />
      </div>

      <div class="menu-separator" aria-hidden="true"></div>
    {/if}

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
  </div>
</div>
