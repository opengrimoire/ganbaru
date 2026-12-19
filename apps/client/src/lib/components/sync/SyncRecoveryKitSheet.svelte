<script lang="ts">
  import { onDestroy, onMount, tick } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import FileDown from "@lucide/svelte/icons/file-down";
  import Printer from "@lucide/svelte/icons/printer";
  import { saveSyncRecoveryKitFile, type SyncPendingRecoveryKit } from "$lib/api/sync";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatDateTime } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { acquireSecureWindow, type SecureWindowRelease } from "$lib/mobile/secure-window";
  import { BUILD_PLATFORM } from "$lib/platform";
  import { syncKitCodeLines, syncKitFileName, syncKitFileText, syncKitPlaceholderCode } from "$lib/sync/authority";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import { IDLE_SYNC_ACTIONS, runSyncAction, type SyncActionAccess, type SyncActionState } from "./sync-action-state";

  /**
   * Shows a recovery kit that waits to be saved: its code, a printable page with its QR code, a
   * text file export, and the confirmation that asks for the code's last group. The code starts
   * blurred over a placeholder until a press reveals it, and reaches paper, a file, or the
   * clipboard only when the user chooses to. On Android the code shows only once the window is
   * kept out of screenshots, recents, and screen capture.
   */
  let {
    kit,
    buttonClass,
    printable = true,
    onConfirm,
  }: {
    kit: SyncPendingRecoveryKit;
    buttonClass: string;
    /** Whether the printable page is offered; false where the platform cannot print. */
    printable?: boolean;
    /** Sends the typed last group; resolves true when the kit was confirmed and forgotten. */
    onConfirm: (lastGroup: string) => Promise<boolean>;
  } = $props();

  /** Class on the root element while the kit page prints, so the print rules show only it. */
  const PRINTING_CLASS = "sync-kit-printing";
  const QUIET_ZONE_MODULES = 4;
  const ACTION_ICON_SIZE = 13;
  const BUTTON_ICON_SIZE = 14;

  const localization = getLocalization();
  const { t } = localization;
  let actions = $state.raw<SyncActionState<"kit">>(IDLE_SYNC_ACTIONS);
  const actionAccess: SyncActionAccess<"kit"> = { read: () => actions, write: (next) => { actions = next; } };
  const busy = $derived(actions.running.length > 0);
  let typed = $state("");
  let printedAtMs = $state<number | null>(null);
  /** Whether the code may show: at once off Android, and on Android once the window is secure. */
  let shielded = $state(BUILD_PLATFORM !== "android");

  /** Whether the user pressed to see the code, which starts blurred so a shared screen shows nothing. */
  let revealed = $state(false);

  const codeLines = $derived(syncKitCodeLines(kit.code));
  const ready = $derived(revealed && shielded);
  const lastGroupPlaceholder = $derived("X".repeat(kit.code.trim().split("-").at(-1)?.length ?? 0));
  const shownLines = $derived(ready ? codeLines : syncKitCodeLines(syncKitPlaceholderCode(kit.code)));
  const qrSide = $derived(kit.qr.width + QUIET_ZONE_MODULES * 2);

  function toggleReveal(): void {
    revealed = !revealed;
  }

  function stopPrinting(): void {
    document.documentElement.classList.remove(PRINTING_CLASS);
    window.removeEventListener("afterprint", stopPrinting);
    printedAtMs = null;
  }

  onDestroy(stopPrinting);

  onMount(() => {
    let mounted = true;
    let release: SecureWindowRelease | null = null;
    void acquireSecureWindow().then((next) => {
      if (!mounted) {
        void next();
        return;
      }
      release = next;
      shielded = true;
    });
    return () => {
      mounted = false;
      if (release) void release();
    };
  });

  /**
   * Prints the kit page. A print still marked as open is ended first, since WebKitGTK sends no afterprint when the
   * dialog is canceled.
   */
  async function print(): Promise<void> {
    if (printedAtMs !== null) stopPrinting();
    printedAtMs = Date.now();
    await tick();
    document.documentElement.classList.add(PRINTING_CLASS);
    window.addEventListener("afterprint", stopPrinting);
    try {
      window.print();
      // A webview without print events returns from the blocking dialog with nothing to wait for.
      if (!("onafterprint" in window)) stopPrinting();
    } catch (cause: unknown) {
      console.warn("recovery kit page could not be printed", cause);
      stopPrinting();
    }
  }

  async function saveFile(): Promise<void> {
    await runSyncAction(actionAccess, "kit", async () => {
      await saveSyncRecoveryKitFile(syncKitFileName(t), syncKitFileText(t, localization.locale, kit.code, Date.now()));
    }, {
      success: () => "",
      failure: (cause) => {
        console.warn("recovery kit file could not be saved", cause);
        return t("sync.kit.saveFailed");
      },
      exclusive: true,
    });
  }

  /** The typed last group did not match the kit, which the sheet reports as a failed confirmation. */
  class KitMismatch extends Error {}

  async function confirm(event: SubmitEvent): Promise<void> {
    event.preventDefault();
    const group = typed.trim();
    if (group.length === 0) return;
    const outcome = await runSyncAction(actionAccess, "kit", async () => {
      if (!(await onConfirm(group))) throw new KitMismatch();
    }, {
      success: () => "",
      failure: (cause) => {
        if (cause instanceof KitMismatch) return t("sync.kit.confirmMismatch");
        console.warn("recovery kit could not be confirmed", cause);
        return t("sync.kit.confirmFailed");
      },
      exclusive: true,
    });
    if (outcome.ok) typed = "";
  }
