<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { onMount, tick } from "svelte";
  import AboutCredits from "$lib/components/settings/sections/AboutCredits.svelte";
  import AboutDependencies from "$lib/components/settings/sections/AboutDependencies.svelte";
  import AboutScholarship from "$lib/components/settings/sections/AboutScholarship.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { parseLicenseText } from "$lib/utils/license-text";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { SCHOLARSHIP_NAME, type AboutInformationKind } from "$lib/vault/about-information";
  import type { ShippedSoftware } from "$lib/vault/third-party-notices";
  import licenseText from "../../../../../../LICENSE?raw";

  const licenseBlocks = parseLicenseText(licenseText);
  /** The tallest the dialog gets. */
  const DIALOG_HEIGHT = "min(80%, 48rem)";

  let {
    kind,
    shipped,
    onClose,
  }: {
    kind: AboutInformationKind;
    /** The shipped software to list, for the kinds that show it. */
    shipped: readonly ShippedSoftware[];
    onClose: () => void;
  } = $props();
  const { t } = getLocalization();
  /** Whether the content has a search. The dialog then keeps its full height, so results do not resize it. */
  const hasSearch = $derived(kind !== "license" && kind !== "sounds" && kind !== "icons");
  const title = $derived.by(() => {
    switch (kind) {
      case "license": return t("vaultSetup.licenseButton");
      case "acknowledgments": return t("settings.about.acknowledgmentsHeading");
      case "sounds": return t("settings.about.soundEffects");
      case "icons": return t("settings.about.icons");
      case "rust": return t("settings.about.rustDependencies");
      case "npm": return t("settings.about.npmDependencies");
      case "other": return t("settings.about.otherSoftware");
      case "scholarship": return SCHOLARSHIP_NAME;
    }
  });
  let dialog = $state<HTMLDivElement | null>(null);
  let content = $state<HTMLDivElement | null>(null);

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) trapModalTabKey(dialog, event);
    if (event.key === "Escape") {
      event.preventDefault();
      onClose();
    }
    event.stopPropagation();
  }

  const mobileBackStack = getMobileBackStack();

  onMount(() => {
    const deactivateBack = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back")
      ? mobileBackStack.activate({ handle: onClose })
      : () => undefined;
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, content);
    });
    return () => {
      deactivateBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fixed z-90 flex items-center justify-center" style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);" onclick={onClose}>
  <div class="surface-backdrop absolute inset-0"></div>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div bind:this={dialog} role="dialog" aria-modal="true" aria-label={title} tabindex="-1" class="surface-dialog relative z-10 flex w-full max-w-2xl flex-col overflow-hidden py-6 pr-2 pl-6 outline-none sm:py-8 sm:pr-3 sm:pl-8" style:max-height={DIALOG_HEIGHT} style:height={hasSearch ? DIALOG_HEIGHT : undefined} onclick={(event) => event.stopPropagation()} onkeydown={handleKeydown}>
    <button type="button" aria-label={t("common.close")} class="absolute top-5 right-5 z-10 flex size-10 items-center justify-center rounded-full bg-card/90 text-muted-foreground transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring sm:top-6" onclick={onClose}>
      <X size={18} strokeWidth={1.8} aria-hidden="true" />
    </button>
    <!-- Focus the reading area so keyboard users can scroll long content. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div bind:this={content} use:scrollEdgeFadeAction role="document" aria-label={title} tabindex="0" class={["min-h-0 overflow-y-auto overscroll-contain pr-4 outline-none sm:pr-5", hasSearch && "@container-size flex-1"]}>
      {#if kind === "license"}
        <div class="flex flex-col gap-3 text-sm leading-6 text-foreground wrap-break-word" lang="en" dir="ltr" data-selectable-content>
          {#each licenseBlocks as block, index (index)}
            {#if block.kind === "title"}
              <div class="pr-10 pb-2">
                <h2 class="text-base font-semibold leading-snug">{block.lines[0]}</h2>
                {#each block.lines.slice(1) as line, lineIndex (lineIndex)}
                  <p class="text-xs text-muted-foreground">{line}</p>
                {/each}
              </div>
            {:else if block.kind === "heading"}
              <h3 class="pt-4 font-semibold">{block.text}</h3>
            {:else if block.kind === "section"}
              <h4 class="pt-2 font-semibold">{block.text}</h4>
            {:else if block.kind === "item"}
              <p class="pl-4">{block.text}</p>
            {:else if block.kind === "notice"}
              <div class="rounded-md bg-muted/40 px-3 py-2 text-xs leading-5">
                {#each block.lines as line, lineIndex (lineIndex)}
                  <p>{line}</p>
                {/each}
              </div>
            {:else}
              <p>{block.text}</p>
            {/if}
          {/each}
        </div>
      {:else}
        <div class="-mx-1 flex flex-col gap-4 wrap-break-word">
          <h2 class="px-1 pr-10 text-base font-semibold leading-snug text-foreground">{title}</h2>
          {#if kind === "acknowledgments"}
            <h3 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.soundEffects")}</h3>
            <AboutCredits kind="sounds" />
            <h3 class="px-1 pt-2 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.icons")}</h3>
            <AboutCredits kind="icons" />
            <h3 class="px-1 pt-2 text-[0.866667rem] font-semibold text-foreground">{SCHOLARSHIP_NAME}</h3>
            <AboutScholarship />
            <!-- The packages come last here, because their long lists would hide the scholarship. -->
            <h3 class="px-1 pt-2 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.rustDependencies")}</h3>
            <AboutDependencies source="rust" />
            <h3 class="px-1 pt-2 text-[0.866667rem] font-semibold text-foreground">{t("settings.about.npmDependencies")}</h3>
            <AboutDependencies source="npm" />
          {:else if kind === "scholarship"}
            <AboutScholarship />
          {:else if kind === "rust" || kind === "npm" || kind === "other"}
            <AboutDependencies source={kind} {shipped} />
          {:else}
            <AboutCredits {kind} />
          {/if}
        </div>
      {/if}
    </div>
  </div>
</div>
