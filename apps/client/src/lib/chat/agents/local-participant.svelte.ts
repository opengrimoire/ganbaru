import { readLocalChatParticipantId } from "$lib/api/chat";

/**
 * The id of the participant that is the local person. It derives from the person key, so every
 * enrolled device names the same person, and it is unknown until Chat reads it from the vault.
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
  read(): Promise<string> {
    return readLocalChatParticipantId();
  }

  /**
   * Records the id a read returned. The caller applies it only while the vault it read from is
   * still the active one.
   *
   * @param id Participant id returned by {@link read}.
   */
  apply(id: string): void {
    this.id = id;
  }

  /** Forgets the id when the active vault changes, so the previous vault's person is never shown. */
  clear(): void {
    this.id = null;
  }
}

export const localChatParticipant = new LocalChatParticipant();
