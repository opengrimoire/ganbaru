<script lang="ts">
  import { onMount } from "svelte";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getChat } from "$lib/stores/chat.svelte";
  import type { ChatProviderSetupTarget } from "$lib/settings/types";
  import ProvidersSettings from "$lib/components/settings/agents/ProvidersSettings.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  let { onOpenProviderSetup = () => {} }: {
    onOpenProviderSetup?: (target: ChatProviderSetupTarget) => void;
  } = $props();

  const { t } = getLocalization();
  const chat = getChat();
  let initializing = $state(!chat.loaded);
  let loadError = $state<string | null>(null);

  onMount(() => {
    void initialize();
  });

  async function initialize(): Promise<void> {
    initializing = !chat.loaded;
    loadError = null;
    try {
      await chat.ensureLoaded();
    } catch (error: unknown) {
      loadError = chatErrorMessage(error, t("settings.agents.loadFailed"));
    } finally {
      initializing = false;
    }
  }

  /** Retries loading agent settings and rejects when the load fails again. */
  async function retryInitialize(): Promise<void> {
    await initialize();
    if (loadError) throw new Error(loadError);
  }
</script>

<div class="grid h-full min-h-0 grid-rows-[minmax(0,1fr)]">
  {#if initializing}
    <Loading layout="fill" class="min-h-40" />
  {:else if loadError}
    <div class="min-h-40 text-sm"><Notice layout="fill" message={loadError} onRetry={retryInitialize} /></div>
  {:else}
    <ProvidersSettings {onOpenProviderSetup} />
  {/if}
</div>
