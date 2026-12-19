<script lang="ts">
  import FolderOpen from "@lucide/svelte/icons/folder-open";
  import { onMount } from "svelte";
  import {
    installBrowserExtension,
    revealBrowserExtension,
    type BrowserExtensionInstall,
  } from "$lib/api/distractions";
  import CopyButton from "$lib/components/ui/CopyButton.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { BROWSER_EXTENSIONS_PAGE } from "$lib/distractions/extension-install";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * The steps that add the browser extension. Ganbaru places the extension and connects it to the installed browsers
   * as the steps open, which leaves loading its folder in the browser to the person, since browsers allow nothing else
   * outside their stores. Coming back to the window looks again for a browser when none was found.
   */

  /** Ends the line between the list's markers; a row draws no line. */
  const STEP_COUNT = 3;
  /** The first two steps stack in a column as wide as they need, and the last one takes the rest of the row. */
  const ROW_CLASS =
    "grid @min-[760px]:grid-cols-[fit-content(50%)_minmax(0,1fr)] @min-[760px]:gap-x-8 @min-[760px]:*:last:col-start-2 @min-[760px]:*:last:row-span-2 @min-[760px]:*:last:row-start-1";

  let {
    layout = "list",
  }: {
    /** A `list` inside Settings, or a `row` on a screen of its own, which falls back to a list where its two columns do not fit. */
    layout?: "list" | "row";
  } = $props();

  const row = $derived(layout === "row");
  const textClass = "pt-0.5";
  const addressGapClass = "pb-4";
  const developerGapClass = $derived(row ? "pb-4 @min-[760px]:pb-0" : "pb-4");

  type InstallRequest =
    | { kind: "preparing" }
    | { kind: "failed"; message: string }
    | { kind: "ready"; install: BrowserExtensionInstall };

  const localization = getLocalization();
  const { t } = localization;

  let request = $state.raw<InstallRequest>({ kind: "preparing" });
  let revealFailed = $state(false);
  let inFlight: Promise<void> | null = null;

  function prepare(): Promise<void> {
    inFlight ??= runPrepare().finally(() => {
      inFlight = null;
    });
    return inFlight;
  }

  async function runPrepare(): Promise<void> {
    try {
      request = { kind: "ready", install: await installBrowserExtension() };
    } catch (error: unknown) {
      request = { kind: "failed", message: error instanceof Error ? error.message : String(error) };
    }
  }

  async function retry(): Promise<boolean> {
    await prepare();
    return request.kind === "ready";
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
    void prepare();
    const lookAgain = () => {
      if (request.kind === "ready" && request.install.browsers.length === 0) void prepare();
    };
    window.addEventListener("focus", lookAgain);
    return () => window.removeEventListener("focus", lookAgain);
  });
</script>

{#snippet copyable(text: string)}
  <span class="flex min-w-0 flex-1 items-center gap-1 rounded-md bg-muted pe-1" dir="ltr">
    <code class={cn("min-w-0 flex-1 py-1.5 ps-3 font-mono leading-5 text-foreground", row ? "truncate text-xs" : "text-[0.75rem] break-all")}>{text}</code>
    <CopyButton
      {text}
      label={t("settings.distractions.extension.copy")}
      copiedLabel={t("settings.distractions.extension.copied")}
      failedLabel={t("settings.distractions.extension.copyFailed")}
    />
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
        <div class={cn("min-w-0 flex-1", textClass, addressGapClass)}>
          <p>
            {browsers.length === 0
              ? t("settings.distractions.extension.openPage")
              : t("settings.distractions.extension.openPageIn", formatList(localization.locale, browsers, { type: "disjunction" }))}
          </p>
          <div class="mt-2 flex">{@render copyable(BROWSER_EXTENSIONS_PAGE)}</div>
        </div>
      </NumberedStep>
      <NumberedStep number={2} total={row ? 1 : STEP_COUNT}>
        <p class={cn("min-w-0 flex-1", textClass, developerGapClass)}>{t("settings.distractions.extension.developerMode")}</p>
      </NumberedStep>
      <NumberedStep number={3} total={row ? 1 : STEP_COUNT}>
        <div class={cn("min-w-0 flex-1", textClass)}>
          <p>{t("settings.distractions.extension.loadFolder")}</p>
          <div class="mt-2 flex flex-wrap items-center gap-2">
            <div class={cn("flex min-w-0", row ? "flex-[1_1_6rem]" : "flex-[1_1_16rem]")}>{@render copyable(extensionFolder)}</div>
            <button
              type="button"
              class="inline-flex min-h-8 items-center gap-1.5 rounded-md border border-border bg-background px-2.5 font-medium hover:bg-accent pointer-coarse:min-h-10"
              onclick={() => void reveal()}
            >
              <FolderOpen size={14} aria-hidden="true" />
              {t("settings.distractions.extension.showFolder")}
            </button>
          </div>
          {#if revealFailed}
            <Notice class="mt-2" copy={false} message={t("settings.distractions.extension.showFolderFailed")} />
          {/if}
        </div>
      </NumberedStep>
    </ol>
  </div>
{/if}
