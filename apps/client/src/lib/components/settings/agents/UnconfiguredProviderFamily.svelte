<script lang="ts">
  import type { ProviderFamilyId, ProviderFamilyMetadataRead } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { SETTINGS_PRIMARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getChat } from "$lib/stores/chat.svelte";
  import ProviderInstallSteps from "./ProviderInstallSteps.svelte";
  import { unconfiguredFamilySituation } from "./provider-install-steps";

  /**
   * A provider family this device has no configuration for: whether its CLI is installed, the
   * provider's steps to install it and sign in, and the actions that set it up in Ganbaru. Where
   * automatic setup applies, the last step refreshes providers, which adds the CLI once it is
   * found, and the manual setup stays available as the advanced path.
   */
  let {
    family,
    installedExecutables,
    onSetUp,
    onBrowse,
  }: {
    /** The family, with its display name already localized. */
    family: ProviderFamilyMetadataRead;
    /** The programs the settings read found for the family, or `undefined` when the device does not search for it. */
    installedExecutables: readonly string[] | undefined;
    onSetUp: () => void;
    /** Opens the public list of agents, for the family of other ACP agents. */
    onBrowse?: () => void;
  } = $props();

  /**
   * The last refresh, tagged with the family it ran for, because the parent reuses this component when another
   * family is selected. A newer refresh replaces the token, so an older one never settles the outcome.
   */
  type RefreshOutcome =
    | { readonly kind: "none" }
    | { readonly kind: "refreshing"; readonly familyId: ProviderFamilyId; readonly token: symbol }
    | { readonly kind: "failed"; readonly familyId: ProviderFamilyId; readonly error: string }
    | { readonly kind: "notAdded"; readonly familyId: ProviderFamilyId };

  const { t } = getLocalization();
  const chat = getChat();
  let outcome = $state.raw<RefreshOutcome>({ kind: "none" });
  /** The outcome of a refresh for the family shown now, or `none` for another family's. */
  const shownOutcome = $derived<RefreshOutcome>(
    outcome.kind !== "none" && outcome.familyId === family.familyId ? outcome : { kind: "none" },
  );

  const situation = $derived(unconfiguredFamilySituation(installedExecutables));
  /** Refresh adds a found CLI where the family allows it, unless the device does not search for it or the person removed it before. */
  const automatic = $derived(family.automaticSetup
    && situation.kind !== "unknown"
    && !(chat.settings?.configuration.automaticProviderSetupDisabled.includes(family.familyId) ?? false));

  /** Refreshes every provider and reports whether the family it started for got a configuration. */
  async function refresh(): Promise<void> {
    const familyId = family.familyId;
    const token = Symbol("provider refresh");
    outcome = { kind: "refreshing", familyId, token };
    const isCurrent = () => outcome.kind === "refreshing" && outcome.token === token;
    try {
      await chat.refreshAllProviders();
    } catch (error: unknown) {
      if (isCurrent()) {
        outcome = { kind: "failed", familyId, error: chatErrorMessage(error, t("settings.agents.providers.operationFailed")) };
      }
      return;
    }
    if (!isCurrent()) return;
    const added = chat.settings?.providerInstances.some((provider) => provider.configuration.familyId === familyId) ?? false;
    outcome = added ? { kind: "none" } : { kind: "notAdded", familyId };
  }
</script>

<section class="flex flex-col items-start gap-3 px-1 text-[0.8rem] text-muted-foreground">
  {#if family.installGuide}
    <ProviderInstallSteps
      {family}
      guide={family.installGuide}
      {situation}
      onRefresh={automatic ? refresh : undefined}
    />
  {/if}
  {#if shownOutcome.kind === "failed"}
    <Notice class="text-[0.8rem]" message={shownOutcome.error} onDismiss={() => (outcome = { kind: "none" })} />
  {:else if shownOutcome.kind === "notAdded"}
    <Notice
      class="text-[0.8rem]"
      tone="warning"
      role="status"
      copy={false}
      message={t("settings.agents.providers.install.notAdded", family.displayName)}
    />
  {/if}
  {#if onBrowse}
    <button type="button" class={SETTINGS_PRIMARY_BUTTON_CLASS} onclick={onBrowse}>{t("settings.agents.providers.registry.browse")}</button>
  {/if}
  <button
    type="button"
    class="text-[0.8rem] font-semibold text-foreground underline-offset-2 hover:underline"
    onclick={onSetUp}
  >{automatic ? t("settings.agents.providers.setUpAdvanced", family.displayName) : t("settings.agents.providers.setUp", family.displayName)}</button>
</section>
