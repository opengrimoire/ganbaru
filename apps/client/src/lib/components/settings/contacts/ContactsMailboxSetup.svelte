<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import { CollaborationError, createPersonMailbox, loadPersonMailbox, onCollaborationChanged, type CollaborationErrorCode } from "$lib/api/collaboration";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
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
    type MailboxSetupEvent,
    type MailboxSetupState,
  } from "./mailbox-setup";

  /**
   * Settings > Contacts > Invitations: the person mailbox on a relay that invitations travel through. Without one it
   * asks for a relay setup code and creates the mailbox; with one it names the relay. Desktop only, because a phone
   * neither polls a mailbox nor sends invitations. When the first read finds no mailbox, the code field takes focus,
   * so a person sent here to set up invitations lands on the task.
   */
  const { t } = getLocalization();
  let setup = $state.raw<MailboxSetupState>(INITIAL_MAILBOX_SETUP);
  let code = $state("");
  let codeField = $state<HTMLInputElement | null>(null);
  let landed = false;
  let tokens = 0;

  const busy = $derived(mailboxSetupBusy(setup));
  const createFailure = $derived(setup.phase === "createFailed" ? setup : null);

  $effect(() => {
    if (landed || setup.phase === "loading") return;
    if (setup.phase !== "none") {
      landed = true;
      return;
    }
    if (codeField === null) return;
    landed = true;
    codeField.focus({ preventScroll: true });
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

  /** Reads the mailbox; a newer read or a running create makes this read's result land nowhere. */
  async function read(): Promise<void> {
    const token = ++tokens;
    const started = dispatch({ type: "read", token });
    if (started.phase !== "loading" || started.token !== token) return;
    try {
      dispatch({ type: "readSucceeded", token, mailbox: await loadPersonMailbox() });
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
      const mailbox = await loadPersonMailbox();
      dispatch(background ? { type: "refreshSucceeded", token, mailbox } : { type: "readSucceeded", token, mailbox });
    } catch (cause: unknown) {
      console.warn("person mailbox could not be read", cause);
      dispatch(background ? { type: "refreshFailed", token } : { type: "readFailed", token, error: errorCode(cause) });
    }
  }

  /** Creates the mailbox with `entered`, then reads it, since the command returns nothing. */
  async function create(entered: string): Promise<void> {
    const token = ++tokens;
    const started = dispatch({ type: "create", token, code: entered });
    if (started.phase !== "creating" || started.token !== token) return;
    try {
      await createPersonMailbox(started.code);
    } catch (cause: unknown) {
      console.warn("person mailbox could not be created", cause);
      dispatch({ type: "createFailed", token, error: errorCode(cause) });
      return;
    }
    code = "";
    const readToken = ++tokens;
    dispatch({ type: "createSucceeded", token, readToken });
    try {
      dispatch({ type: "readSucceeded", token: readToken, mailbox: await loadPersonMailbox() });
    } catch (cause: unknown) {
      console.warn("person mailbox could not be read", cause);
      dispatch({ type: "readFailed", token: readToken, error: errorCode(cause) });
    }
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    void create(code);
  }

  /** The retry a create failure offers, or none when only a new code can help. */
  function retryFor(failure: Extract<MailboxSetupState, { phase: "createFailed" }>): (() => Promise<void>) | undefined {
    switch (mailboxRetryFor(failure.error)) {
      case "create":
        return () => create(failure.code);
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
    </div>
  {:else}
    <form class="flex min-w-0 flex-col gap-2 px-1" onsubmit={submit}>
      <label class="text-[0.8rem] text-muted-foreground" for="contacts-mailbox-code">{t("contacts.mailbox.codeLabel")}</label>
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
      {#if createFailure !== null}
        <Notice
          class="text-[0.8rem] leading-5"
          message={t(`contacts.mailbox.error.${mailboxErrorMessage(createFailure.error)}`)}
          onRetry={retryFor(createFailure)}
          retryLabel={mailboxRetryFor(createFailure.error) === "read" ? t("contacts.mailbox.checkAgain") : t("contacts.mailbox.retry")}
          copy={false}
        />
      {/if}
      <div class="flex flex-wrap gap-2">
        <button type="submit" class={SETTINGS_PRIMARY_BUTTON_CLASS} disabled={busy || code.trim().length === 0} aria-busy={setup.phase === "creating"}>
          {#if setup.phase === "creating"}<Loading layout="inline" delay={0} />{/if}
          <span>{setup.phase === "creating" ? t("contacts.mailbox.creating") : t("contacts.mailbox.create")}</span>
        </button>
      </div>
    </form>
  {/if}
</section>
