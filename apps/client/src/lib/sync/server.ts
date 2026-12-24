import type { DeliveredScope } from "$lib/api/collaboration";
import type { SyncCompanionReason, SyncCompanionView, SyncServerError, SyncServerView } from "$lib/api/sync";
import { formatList } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";
import type { Translate } from "$lib/i18n/translator.svelte";
import { syncRelayProblemLabel } from "./status";

/** Hexadecimal characters per group when a certificate fingerprint is shown. */
const FINGERPRINT_GROUP = 4;

/** Splits a hexadecimal fingerprint into short groups so it wraps and reads aloud in pieces. */
export function groupSyncFingerprint(fingerprint: string): string {
  const groups: string[] = [];
  for (let index = 0; index < fingerprint.length; index += FINGERPRINT_GROUP) {
    groups.push(fingerprint.slice(index, index + FINGERPRINT_GROUP));
  }
  return groups.join(" ");
}

/** Shared items named one by one before a question counts the rest. */
const NAMED_SHARES = 5;

/** The names of the shared items a server delivers, as one readable list, or null when it delivers none. */
export function deliveredShareNames(
  t: Translate,
  locale: AppLocale,
  scopes: readonly DeliveredScope[],
): string | null {
  if (scopes.length === 0) return null;
  const names = scopes.map((scope) => scope.title ?? t(`collaboration.indicators.untitled.${scope.kind}`));
  const hidden = names.length - NAMED_SHARES;
  return formatList(locale, hidden > 0 ? [...names.slice(0, NAMED_SHARES), t("sync.server.moreShares", hidden)] : names);
}

/** Why a full copy runs no delivery to other people, for each reason the server gives. */
const COMPANION_REASON_KEYS = {
  unsupported: "contacts.server.error.unsupported",
  portTaken: "contacts.server.error.port_taken",
  noSpace: "contacts.server.error.no_space",
  wrongIdentity: "sync.server.deliveryFailed",
  failed: "sync.server.deliveryFailed",
} as const satisfies Record<SyncCompanionReason, string>;

/** Why the delivery to other people does not answer; the server's own reason comes before what the probe saw. */
function companionProblemLabel(t: Translate, companion: SyncCompanionView): string {
  if (companion.reason !== null) return t(COMPANION_REASON_KEYS[companion.reason]);
  const { problem } = companion.probe;
  if (problem === null || problem === "unreachable") return t("contacts.server.error.address_closed");
  return syncRelayProblemLabel(t, problem);
}

/**
 * Describes the vault's server: its addresses, certificate, for a relay whether it answered and speaks this build's
 * protocol, and for a full copy that delivers to other people whether that works, with the localized reason for each
 * that does not.
 */
export function syncServerLines(t: Translate, server: SyncServerView): string[] {
  const lines: string[] = [];
  if (server.endpoints.length > 0) lines.push(t("sync.server.endpoints", server.endpoints.join(", ")));
  if (server.certificateFingerprint) {
    lines.push(t("sync.server.fingerprint", groupSyncFingerprint(server.certificateFingerprint)));
  }
  const companion = server.companion;
  if (companion !== null) {
    const addresses = companion.endpoints.join(", ");
    if (companion.probe.compatible) lines.push(t("sync.server.deliversAt", addresses));
    else lines.push(t("sync.server.notDeliveringAt", addresses), companionProblemLabel(t, companion));
  }
  const probe = server.probe;
  if (probe === null) return lines;
  const versionProblem = probe.problem === "relayNeedsUpdate" || probe.problem === "deviceNeedsUpdate";
  if (probe.protocolVersion !== null) lines.push(t("sync.server.reachable", probe.protocolVersion));
  else if (!versionProblem) lines.push(t("sync.server.unreachable"));
  if (probe.problem !== null) lines.push(syncRelayProblemLabel(t, probe.problem));
  return lines;
}

/** Explains why adding or removing the server failed, using the relay's problem when it refused. */
export function syncServerErrorLabel(t: Translate, error: SyncServerError): string {
  if (error.code === "relay") {
    return error.problem === null ? t("sync.server.errors.failed") : syncRelayProblemLabel(t, error.problem);
  }
  return t(`sync.server.errors.${error.code}`);
}
