import type { EventColor } from "$lib/calendar/types";
import type { QuickNoteBackground, QuickNoteTag } from "$lib/quick-notes/types";
import type { Theme } from "$lib/themes";

/** What the phone dialog that names a new Quick notes tag takes, in the phone build and in its empty desktop variant. */
export interface QuickNoteTagCreateDialogProps {
  /** Color the new tag starts with, picked to differ from existing tags. */
  initialColor: EventColor;
  theme: Theme;
  /** Creates the tag, or rejects with an error whose message is shown. */
  onCreate: (name: string, color: EventColor, background: QuickNoteBackground | null) => Promise<QuickNoteTag>;
  /** Receives the created tag; the dialog closes through `onClose` afterward. */
  onCreated?: (tag: QuickNoteTag) => void;
  onClose: () => void;
}