</script>

<div class="flex min-w-0 flex-col gap-5 px-1">
  <div class="flex min-w-0 flex-col gap-3">
    <div class="min-w-0">
      <div class="flex items-center gap-1">
        <span class="text-[0.866667rem] text-foreground">{t("sync.kit.codeLabel")}</span>
        <button type="button" class="sync-kit-toggle" aria-pressed={revealed} aria-label={revealed ? t("sync.kit.hide") : t("sync.kit.reveal")} onclick={toggleReveal}>
          {#if revealed}<EyeOff size={ACTION_ICON_SIZE} />{:else}<Eye size={ACTION_ICON_SIZE} />{/if}
        </button>
      </div>
      <div class="mt-0.5 text-[0.8rem] text-muted-foreground">{t("sync.kit.intro")}</div>
    </div>
    <div class="relative">
      <div
        class={cn("rounded-md border border-border px-3 py-2 font-mono text-[0.866667rem] font-semibold tracking-wider text-foreground", ready ? "select-all" : "select-none")}
        role={ready ? "group" : undefined}
        aria-label={ready ? t("sync.kit.code") : undefined}
        aria-hidden={!ready}
        dir="ltr"
      >
        <div class={cn(!ready && "blur-[3px]")}>
          {#each shownLines as line, index (index)}
            <p>{line}</p>
          {/each}
        </div>
      </div>
      {#if !ready}
        <button type="button" class="absolute inset-0 cursor-pointer rounded-md" aria-label={t("sync.kit.reveal")} onclick={toggleReveal}></button>
      {/if}
    </div>
    {#if !kit.active}
      <p class="text-[0.8rem] leading-5 text-muted-foreground">{t("sync.kit.inactive")}</p>
    {/if}
    <div class="flex flex-wrap gap-2">
      {#if printable}
        <button type="button" class={buttonClass} disabled={busy} onclick={() => void print()}>
          <Printer size={BUTTON_ICON_SIZE} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
          {t("sync.kit.print")}
        </button>
      {/if}
      <button type="button" class={buttonClass} disabled={busy} onclick={() => void saveFile()}>
        <FileDown size={BUTTON_ICON_SIZE} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {t("sync.kit.saveFile")}
      </button>
    </div>
  </div>

  <form class="flex min-w-0 flex-col gap-3" onsubmit={(event) => void confirm(event)}>
    <div class="min-w-0">
      <label class="text-[0.866667rem] text-foreground" for="sync-recovery-kit-last-group">{t("sync.kit.confirmHeading")}</label>
      <div id="sync-recovery-kit-last-group-description" class="mt-0.5 text-[0.8rem] text-muted-foreground">{t("sync.kit.confirmLabel")} <span class="underline underline-offset-2">{t("sync.kit.confirmNeverShown")}</span></div>
    </div>
    <div class="flex flex-wrap gap-2">
      <input
        id="sync-recovery-kit-last-group"
        aria-describedby="sync-recovery-kit-last-group-description"
        class="field w-full max-w-40 px-3 font-mono text-sm"
        dir="ltr"
        autocomplete="off"
        autocapitalize="characters"
        placeholder={lastGroupPlaceholder}
        spellcheck="false"
        bind:value={typed}
        disabled={busy}
      />
      <button type="submit" class={buttonClass} disabled={busy || typed.trim().length === 0}>
        <Check size={BUTTON_ICON_SIZE} strokeWidth={1.9} class="shrink-0" aria-hidden="true" />
        {t("sync.kit.confirmSaved")}
      </button>
    </div>
    {#if actions.feedback.kind === "failed"}
      <Notice class="text-[0.8rem] leading-5" message={actions.feedback.message} copy={false} />
    {/if}
  </form>
</div>

{#if printedAtMs !== null && shielded}
  <section class="sync-kit-print" use:portal>
    <h1 class="sync-kit-print-title">{t("sync.kit.fileTitle")}</h1>
    <p>{t("sync.kit.fileCreated", formatDateTime(localization.locale, printedAtMs, { dateStyle: "long", timeStyle: "short" }))}</p>
    <p>{t("sync.kit.fileWarning")}</p>
    <svg
      class="sync-kit-print-qr"
      viewBox={`${-QUIET_ZONE_MODULES} ${-QUIET_ZONE_MODULES} ${qrSide} ${qrSide}`}
      role="img"
      aria-label={t("sync.kit.qrLabel")}
      shape-rendering="crispEdges"
    >
      <rect x={-QUIET_ZONE_MODULES} y={-QUIET_ZONE_MODULES} width={qrSide} height={qrSide} fill="white" />
      {#each kit.qr.modules as enabled, index (index)}
        {#if enabled}
          <rect x={index % kit.qr.width} y={Math.floor(index / kit.qr.width)} width="1" height="1" fill="black" />
        {/if}
      {/each}
    </svg>
    <p>{t("sync.kit.fileCode")}</p>
    {#each codeLines as line, index (index)}
      <p class="sync-kit-print-code" dir="ltr">{line}</p>
    {/each}
  </section>
{/if}

<style>
  /* The page exists only while it prints; the screen never shows it. */
  @media screen {
    :global(.sync-kit-print) {
      display: none;
    }
  }

  .sync-kit-toggle { display: grid; width: 1.25rem; height: 1.25rem; flex: 0 0 auto; place-items: center; border-radius: var(--floating-item-radius); color: var(--muted-foreground); }
  .sync-kit-toggle:hover { background: var(--accent); color: var(--foreground); }

  @media print {
    :global(html.sync-kit-printing body > :not(.sync-kit-print)) {
      display: none !important;
    }

    :global(html.sync-kit-printing .sync-kit-print) {
      display: block;
      padding: 1.5cm;
      color: black;
      background: white;
      font-size: 11pt;
      line-height: 1.5;
    }

    :global(html.sync-kit-printing .sync-kit-print-title) {
      margin-bottom: 0.5cm;
      font-size: 18pt;
      font-weight: 600;
    }

    :global(html.sync-kit-printing .sync-kit-print-qr) {
      width: 6cm;
      height: 6cm;
      margin: 0.8cm 0;
    }

    :global(html.sync-kit-printing .sync-kit-print-code) {
      font-family: ui-monospace, monospace;
      font-size: 14pt;
      font-weight: 600;
      letter-spacing: 0.08em;
    }
  }
</style>
