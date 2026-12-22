<script lang="ts">
  import { addSyncServer, SyncServerError } from "$lib/api/sync";
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import ServerSetupButton from "$lib/components/sync/ServerSetupButton.svelte";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import MaskedCodeInput from "$lib/components/ui/MaskedCodeInput.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import NumberedStep from "$lib/components/ui/NumberedStep.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { syncServerErrorLabel } from "$lib/sync/server";
  import { cn } from "$lib/utils";

  /**
   * The steps that add a relay or an anchor server to the active vault: set one up, print its setup code, and enter
   * the code. The opener shows the button that submits, through `submit`. While the anchor has not confirmed the
   * server, the steps stay with the code in place so it can be added again.
   */
  let {
    mobile = false,
    adding = $bindable(false),
    ready = $bindable(false),
    onStarted,
    onEnded,
    onAdded,
  }: {
    mobile?: boolean;
    /** Whether a server is being added. */
    adding?: boolean;
    /** Whether a code is entered and nothing is running. */
    ready?: boolean;
    onStarted?: () => void;
    /** Runs after an add ends either way; its outcome shows once this settles. */
    onEnded?: () => Promise<void>;
    /** Runs once the server is added, with the message that reports it. */
    onAdded: (message: string) => void;
  } = $props();

  type AddState =
    | { phase: "idle" }
    | { phase: "adding" }
    /** The anchor has not confirmed the server, so the same code is added again later. */
    | { phase: "waiting" }
    | { phase: "failed"; message: string };

  /** The text every anchor server setup code starts with. */
  const ANCHOR_CODE_PREFIX = "ganbaru-anchor:";
  const TEXT_CLASS = "text-sm leading-5 text-foreground";
  const BUTTON_SIZE_CLASS = "pointer-coarse:min-h-11";

  const { t } = getLocalization();
  let request = $state<AddState>({ phase: "idle" });
  let code = $state("");
  let takeAnchor = $state(true);
  let input = $state<HTMLInputElement | null>(null);
  let needOpen = $state(false);
  const isAnchorCode = $derived(code.trim().startsWith(ANCHOR_CODE_PREFIX));
  const canSubmit = $derived(request.phase !== "adding" && code.trim().length > 0);

  $effect(() => { adding = request.phase === "adding"; });
  $effect(() => { ready = canSubmit; });

  export function focusField(): void {
    input?.focus();
  }

  /** Adds the entered server, when there is a code and nothing is running. */
  export async function submit(): Promise<void> {
    if (!canSubmit) return;
    const entered = code.trim();
    request = { phase: "adding" };
    onStarted?.();
    try {
      const step = await addSyncServer(entered, isAnchorCode && takeAnchor);
      await onEnded?.();
      if (step === "waitingForAnchor") {
        request = { phase: "waiting" };
        return;
      }
      code = "";
      request = { phase: "idle" };
      onAdded(step === "active" ? t("sync.server.anchorActive") : t("sync.server.added"));
    } catch (cause: unknown) {
      console.warn("sync server could not be added", cause);
      await onEnded?.();
      request = {
        phase: "failed",
        message: cause instanceof SyncServerError ? syncServerErrorLabel(t, cause) : t("sync.server.errors.failed"),
      };
    }
  }

  function edited(): void {
    if (request.phase !== "adding") request = { phase: "idle" };
  }
</script>

<ol class="flex min-w-0 flex-col">
  <NumberedStep number={1} total={3}>
    <div class="min-w-0 flex-1 pt-0.5 pb-4">
      <p class={TEXT_CLASS}>{t("sync.server.steps.setUp")}</p>
      <div class="mt-2 flex flex-wrap gap-2">
        <ServerSetupButton label={t("sync.server.steps.showSteps")} roles={["anchor", "relay"]} class={BUTTON_SIZE_CLASS} />
        <button type="button" class={[SETTINGS_SECONDARY_BUTTON_CLASS, BUTTON_SIZE_CLASS]} onclick={() => { needOpen = true; }}>
          {t("sync.server.steps.needOne")}
        </button>
      </div>
    </div>
  </NumberedStep>
  <NumberedStep number={2} total={3}>
    <div class="min-w-0 flex-1 pt-0.5 pb-4">
      <p class={TEXT_CLASS}>{t("sync.server.steps.getCode")}</p>
      <ServerSetupButton label={t("sync.server.steps.showCommand")} roles={["anchor", "relay"]} mode="code" class={["mt-2", BUTTON_SIZE_CLASS]} />
    </div>
  </NumberedStep>
  <NumberedStep number={3} total={3} beside="field">
    <div class="min-w-0 flex-1">
      <MaskedCodeInput
        bind:input
        bind:value={code}
        id="sync-server-code"
        class={cn("field w-full px-3 font-mono text-sm", mobile ? "h-11" : "h-8")}
        clearLabel={t("common.clearCode")}
        dir="ltr"
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        placeholder={t("sync.server.codePlaceholder")}
        aria-label={t("sync.server.codeLabel")}
        aria-invalid={request.phase === "failed"}
        aria-describedby={request.phase === "failed" || request.phase === "waiting" ? "sync-server-outcome" : undefined}
        disabled={request.phase === "adding"}
        oninput={edited}
      />
      {#if isAnchorCode}
        <label class="mt-3 flex min-w-0 items-start gap-2 text-[0.8rem] leading-5 text-foreground">
          <Checkbox class="mt-0.5" bind:checked={takeAnchor} disabled={request.phase === "adding"} />
          <span class="min-w-0">{t("sync.server.takeAnchor")}</span>
        </label>
        <p class="mt-2 text-[0.8rem] leading-5 text-muted-foreground">{t("sync.server.anchorReadable")}</p>
      {/if}
      <div id="sync-server-outcome">
        {#if request.phase === "failed"}
          <Notice class="mt-2 text-[0.8rem] leading-5" message={request.message} copy={false} />
        {:else if request.phase === "waiting"}
          <p role="status" class="mt-2 text-[0.8rem] leading-5 text-foreground">{t("sync.server.anchorWaiting")}</p>
        {/if}
      </div>
    </div>
  </NumberedStep>
</ol>

{#if needOpen}
  {#await import("$lib/components/sync/ServerNeedDialog.svelte") then { default: ServerNeedDialog }}
    <ServerNeedDialog onClose={() => { needOpen = false; }} />
  {/await}
{/if}
