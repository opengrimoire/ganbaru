<script lang="ts">
  import {
    distractionsEditProblemMessageKey,
    type DistractionsEditProblem,
    type DistractionsHostList,
    type DistractionsHostRule,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import DistractionsRuleList from "./DistractionsRuleList.svelte";

  /** One editable list of websites, `list`, which asks before it turns a website off or deletes it. */
  let {
    list,
    showStatistics = false,
  }: {
    list: DistractionsHostList;
    /** Whether each website offers its own statistics. Only blocked websites have a history of their own. */
    showStatistics?: boolean;
  } = $props();

  const distractions = getDistractions();
  const { t } = getLocalization();

  interface WebsiteListContent {
    id: string;
    heading: string;
    description: string;
    emptyText: string;
    websites: () => readonly DistractionsHostRule[];
    add: (text: string) => Promise<DistractionsEditProblem | null>;
    remove: (host: string) => void;
    setEnabled: (host: string, enabled: boolean) => void;
  }

  interface PendingWebsiteAction {
    type: "disable" | "delete";
    host: string;
  }

  const contents = {
    blocked: {
      id: "distractions-blocked-websites",
      heading: t("settings.distractions.browser.blockedWebsites"),
      description: t("settings.distractions.browser.blockedWebsitesDescription"),
      emptyText: t("settings.distractions.browser.noBlockedWebsites"),
      websites: () => distractions.blockedHosts,
      add: (text) => distractions.addBlockedHostsText(text),
      remove: (host) => distractions.removeBlockedHost(host),
      setEnabled: (host, enabled) => distractions.setBlockedHostEnabled(host, enabled),
    },
    exception: {
      id: "distractions-exception-websites",
      heading: t("settings.distractions.browser.exceptions"),
      description: t("settings.distractions.browser.exceptionsDescription"),
      emptyText: t("settings.distractions.browser.noExceptions"),
      websites: () => distractions.exceptionHosts,
      add: (text) => distractions.addExceptionHostsText(text),
      remove: (host) => distractions.removeExceptionHost(host),
      setEnabled: (host, enabled) => distractions.setExceptionHostEnabled(host, enabled),
    },
    allowed: {
      id: "distractions-allowed-websites",
      heading: t("settings.distractions.browser.allowedWebsites"),
      description: t("settings.distractions.browser.allowedWebsitesDescription"),
      emptyText: t("settings.distractions.browser.noAllowedWebsites"),
      websites: () => distractions.allowedHosts,
      add: (text) => distractions.addAllowedHostsText(text),
      remove: (host) => distractions.removeAllowedHost(host),
      setEnabled: (host, enabled) => distractions.setAllowedHostEnabled(host, enabled),
    },
  } satisfies Record<DistractionsHostList, WebsiteListContent>;
  const content: WebsiteListContent = $derived(contents[list]);

  let pendingAction = $state<PendingWebsiteAction | null>(null);

  async function addWebsites(text: string): Promise<string | null> {
    const problem = await content.add(text);
    if (!problem) return null;
    return problem.kind === "refused" && problem.reason === "invalid-hosts"
      ? t("settings.distractions.browser.invalidDomain")
      : t(distractionsEditProblemMessageKey(problem));
  }

  function requestEnabledChange(host: string, enabled: boolean): void {
    if (enabled) content.setEnabled(host, true);
    else pendingAction = { type: "disable", host };
  }

  function confirmPendingAction(): void {
    if (!pendingAction) return;
    if (pendingAction.type === "disable") content.setEnabled(pendingAction.host, false);
    else content.remove(pendingAction.host);
    pendingAction = null;
  }
</script>

<DistractionsRuleList
  id={content.id}
  heading={content.heading}
  description={content.description}
  placeholder={t("settings.distractions.browser.enterDomain")}
  emptyText={content.emptyText}
  items={content.websites().map((rule) => ({ id: rule.host, label: rule.host, enabled: rule.enabled }))}
  onAdd={addWebsites}
  onEnabledChange={requestEnabledChange}
  onDelete={(host) => (pendingAction = { type: "delete", host })}
  statisticsScope={showStatistics && list === "blocked" ? "websites" : undefined}
/>

{#if pendingAction}
  {@const disabling = pendingAction.type === "disable"}
  <ConfirmDialog
    title={t(disabling ? "settings.distractions.browser.websiteDisableTitle" : "settings.distractions.browser.websiteDeleteTitle", pendingAction.host)}
    message={t(disabling ? "settings.distractions.browser.websiteDisableMessage" : "settings.distractions.shared.cannotBeUndone")}
    confirmLabel={t(disabling ? "settings.distractions.shared.disableAction" : "settings.distractions.shared.deleteAction")}
    cancelLabel={t("settings.distractions.shared.cancelAction")}
    onConfirm={confirmPendingAction}
    onCancel={() => (pendingAction = null)}
  />
{/if}
