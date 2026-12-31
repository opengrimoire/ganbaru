import { followsGroupMusic, groupMusicChoice, saveGroupMusicChoice } from "$lib/projects/event-default-group-music";

export type EventDefaultGroupMusic = ReturnType<typeof createEventDefaultGroupMusic>;

/**
 * The draft of whether the new events of a project take the default music of its group. It is saved with the rest of
 * the event defaults, and it is personal like the music.
 */
export function createEventDefaultGroupMusic(options: {
  projectId: () => string;
  /** The group the person keeps the project in, or null outside every group. */
  groupId: () => string | null;
  /** Whether the project has default music of its own saved, which decides while the person chose nothing. */
  hasOwnMusic: () => boolean;
}) {
  let savedChoice = $state<boolean | undefined>(undefined);
  let choice = $state<boolean | undefined>(undefined);

  const saved = $derived(
    followsGroupMusic({ groupId: options.groupId(), choice: savedChoice, hasOwnMusic: options.hasOwnMusic() }),
  );
  const followed = $derived(
    followsGroupMusic({ groupId: options.groupId(), choice, hasOwnMusic: options.hasOwnMusic() }),
  );

  return {
    /** Whether the draft follows the group. */
    get followed(): boolean {
      return followed;
    },
    get dirty(): boolean {
      return followed !== saved;
    },
    load(): void {
      savedChoice = groupMusicChoice(options.projectId());
      choice = savedChoice;
    },
    change(next: boolean): void {
      choice = next;
    },
    discard(): void {
      choice = savedChoice;
    },
    /** Stores the draft as the choice of the person, once it differs from what the project did before. */
    save(): void {
      if (followed === saved) return;
      const next = followed;
      saveGroupMusicChoice(options.projectId(), next);
      savedChoice = next;
      choice = next;
    },
  };
}
