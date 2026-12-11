import { createSnippetSlot, type SnippetSlot } from "./snippet-slot.svelte";

const pomodoro = createSnippetSlot();

/**
 * The Pomodoro control the phone shell supplies to every phone Calendar, which draws it above its create button.
 */
export function getMobileCalendarPomodoro(): SnippetSlot {
  return pomodoro;
}
