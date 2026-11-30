export interface NotesCompositionSignal {
  active: boolean;
  eventIsComposing: boolean;
}

export interface NotesCompositionKeySignal extends NotesCompositionSignal {
  key: string;
}

/** Open input compositions by the editor that owns each, since one block can be edited in several panes. */
export interface NotesCompositions {
  begin: (editor: object, blockId: string) => void;
  end: (editor: object) => void;
  isComposing: (blockId: string) => boolean;
}

/** Create an empty set of open input compositions. */
export function createNotesCompositions(): NotesCompositions {
  const blockIds = new Map<object, string>();
  return {
    begin: (editor, blockId) => void blockIds.set(editor, blockId),
    end: (editor) => void blockIds.delete(editor),
    isComposing: (blockId) => [...blockIds.values()].includes(blockId),
  };
}

/** The input compositions open in this window, whose end writes the text the editor shows. */
export const notesCompositions = createNotesCompositions();

/**
 * Return whether rich editor input should wait for the IME commit event.
 */
export function shouldDeferNotesCompositionInput(input: NotesCompositionSignal): boolean {
  return input.active || input.eventIsComposing;
}

/**
 * Return whether a key event belongs to the native IME session.
 */
export function shouldLetNativeCompositionHandleKeydown(
  input: NotesCompositionKeySignal,
): boolean {
  return input.active || input.eventIsComposing || input.key === "Process";
}
