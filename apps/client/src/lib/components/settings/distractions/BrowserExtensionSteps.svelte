<script lang="ts">
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import { onMount } from "svelte";
  import { revealBrowserExtension } from "$lib/api/distractions";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { BROWSER_EXTENSIONS_PAGE } from "$lib/distractions/extension-install";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getBrowserExtensionInstall } from "$lib/stores/browser-extension-install.svelte";
  import { cn } from "$lib/utils";
  import { EXTENSION_CURSOR_TARGETS } from "$lib/vault/welcome-extension-scene";

  /**
   * The steps that add the browser extension. Ganbaru places the extension and connects it to the installed browsers
   * as the steps open, which leaves dragging its folder into the browser to the person, since browsers allow nothing
   * else outside their stores. The folder's path shows only when the file manager does not open. Coming back to the
   * window looks again for a browser when none was found.
   */

  /** Ends the line between the list's markers; a row draws no line. */
  const STEP_COUNT = 3;
  /** Each step takes the width of its content, and the steps shrink together when the three do not fit. */
  const ROW_CLASS = "grid @min-[760px]:grid-cols-[repeat(3,auto)] @min-[760px]:justify-start @min-[760px]:gap-x-8";

  let {
    layout = "list",
  }: {
    /** A `list` inside Settings, or a `row` on a screen of its own, which falls back to a list where its three columns do not fit. */
    layout?: "list" | "row";
  } = $props();

  const row = $derived(layout === "row");
  const textClass = "pt-0.5";
  /** The room under a step that another one follows, which a row's columns do not need. */
  const gapClass = $derived(row ? "pb-4 @min-[760px]:pb-0" : "pb-4");

  const localization = getLocalization();
  const { t } = localization;

  const extensionInstall = getBrowserExtensionInstall();
  const request = $derived(extensionInstall.request);
  let revealFailed = $state(false);

  async function retry(): Promise<boolean> {
    await extensionInstall.prepare();
    return extensionInstall.request.kind === "ready";
  }

  async function reveal(): Promise<void> {
    revealFailed = false;
    try {
      await revealBrowserExtension();
    } catch (error: unknown) {
      console.warn("Failed to show the browser extension folder:", error);
      revealFailed = true;
    }
  }

  onMount(() => {
    void extensionInstall.prepare();
    const lookAgain = () => {
      if (request.kind === "ready" && request.install.browsers.length === 0) void extensionInstall.prepare();
    };
    window.addEventListener("focus", lookAgain);
    return () => window.removeEventListener("focus", lookAgain);
  });
</script>

<!-- `target` names the button for the pointer of the welcome scene below the steps. -->
{#snippet copyable(text: string, target?: string)}
  <span class="flex min-w-0 flex-1 items-center gap-1 rounded-md bg-muted pe-1" dir="ltr">
    <code class={cn("min-w-0 flex-1 py-1.5 ps-3 font-mono leading-5 text-foreground", row ? "truncate text-xs" : "text-[0.75rem] break-all")}>{text}</code>
    <span class="flex shrink-0" data-cursor={target}>
      <CopyButton
        {text}
        label={t("settings.distractions.extension.copy")}
        copiedLabel={t("settings.distractions.extension.copied")}
        failedLabel={t("settings.distractions.extension.copyFailed")}
      />
    </span>
  </span>
{/snippet}

{#if request.kind === "preparing"}
  <Loading layout="inline" showLabel label={t("settings.distractions.extension.preparing")} />
{:else if request.kind === "failed"}
  <Notice
    message={t("settings.distractions.extension.prepareFailed")}
    copy={`${t("settings.distractions.extension.prepareFailed")} ${request.message}`}
    onRetry={retry}
  />
{:else}
  {@const { browsers, extensionFolder } = request.install}
  <div class={cn("flex min-w-0 flex-col gap-3 text-foreground", row ? "text-sm leading-5" : "text-[0.8rem] leading-5")}>
    {#if browsers.length === 0}
      <Notice tone="warning" role="status" copy={false} message={t("settings.distractions.extension.noBrowser")} />
    {/if}
    <ol class={row ? ROW_CLASS : "flex flex-col"}>
      <NumberedStep number={1} total={row ? 1 : STEP_COUNT}>
        <div class={cn("min-w-0 flex-1", textClass, gapClass)}>
          <p>
            {browsers.length === 0
              ? t("settings.distractions.extension.openPage")
              : t("settings.distractions.extension.openPageIn", formatList(localization.locale, browsers, { type: "disjunction" }))}
          </p>
          <div class="mt-2 flex">{@render copyable(BROWSER_EXTENSIONS_PAGE, EXTENSION_CURSOR_TARGETS.copy)}</div>
        </div>
      </NumberedStep>
      <NumberedStep number={2} total={row ? 1 : STEP_COUNT}>
        <p class={cn("min-w-0 flex-1", textClass, gapClass)}>{t("settings.distractions.extension.developerMode")}</p>
      </NumberedStep>
      <NumberedStep number={3} total={row ? 1 : STEP_COUNT}>
        <div class={cn("min-w-0 flex-1", textClass)}>
          <p>{t("settings.distractions.extension.loadFolder")}</p>
          <button
            type="button"
            class="mt-2 inline-flex min-h-8 items-center gap-1.5 rounded-md border border-border bg-background px-2.5 font-medium hover:bg-accent pointer-coarse:min-h-10"
            data-cursor={EXTENSION_CURSOR_TARGETS.showFolder}
            onclick={() => void reveal()}
          >
            <FolderOpen size={14} aria-hidden="true" />
            {t("settings.distractions.extension.showFolder")}
          </button>
          {#if revealFailed}
            <Notice class="mt-2" copy={false} message={t("settings.distractions.extension.showFolderFailed")} />
            <div class="mt-2 flex">{@render copyable(extensionFolder)}</div>
          {/if}
        </div>
      </NumberedStep>
    </ol>
  </div>
{/if}
