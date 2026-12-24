<script lang="ts">
  import { onMount, tick } from "svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import X from "@lucide/svelte/icons/x";
  import * as chatApi from "$lib/api/chat";
  import { searchAcpRegistry } from "$lib/chat/acp-registry";
  import type { AcpRegistryAgentRead, AcpRegistryRead, ProviderFamilyId } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import CommandBox from "$lib/components/ui/CommandBox.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { formatDateLabel } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { installDocsLabel } from "./provider-install-steps";

  /**
   * Finds an agent in the public ACP registry and hands it to the provider setup form. Opening it is the only thing that
   * reads the registry. An agent with a provider of its own leads to that provider instead.
   */
  let {
    familyName,
    onPick,
    onOpenFamily,
    onClose,
  }: {
    /** The display name of a provider family, or null when this build does not offer it. */
    familyName: (familyId: ProviderFamilyId) => string | null;
    onPick: (agent: AcpRegistryAgentRead) => void;
    onOpenFamily: (familyId: ProviderFamilyId) => void;
    onClose: () => void;
  } = $props();

  type RegistryState =
    | { readonly kind: "loading" }
    | { readonly kind: "failed"; readonly message: string }
    | { readonly kind: "ready"; readonly registry: AcpRegistryRead };

  const localization = getLocalization();
  const { t } = localization;
  const backdropPress = createBackdropPress();
  const windowsPrompt = BUILD_PLATFORM_PROFILE.platform === "windows";

  let dialog = $state<HTMLDivElement | null>(null);
  let registryState = $state.raw<RegistryState>({ kind: "loading" });
  let icons = $state.raw<Record<string, string>>({});
  let search = $state("");
  let openAgentId = $state<string | null>(null);
  let linkFailed = $state(false);
  let disposed = false;

  const matches = $derived(registryState.kind === "ready"
    ? searchAcpRegistry(registryState.registry, search, new Intl.Collator(localization.locale).compare)
    : { agents: [], familyAgents: [] });
  const familyMatches = $derived(matches.familyAgents.flatMap((agent) => {
    const name = familyName(agent.familyId);
    return name === null ? [] : [{ ...agent, familyName: name }];
  }));

  /** Reads the list, then its icons, which are decoration and may stay missing. */
  async function load(): Promise<void> {
    registryState = { kind: "loading" };
    try {
      const registry = await chatApi.readAcpRegistry();
      if (disposed) return;
      registryState = { kind: "ready", registry };
    } catch (error: unknown) {
      if (!disposed) {
        registryState = { kind: "failed", message: chatErrorMessage(error, t("settings.agents.providers.registry.failed")) };
      }
      return;
    }
    try {
      const read = await chatApi.readAcpRegistryIcons();
      if (!disposed) icons = read;
    } catch (error: unknown) {
      console.warn("The ACP registry icons could not be read:", error);
    }
  }

  function details(agent: AcpRegistryAgentRead): string {
    return [agent.authors.join(", "), agent.license].filter(Boolean).join(" · ");
  }

  function toggleAgent(agentId: string): void {
    openAgentId = openAgentId === agentId ? null : agentId;
    linkFailed = false;
  }

  async function openPage(url: string): Promise<void> {
    linkFailed = false;
    try {
      await chatApi.openChatExternalUrl(url);
    } catch (error: unknown) {
      console.warn("The agent page could not be opened:", error);
      linkFailed = true;
    }
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key !== "Escape") return;
    event.preventDefault();
    onClose();
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog.querySelector<HTMLInputElement>("input[type=search]"));
    });
    void load();
    return () => {
      disposed = true;
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

{#snippet agentIcon(id: string, name: string)}
  {@const icon = icons[id]}
  {#if icon}
    <span class="agent-icon registry-icon" style:--registry-icon={`url("${icon}")`} aria-hidden="true"></span>
  {:else}
    <span class="agent-icon agent-initial" aria-hidden="true">{[...name][0]?.toUpperCase() ?? ""}</span>
  {/if}
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) onClose(); }}
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="registry-dialog surface-dialog relative z-10 flex w-full max-w-lg flex-col outline-none"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="acp-registry-dialog-title"
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
  >
    <header class="flex shrink-0 items-center justify-between gap-3 px-5 pt-4 pb-3">
      <h2 id="acp-registry-dialog-title" class="truncate text-[1rem] font-semibold">{t("settings.agents.providers.registry.title")}</h2>
      <button type="button" class="dialog-icon-button" aria-label={t("common.close")} onclick={onClose}><X size={16} /></button>
    </header>
    <div class="shrink-0 px-3">
      <SearchField
        bind:value={search}
        label={t("settings.agents.providers.registry.search")}
        clearLabel={t("settings.agents.providers.registry.clearSearch")}
        {onClose}
      />
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto px-3 pb-4 text-panel">
      {#if registryState.kind === "loading"}
        <Loading layout="rows" rows={6} label={t("settings.agents.providers.registry.loading")} />
      {:else if registryState.kind === "failed"}
        <Notice layout="fill" message={registryState.message} onRetry={load} />
      {:else}
        {#if registryState.registry.stale}
          <Notice
            class="px-2 pb-2 text-panel-detail"
            role="status"
            copy={false}
            message={t(
              "settings.agents.providers.registry.stale",
              formatDateLabel(localization.locale, registryState.registry.fetchedAtMs, { dateStyle: "medium" }),
            )}
            onRetry={load}
          />
        {/if}
        <ul class="grid">
          {#each familyMatches as agent (agent.id)}
            <li>
              <button type="button" class="menu-item agent-row" onclick={() => onOpenFamily(agent.familyId)}>
                {@render agentIcon(agent.id, agent.name)}
                <span class="min-w-0 flex-1">
                  <span class="block truncate font-medium text-foreground">{agent.name}</span>
                  <span class="block truncate text-panel-detail text-muted-foreground">{t("settings.agents.providers.registry.ownProvider", agent.familyName)}</span>
                </span>
                <ChevronRight size={14} aria-hidden="true" />
              </button>
            </li>
          {/each}
          {#each matches.agents as agent (agent.id)}
            {@const open = openAgentId === agent.id}
            <li>
              <button
                type="button"
                class="menu-item agent-row"
                aria-expanded={open}
                onclick={() => toggleAgent(agent.id)}
              >
                {@render agentIcon(agent.id, agent.name)}
                <span class="min-w-0 flex-1">
                  <span class="block truncate font-medium text-foreground">{agent.name}</span>
                  <span class="block truncate text-panel-detail text-muted-foreground">{details(agent)}</span>
                </span>
                {#if agent.installedPath}
                  <span class="shrink-0 text-panel-detail text-muted-foreground">{t("settings.agents.providers.registry.installed")}</span>
                {/if}
                <ChevronRight size={14} class={open ? "rotate-90" : undefined} aria-hidden="true" />
              </button>
              {#if open}
                <div class="grid justify-items-start gap-3 py-2 pr-2 pl-11">
                  <p class="wrap-anywhere text-muted-foreground">{agent.description}</p>
                  {#if agent.installedPath}
                    <p class="wrap-anywhere text-panel-detail text-muted-foreground">{agent.installedPath}</p>
                  {:else if agent.installCommand}
                    <div class="grid w-full min-w-0 gap-1.5">
                      <span>{t("settings.agents.providers.registry.installFirst", agent.version)}</span>
                      <CommandBox class="text-panel-detail" command={agent.installCommand} prompt={windowsPrompt ? "PS>" : "$"} />
                    </div>
                  {:else}
                    <span>{t("settings.agents.providers.registry.downloadFirst", agent.version)}</span>
                  {/if}
                  {#if agent.pageUrl}
                    {@const pageUrl = agent.pageUrl}
                    <button
                      type="button"
                      class="max-w-full truncate text-panel-detail text-foreground underline underline-offset-2"
                      onclick={() => void openPage(pageUrl)}
                    >{installDocsLabel(pageUrl)}</button>
                  {/if}
                  {#if linkFailed}
                    <Notice class="text-panel-detail" message={t("settings.agents.providers.registry.pageFailed")} copy={agent.pageUrl ?? false} />
                  {/if}
                  <button type="button" class={SETTINGS_PRIMARY_BUTTON_CLASS} onclick={() => onPick(agent)}>
                    {t("settings.agents.providers.setUp", agent.name)}
                  </button>
                </div>
              {/if}
            </li>
          {/each}
        </ul>
        {#if matches.agents.length === 0 && familyMatches.length === 0}
          <p class="px-2 py-6 text-center text-muted-foreground" role="status">{t("settings.agents.providers.registry.noMatches")}</p>
        {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .registry-dialog { height: min(36rem, 100%); }
  .agent-row { width: 100%; height: auto; gap: 0.75rem; padding-block: 0.5rem; text-align: left; }
  .agent-icon { width: 1.25rem; height: 1.25rem; flex: 0 0 auto; color: var(--foreground); }
  .registry-icon { background: currentColor; mask: var(--registry-icon) center / contain no-repeat; }
  .agent-initial { display: grid; place-items: center; border-radius: 0.3rem; background: var(--accent); font-size: var(--panel-detail-font-size); font-weight: 600; }
  .dialog-icon-button { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: 0.375rem; color: var(--muted-foreground); }
  .dialog-icon-button:hover { background: var(--accent); color: var(--foreground); }
</style>
