import type { ChatParticipantKind } from "$lib/chat/contracts";
import { localChatParticipant } from "./local-participant.svelte";

export interface ChatParticipantDisplaySource {
  id: string;
  kind: ChatParticipantKind;
  displayName: string;
}

/**
 * Resolves a participant label without rewriting durable message history.
 *
 * @param participant Participant identity returned by the Chat projection.
 * @param localProfileDisplayName Current folder-local profile display name.
 * @param localFallback Localized fallback used when the profile name is empty.
 * @returns The current local identity or the participant's durable display name.
 */
export function chatParticipantDisplayName(
  participant: ChatParticipantDisplaySource,
  localProfileDisplayName: string,
  localFallback: string,
): string {
  if (!localChatParticipant.isLocal(participant.id) ||participant.kind !== "local_user") {
    return participant.displayName;
  }
  return localProfileDisplayName.trim() || localFallback;
}
