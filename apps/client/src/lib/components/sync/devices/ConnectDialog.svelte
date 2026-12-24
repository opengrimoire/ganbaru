<script module lang="ts">
  import type { ConnectSource } from "./ConnectSteps.svelte";

  /** A tab of the connect dialog: a phone to add, another computer, or a server. */
  export type ConnectDialogSource = "phone" | ConnectSource;

  /** What the vault's owner does around adding a server to it. */
  export interface AddServerHandlers {
    onStarted: () => void;
    /** Runs after an add ends either way; its outcome shows once this settles. */
    onEnded: () => Promise<void>;
    /** Runs once the server is added, with the message that reports it. */
    onAdded: (message: string) => void;
  }
</script>
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    activateModalFocus,
    activateModalKeyboardLayer,
    trapModalTabKey,
  } from "$lib/modal-focus";
  import { isCodeField } from "$lib/utils/masked-code";
  import AddServerSteps from "./AddServerSteps.svelte";
  import ConnectSourceTabs from "./ConnectSourceTabs.svelte";
  import ConnectSteps from "./ConnectSteps.svelte";

  /**
   * Connects devices from Settings, titled "Connect to" with a tab for each kind of device. A tab with a way to
   * add its device (`invite` for a phone or another computer, `addServer` for a server) brings that device into this
   * vault. Without one, or when the user asks to join instead, the tab uses another computer's pairing code or the
   * setup code an anchor server printed to bring this computer into that vault (see {@link ConnectSteps}). Between two
   * computers either one can show the code, so that tab names both ways at its top.
   */
  let {
    sources = ["computer", "server"],
    initialSource,
    invite,
    addServer,
    joinable = false,
    busy,
    enrollmentCode,
    error,
    onSubmit,
    onEdit,
    onClose,
    onServerActivated,
  }: {
    /** The tabs, in order. */
    sources?: readonly ConnectDialogSource[];
    initialSource?: ConnectDialogSource;
    /** Shows how a phone or another computer joins this vault. */
    invite?: Snippet<[device: "phone" | "computer"]>;
    /** Lets the server tab add a server to this vault. */
    addServer?: AddServerHandlers;
    /** Whether the computer and server tabs also offer to bring this computer into their vault instead. */
    joinable?: boolean;
    /** Whether a pairing code is being used, which the panel owns. */
    busy: boolean;
    /** The code to compare with the coordinator while it decides whether to admit this device. */
    enrollmentCode: string | null;
    error: string | null;
    onSubmit: (code: string) => void;
    onEdit: () => void;
    onClose: () => void;
    /** Called once the vault copied from the server is the active vault. */
    onServerActivated: () => void;
  } = $props();

  const TAB_ID_PREFIX = "connect-tab";
  const PANEL_ID = "connect-dialog-panel";
  const SOURCE_LABELS = {
    phone: "syncDevices.connectTabs.phone",
    computer: "syncDevices.connectTabs.computer",
    server: "syncDevices.connectTabs.server",
  } as const;
  const PRIMARY_CLASS = "inline-flex min-h-9 items-center justify-center gap-1.5 rounded-md bg-primary px-3 text-[0.8rem] font-medium text-primary-foreground hover:bg-primary/90 disabled:pointer-events-none disabled:opacity-55 pointer-coarse:min-h-11";
  const CLOSE_CLASS = "inline-flex min-h-9 items-center justify-center rounded-md border border-border px-3 text-[0.8rem] font-medium hover:bg-accent";

  const { t } = getLocalization();
  const tabSources = $derived(sources.map((id) => ({ id, label: t(SOURCE_LABELS[id]) })));
  let dialog = $state<HTMLDivElement | null>(null);
  let tabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let codeTabs = $state<{ handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let steps = $state<{ submit: () => void; focusField: () => Promise<void> } | null>(null);
  let serverSteps = $state<{ submit: () => Promise<void>; handleKeydown: (event: KeyboardEvent) => boolean } | null>(null);
  let source = $state<ConnectDialogSource>(untrack(() => initialSource ?? sources[0] ?? "computer"));
  /** Whether the shown tab brings this computer into the other device's vault instead of adding that device. */
  let joining = $state(false);
  let serverBusy = $state(false);
  let serverAdding = $state(false);
  let serverReady = $state(false);
  const anyBusy = $derived(busy || serverBusy || serverAdding);
  /** Whether the shown tab has a panel of its own for adding the device. */
  const ownPanel = $derived(
    source === "phone" || (source === "computer" ? invite !== undefined : addServer !== undefined),
  );
  /** The code the steps ask for, or null while the tab shows its own panel. */
  const stepsSource = $derived<ConnectSource | null>(source === "phone" || (ownPanel && !joining) ? null : source);

  function close(): void {
    if (!serverBusy && !serverAdding) onClose();
  }

  /** Shows `next`, focusing its code field unless the keyboard chose it from the tabs. */
  function choose(next: ConnectDialogSource, fromKeyboard: boolean): void {
    if (anyBusy) return;
    source = next;
    joining = false;
    onEdit();
    if (!fromKeyboard) void focusCode();
  }

  /** Focuses the code field of the shown tab, when its steps start near one. Adding a device starts with other steps. */
  async function focusCode(): Promise<void> {
    await tick();
    if (stepsSource !== null) await steps?.focusField();
  }

  async function setJoining(next: boolean, fromKeyboard = false): Promise<void> {
    if (anyBusy) return;
    joining = next;
    onEdit();
    if (next && !fromKeyboard) await focusCode();
  }

  // The modal layer captures keys before the controls see them, so it routes them here.
  function handleKeydown(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (tabs?.handleKeydown(event) || codeTabs?.handleKeydown(event) || serverSteps?.handleKeydown(event)) return;
    if (event.key === "Escape") {
      event.preventDefault();
      close();
      return;
    }
    if (event.key === "Enter" && isCodeField(event.target)) {
      event.preventDefault();
      if (stepsSource === null) void serverSteps?.submit();
      else steps?.submit();
    }
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog.querySelector<HTMLInputElement>("#pairing-code"));
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fixed inset-0 z-90 flex items-center justify-center p-4" onclick={close}>
  <div class="surface-backdrop absolute inset-0"></div>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={dialog}
    class="relative z-10 max-h-full w-full max-w-md overflow-y-auto surface-dialog px-5 py-5 outline-none sm:px-8"
    role="dialog"
    aria-modal="true"
    aria-labelledby="connect-dialog-title"
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
    onkeydown={handleKeydown}
  >
    <h2 id="connect-dialog-title" class="mb-5 text-lg leading-8 font-semibold text-foreground">
      {t("syncDevices.connectTitle")}
      <ConnectSourceTabs
        bind:this={tabs}
        sources={tabSources}
        active={source}
        disabled={anyBusy}
        idPrefix={TAB_ID_PREFIX}
        panelId={PANEL_ID}
        onChoose={choose}
      />
    </h2>

    {#if source === "computer" && ownPanel && joinable}
      <p class="-mt-2 mb-5 text-sm leading-5 text-foreground">
        <ConnectSourceTabs
          bind:this={codeTabs}
          sources={[
            { id: "show", label: t("syncDevices.computerCode.show") },
            { id: "enter", label: t("syncDevices.computerCode.enter") },
          ]}
          active={joining ? "enter" : "show"}
          disabled={anyBusy}
          idPrefix="connect-computer-code"
          panelId={PANEL_ID}
          onChoose={(next, fromKeyboard) => void setJoining(next === "enter", fromKeyboard)}
        />
      </p>
    {/if}

    <ConnectSteps
      bind:this={steps}
      bind:serverBusy
      source={stepsSource}
      {busy}
      {enrollmentCode}
      {error}
      panelId={PANEL_ID}
      labelledBy={`${TAB_ID_PREFIX}-${source}`}
      {onSubmit}
      {onEdit}
      {onServerActivated}
    >
      {#snippet actions()}
        {#if ownPanel && source === "server"}
          <button type="button" class={CLOSE_CLASS} disabled={anyBusy} onclick={() => void setJoining(false)}>
            {t("common.back")}
          </button>
        {:else}
          <button type="button" class={CLOSE_CLASS} disabled={anyBusy} onclick={close}>
            {t("common.close")}
          </button>
        {/if}
      {/snippet}
      <div class="flex min-w-0 flex-col gap-4">
        {#if source === "server"}
          {#if addServer}
            <AddServerSteps bind:this={serverSteps} bind:adding={serverAdding} bind:ready={serverReady} {...addServer} />
          {/if}
        {:else}
          {@render invite?.(source)}
        {/if}
        {#if joinable && source === "server"}
          <button
            type="button"
            class="self-center text-[0.8rem] text-muted-foreground underline underline-offset-2 hover:text-foreground"
            disabled={anyBusy}
            onclick={() => void setJoining(true)}
          >
            {t("syncDevices.joinServer")}
          </button>
        {/if}
      </div>
    </ConnectSteps>
    {#if stepsSource === null}
      <div class="mt-5 flex justify-end gap-2">
        <button type="button" class={CLOSE_CLASS} disabled={anyBusy} onclick={close}>{t("common.close")}</button>
        {#if source === "server"}
          <button type="button" class={PRIMARY_CLASS} disabled={!serverReady} onclick={() => void serverSteps?.submit()}>
            {#if serverAdding}<LoaderCircle size={14} strokeWidth={2.1} class="shrink-0 animate-spin" aria-hidden="true" />{/if}
            {serverAdding ? t("sync.server.adding") : t("sync.server.add")}
          </button>
        {/if}
      </div>
    {/if}
  </div>
</div>
