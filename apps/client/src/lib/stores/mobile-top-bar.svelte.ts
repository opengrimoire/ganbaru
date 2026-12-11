import { createSnippetSlot, type SnippetSlot } from "./snippet-slot.svelte";

const leading = createSnippetSlot();

/**
 * The control at the start of the phone's top bar, which the open workspace view supplies, such as the Projects,
 * Notes, or Chat context switcher. The view mounted last wins while several are mounted.
 */
export function getMobileTopBarLeading(): SnippetSlot {
  return leading;
}
