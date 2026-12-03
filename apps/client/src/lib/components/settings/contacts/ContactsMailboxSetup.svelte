<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import {
    CollaborationError,
    createPersonMailbox,
    createPersonMailboxOnVaultRelay,
    loadPersonMailbox,
    loadVaultRelay,
    onCollaborationChanged,
    type CollaborationErrorCode,
  } from "$lib/api/collaboration";
  import { SETTINGS_PRIMARY_BUTTON_CLASS, SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Loading from "$lib/components/ui/Loading.svelte";
  import MaskedCodeInput from "$lib/components/ui/MaskedCodeInput.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { MAILBOX_GUIDE_URL } from "$lib/sync/server";
  import {
    INITIAL_MAILBOX_SETUP,
    mailboxErrorMessage,
    mailboxRetryFor,
    mailboxSetupBusy,
    transitionMailboxSetup,
    type MailboxCreateRequest,
    type MailboxSetupEvent,
    type MailboxSetupRead,
    type MailboxSetupState,
  } from "./mailbox-setup";

  /**
   * Settings > Contacts > Invitations: the person mailbox on a relay that invitations travel through. Without one it
   * offers the relay the vault already syncs through when this desktop can use it, and asks for a relay setup code for
   * any other relay; with one it names the relay. Desktop only, because a phone neither polls a mailbox nor sends
   * invitations. When the first read finds no mailbox, the main action takes focus, so a person sent here to set up
   * invitations lands on the task.
   */
  const { t } = getLocalization();
  let setup = $state.raw<MailboxSetupState>(INITIAL_MAILBOX_SETUP);
  let code = $state("");
  let codeField = $state<HTMLInputElement | null>(null);
  let vaultButton = $state<HTMLButtonElement | null>(null);
  let landed = false;
  let tokens = 0;

  const busy = $derived(mailboxSetupBusy(setup));
  const createFailure = $derived(setup.phase === "createFailed" ? setup : null);
  const vaultRelay = $derived(setup.phase === "none" || setup.phase === "creating" || setup.phase === "createFailed" ? setup.vaultRelay : null);
  const running = $derived(setup.phase === "creating" ? setup.request.kind : null);
  const vaultFailure = $derived(createFailure?.request.kind === "vaultRelay" ? createFailure : null);
  const codeFailure = $derived(createFailure?.request.kind === "code" ? createFailure : null);

  $effect(() => {
    if (landed || setup.phase === "loading") return;
    if (setup.phase !== "none") {
      landed = true;
      return;
    }
    const target = setup.vaultRelay === null ? codeField : vaultButton;
    if (target === null) return;
    landed = true;
    target.focus({ preventScroll: true });
  });

  async function openGuide(): Promise<void> {
    try {
      await openUrl(MAILBOX_GUIDE_URL);
    } catch (cause: unknown) {
      console.warn("mailbox setup guide could not be opened", cause);
    }
  }

  function dispatch(event: MailboxSetupEvent): MailboxSetupState {
    setup = transitionMailboxSetup(setup, event);
    return setup;
  }

  function errorCode(cause: unknown): CollaborationErrorCode {
    return cause instanceof CollaborationError ? cause.code : "failed";
  }

  /**
   * The vault relay this desktop can create the mailbox on. A failed read only hides that option, since the code field
   * still creates a mailbox.
   */
  async function readVaultRelay(): Promise<string | null> {
    try {
      return (await loadVaultRelay())?.relayAddress ?? null;
    } catch (cause: unknown) {
      console.warn("the vault's relay could not be read", cause);
      return null;
    }
  }

  /** Reads the mailbox and, when there is none, the vault relay that could hold it. */
  async function loadSetup(): Promise<MailboxSetupRead> {
    const mailbox = await loadPersonMailbox();
    return { mailbox, vaultRelay: mailbox === null ? await readVaultRelay() : null };
  }

  /** Reads the mailbox; a newer read or a running create makes this read's result land nowhere. */
  async function read(): Promise<void> {
    const token = ++tokens;
    const started = dispatch({ type: "read", token });
    if (started.phase !== "loading" || started.token !== token) return;
    try {
      dispatch({ type: "readSucceeded", token, read: await loadSetup() });
    } catch (cause: unknown) {
      console.warn("person mailbox could not be read", cause);
      dispatch({ type: "readFailed", token, error: errorCode(cause) });
    }
  }

  /**
   * Reads the mailbox after a collaboration change. A settled view stays on screen while the read runs, so a change
   * from the inbox never clears a typed code or a failure notice; a view without an answer yet reads as usual.
   */
  async function refresh(): Promise<void> {
    const token = ++tokens;
    const started = dispatch({ type: "refresh", token });
    const background = "refreshing" in started && started.refreshing === token;
    const foreground = started.phase === "loading" && started.token === token;
    if (!background && !foreground) return;
    try {
      const read = await loadSetup();
      dispatch(background ? { type: "refreshSucceeded", token, read } : { type: "readSucceeded", token, read });
    } catch (cause: unknown) {
      console.warn("person mailbox could not be read", cause);
      dispatch(background ? { type: "refreshFailed", token } : { type: "readFailed", token, error: errorCode(cause) });
    }
  }

  /** Creates the mailbox as `request` asks, then reads it, since the command returns nothing. */
  async function create(request: MailboxCreateRequest): Promise<void> {
    const token = ++tokens;
    const started = dispatch({ type: "create", token, request });
    if (started.phase !== "creating" || started.token !== token) return;
    try {
      if (started.request.kind === "code") await createPersonMailbox(started.request.code);
      else await createPersonMailboxOnVaultRelay();
    } catch (cause: unknown) {
      console.warn("person mailbox could not be created", cause);
      dispatch({ type: "createFailed", token, error: errorCode(cause) });
      return;
    }
    code = "";
    const readToken = ++tokens;
    dispatch({ type: "createSucceeded", token, readToken });
    try {
      dispatch({ type: "readSucceeded", token: readToken, read: await loadSetup() });
    } catch (cause: unknown) {
      console.warn("person mailbox could not be read", cause);
      dispatch({ type: "readFailed", token: readToken, error: errorCode(cause) });
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    void create({ kind: "code", code });
  }

  /** The retry a create failure offers, or none when only a new code can help. */
  function retryFor(failure: Extract<MailboxSetupState, { phase: "createFailed" }>): (() => Promise<void>) | undefined {
    switch (mailboxRetryFor(failure.error)) {
      case "create":
        return () => create(failure.request);
      case "read":
        return read;
      case "none":
        return undefined;
    }
  }

  onMount(() => {
    void read();
    let stop: (() => void) | null = null;
    let unmounted = false;
    onCollaborationChanged(() => { void refresh(); })
      .then((unlisten) => {
        if (unmounted) unlisten();
        else stop = unlisten;
      })
      .catch((cause: unknown) => console.warn("collaboration changes could not be followed", cause));
    return () => {
      unmounted = true;
      stop?.();
    };
  });
</script>

{#snippet failureNotice(failure: Extract<MailboxSetupState, { phase: "createFailed" }>)}
  <Notice
    class="text-[0.8rem] leading-5"
    message={t(`contacts.mailbox.error.${mailboxErrorMessage(failure.error, failure.request)}`)}
    onRetry={retryFor(failure)}
    retryLabel={mailboxRetryFor(failure.error) === "read" ? t("contacts.mailbox.checkAgain") : t("contacts.mailbox.retry")}
    copy={false}
  />
{/snippet}

<section class="flex flex-col gap-3" data-mailbox-setup aria-busy={busy}>
  <div class="px-1">
    <h2 class="panel-heading">{t("contacts.mailbox.heading")}</h2>
    {#if setup.phase !== "exists"}
      <p class="mt-0.5 text-[0.8rem] leading-5 text-muted-foreground">{t("contacts.mailbox.description")}</p>
    {/if}
  </div>

  {#if setup.phase === "loading"}
    <div class="px-1"><Loading layout="inline" label={t("contacts.mailbox.loading")} showLabel /></div>
  {:else if setup.phase === "loadFailed"}
    <Notice class="px-1 text-[0.8rem] leading-5" message={t("contacts.mailbox.loadFailed")} onRetry={read} retryLabel={t("contacts.mailbox.checkAgain")} copy={false} />
  {:else if setup.phase === "exists"}
    <div class="flex min-w-0 flex-col gap-0.5 px-1 text-[0.8rem] leading-5" role="status">
      <div class="min-w-0 wrap-break-word text-foreground">{t("contacts.mailbox.ready", setup.relayAddress)}</div>
      {#if setup.created}<div class="text-muted-foreground">{t("contacts.mailbox.shareAgain")}</div>{/if}
      <div class="text-muted-foreground">{t("contacts.mailbox.networkAddress")}</div>
    </div>
  {:else}
    {#if vaultRelay !== null}
      <div class="flex min-w-0 flex-col gap-2 px-1" data-mailbox-vault-relay>
        <p class="min-w-0 wrap-break-word text-[0.8rem] leading-5 text-muted-foreground">{t("contacts.mailbox.vaultRelayHint", vaultRelay)}</p>
        {#if vaultFailure !== null}{@render failureNotice(vaultFailure)}{/if}
        <div class="flex flex-wrap gap-2">
          <button
            type="button"
            class={SETTINGS_PRIMARY_BUTTON_CLASS}
            disabled={busy}
            aria-busy={running === "vaultRelay"}
            bind:this={vaultButton}
            onclick={() => void create({ kind: "vaultRelay" })}
          >
            {#if running === "vaultRelay"}<Loading layout="inline" delay={0} />{/if}
            <span>{running === "vaultRelay" ? t("contacts.mailbox.creating") : t("contacts.mailbox.useVaultRelay")}</span>
          </button>
        </div>
      </div>
    {/if}
    <form class="flex min-w-0 flex-col gap-2 px-1" onsubmit={submit}>
      <label class="text-[0.8rem] text-muted-foreground" for="contacts-mailbox-code">
        {vaultRelay === null ? t("contacts.mailbox.codeLabel") : t("contacts.mailbox.otherCodeLabel")}
      </label>
      <MaskedCodeInput
        id="contacts-mailbox-code"
        class="field w-full px-3 font-mono text-sm"
        clearLabel={t("common.clearCode")}
        dir="ltr"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder={t("contacts.mailbox.codePlaceholder")}
        bind:value={code}
        bind:input={codeField}
        oninput={() => dispatch({ type: "edited" })}
        disabled={busy}
      />
      <p class="text-[0.8rem] leading-5 text-muted-foreground">{t("contacts.mailbox.codeHint")}</p>
      <div>
        <button type="button" class="text-[0.8rem] text-muted-foreground underline underline-offset-2" onclick={() => void openGuide()}>
          {t("contacts.mailbox.guide")}
        </button>
      </div>
      {#if codeFailure !== null}{@render failureNotice(codeFailure)}{/if}
      <div class="flex flex-wrap gap-2">
        <button
          type="submit"
          class={vaultRelay === null ? SETTINGS_PRIMARY_BUTTON_CLASS : SETTINGS_SECONDARY_BUTTON_CLASS}
          disabled={busy || code.trim().length === 0}
          aria-busy={running === "code"}
        >
          {#if running === "code"}<Loading layout="inline" delay={0} />{/if}
          <span>{running === "code" ? t("contacts.mailbox.creating") : t("contacts.mailbox.create")}</span>
        </button>
      </div>
    </form>
    <p class="px-1 text-[0.8rem] leading-5 text-muted-foreground">{t("contacts.mailbox.networkAddress")}</p>
  {/if}
</section>
