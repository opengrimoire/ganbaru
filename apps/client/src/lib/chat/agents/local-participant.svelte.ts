import { readLocalChatParticipantId } from "$lib/api/chat";

/**
 * The id of the participant that is the local person. It derives from the person key, so every
 * linked device names the same person, and it is unknown until Chat reads it from the vault.
 */
class LocalChatParticipant {
  id = $state<string | null>(null);

  /**
   * Whether `participantId` is the local person.
   *
   * @param participantId Participant id from a Chat projection.
   * @returns True once the local id is known and equals `participantId`.
   */
  isLocal(participantId: string): boolean {
    return this.id !== null && this.id === participantId;
  }

  /** Reads the local participant id from the vault. Rejects when the read fails. */
  async refresh(): Promise<void> {
    this.id = await readLocalChatParticipantId();
  }
}

export const localChatParticipant = new LocalChatParticipant();
