<script lang="ts">
  import { onMount } from "svelte";
  import type { ChatBehaviorPreferences } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getChat } from "$lib/stores/chat.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SwitchField from "$lib/components/ui/SwitchField.svelte";

  /**
   * Chat notification preferences for Settings > Notifications. Loads Chat on its own, so a Chat failure shows its
   * error and retry here without hiding the other notification settings.
   */
  let {
    phone = false,
  }: {
    /** Whether only the message and mention switches show, since a phone runs no agents. */
    phone?: boolean;
  } = $props();

  const { t } = getLocalization();
  const chat = getChat();
  let initializing = $state(!chat.loaded);
  let loadError = $state<string | null>(null);
  let saving = $state(false);
  let error = $state<string | null>(null);
  const behavior = $derived(chat.settings?.configuration.behavior ?? null);

  onMount(() => {
    void initialize();
  });

  async function initialize(): Promise<void> {
    initializing = !chat.loaded;
    loadError = null;
    try {
      await chat.ensureLoaded();
    } catch (cause: unknown) {
      loadError = chatErrorMessage(cause, t("settings.chat.loadFailed"));
    } finally {
      initializing = false;
    }
  }

  /** Retries loading Chat settings and rejects when the load fails again. */
  async function retryInitialize(): Promise<void> {
    await initialize();
    if (loadError) throw new Error(loadError);
  }

  async function update(patch: Partial<ChatBehaviorPreferences>): Promise<void> {
    if (!behavior || saving) return;
    saving = true;
    error = null;
    try {
      await chat.updateBehavior({ ...behavior, ...patch });
    } catch (cause: unknown) {
      error = chatErrorMessage(cause, t("chatErrors.actions.settingsAction"));
    } finally {
      saving = false;
    }
  }
</script>

<section class="flex flex-col gap-4">
  <h2 class="px-1 text-[0.866667rem] font-semibold text-foreground">{t("settings.section.chat")}</h2>
  {#if loadError}
    <div class="min-h-24 text-sm"><Notice layout="fill" message={loadError} onRetry={retryInitialize} /></div>
  {:else if initializing || !behavior}
    <Loading layout="rows" rows={3} />
  {:else}
    {#if error}<Notice class="px-1 text-[0.733333rem]" message={error} />{/if}
    <div class="flex flex-col gap-3">
      <SwitchField label={t("settings.chat.behavior.notifyWaiting")} description={t("settings.chat.behavior.notifyWaitingDescription")} checked={behavior.notifyWaitingForYou} disabled={saving} onChange={(value) => void update({ notifyWaitingForYou: value })} />
      {#if !phone}
        <SwitchField label={t("settings.chat.behavior.notifyReview")} description={t("settings.chat.behavior.notifyReviewDescription")} checked={behavior.notifyReviewReady} disabled={saving} onChange={(value) => void update({ notifyReviewReady: value })} />
        <SwitchField label={t("settings.chat.behavior.notifyFailures")} description={t("settings.chat.behavior.notifyFailuresDescription")} checked={behavior.notifyFailures} disabled={saving} onChange={(value) => void update({ notifyFailures: value })} />
      {/if}
      <SwitchField label={t("settings.chat.behavior.notificationContent")} description={t("settings.chat.behavior.notificationContentDescription")} checked={behavior.notificationIncludeContent} disabled={saving} onChange={(value) => void update({ notificationIncludeContent: value })} />
      {#if !phone}
        <SwitchField label={t("settings.chat.behavior.announceBackground")} description={t("settings.chat.behavior.announceBackgroundDescription")} checked={behavior.announceBackgroundWork} disabled={saving} onChange={(value) => void update({ announceBackgroundWork: value })} />
      {/if}
    </div>
  {/if}
</section>
