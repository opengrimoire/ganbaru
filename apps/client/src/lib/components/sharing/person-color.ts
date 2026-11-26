import { PALETTE_SIZE, type EventColor } from "$lib/calendar/types";

const FULL_TURN = 360;

/**
 * The palette color a person is drawn with: the color of their contact card when they are a contact, so they look the
 * same in the picker and in the list, and otherwise the palette slot their hue falls in, so the theme still paints it.
 */
export function personColor(contactColor: EventColor | null, hue: number): EventColor {
  if (contactColor !== null) return contactColor;
  const turn = ((hue % FULL_TURN) + FULL_TURN) % FULL_TURN;
  return Math.floor((turn / FULL_TURN) * PALETTE_SIZE);
}
