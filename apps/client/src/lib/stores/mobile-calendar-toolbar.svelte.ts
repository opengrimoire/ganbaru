import { createSnippetSlot, type SnippetSlot } from "./snippet-slot.svelte";

const pomodoro = createSnippetSlot();

/**
 * The Pomodoro control the phone shell supplies to every phone Calendar toolbar, which draws it before the view
 * selector.
 */
export function getMobileCalendarPomodoro(): SnippetSlot {
  return pomodoro;
}
