<!--
  @component
  The small shared mark on a sidebar row: shown for an item the person shares or joined, with a label that says who
  holds it. Private items show nothing.
-->
<script lang="ts">
  import Users from "@lucide/svelte/icons/users";
  import type { ScopeRef } from "$lib/api/collaboration";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSharedScopes } from "$lib/stores/shared-scopes.svelte";
  import { cn } from "$lib/utils";
  import { sharedBadgeLabel } from "./shared-scopes-model";

  let { scope, size = 12, class: className }: { scope: ScopeRef; size?: number; class?: string } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const shared = getSharedScopes();
  const badge = $derived(shared.badge(scope));
  const label = $derived.by(() => {
    if (badge === null) return null;
    const kind = sharedBadgeLabel(badge);
    if (kind === "finishing") return t("collaboration.indicators.finishing");
    if (kind === "sharedWithYou") return t("collaboration.indicators.sharedWithYou", scope.kind);
    return t("collaboration.indicators.sharedByYou", scope.kind, badge.otherPeople, formatNumber(localization.locale, badge.otherPeople));
  });
</script>

{#if label !== null}
  <span class={cn("inline-flex shrink-0 items-center text-muted-foreground", badge?.pending && "opacity-60", className)} role="img" aria-label={label} data-app-tooltip={label} data-shared-badge>
    <Users {size} strokeWidth={1.75} aria-hidden="true" />
  </span>
{/if}
