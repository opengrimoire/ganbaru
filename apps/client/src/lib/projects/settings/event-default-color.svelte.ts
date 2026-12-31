import type { EventPlace } from "$lib/calendar/event-place";
import type { EventColor } from "$lib/calendar/types";
import { personalEventColor, savePersonalEventColor } from "$lib/projects/event-default-color";

/** The draft of the event color a person chose for one place, edited beside the shared event defaults. */
export interface EventDefaultColor {
  /** The chosen color, or undefined while the events of the place follow the avatar color. */
  readonly value: EventColor | undefined;
  readonly dirty: boolean;
  /** Reads the saved color of the place into the draft. */
  load(): void;
  change(color: EventColor | undefined): void;
  discard(): void;
  save(): void;
}

/** Creates the draft of the personal event color of `place`. */
export function createEventDefaultColor(place: () => EventPlace): EventDefaultColor {
  let saved = $state<EventColor | undefined>(personalEventColor(place()));
  let value = $state<EventColor | undefined>(personalEventColor(place()));

  return {
    get value() {
      return value;
    },
    get dirty() {
      return value !== saved;
    },
    load(): void {
      saved = personalEventColor(place());
      value = saved;
    },
    change(color: EventColor | undefined): void {
      value = color;
    },
    discard(): void {
      value = saved;
    },
    save(): void {
      if (value === saved) return;
      savePersonalEventColor(place(), value);
      saved = value;
    },
  };
}
