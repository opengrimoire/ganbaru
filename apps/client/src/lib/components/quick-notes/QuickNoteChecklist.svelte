<script lang="ts">
  import { tick } from "svelte";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import GripVertical from "@lucide/svelte/icons/grip-vertical";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import Checkbox from "$lib/components/ui/Checkbox.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { checklistItemText, partitionChecklist } from "$lib/quick-notes/checklist";
  import {
    QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS,
    QUICK_NOTE_CHECKLIST_LIMIT,
    type QuickNoteChecklistItem,
  } from "$lib/quick-notes/types";

  /**
   * The checklist of a note: unchecked items in list order, then a collapsible section of checked items. The parent owns
   * the items; every edit reaches it through `onChange` as the whole next list.
   */
  let {
    items,
    readOnly,
    mobileLayout,
    onChange,
    onLimit,
  }: {
    items: readonly QuickNoteChecklistItem[];
    readOnly: boolean;
    mobileLayout: boolean;
    onChange: (next: QuickNoteChecklistItem[]) => void;
    /** Reports an edit refused because the note already holds the most items it can. */
    onLimit: () => void;
  } = $props();

  const { t } = getLocalization();
  const sections = $derived(partitionChecklist(items));
  const full = $derived(items.length >= QUICK_NOTE_CHECKLIST_LIMIT);
  let checkedOpen = $state(true);
  let root = $state<HTMLDivElement | null>(null);

  /** A row being dragged by its handle: where it started, how far the pointer moved, and where it would land. */
  type Drag = {
    readonly id: string;
    readonly pointerId: number;
    readonly startY: number;
    readonly from: number;
    readonly rows: readonly { readonly top: number; readonly height: number }[];
    offset: number;
    to: number;
  };
  let drag = $state<Drag | null>(null);

  function newItem(text: string, checked: boolean): QuickNoteChecklistItem {
    return { id: crypto.randomUUID(), text, checked };
  }

  function textareaFor(id: string): HTMLTextAreaElement | null {
    return root?.querySelector<HTMLTextAreaElement>(`[data-checklist-item="${CSS.escape(id)}"] textarea`) ?? null;
  }

  /** Focuses an item's text once it renders, with the caret at `caret` or at the end. */
  async function focusItem(id: string, caret?: number): Promise<void> {
    await tick();
    const input = textareaFor(id);
    if (!input) return;
    input.focus();
    const position = Math.min(caret ?? input.value.length, input.value.length);
    input.setSelectionRange(position, position);
  }

  function update(id: string, change: Partial<Omit<QuickNoteChecklistItem, "id">>): void {
    onChange(items.map((item) => (item.id === id ? { ...item, ...change } : item)));
  }

  /** Inserts items after `afterId` in list order, or after the last unchecked item when `afterId` is null. */
  function insertAfter(afterId: string | null, added: readonly QuickNoteChecklistItem[]): QuickNoteChecklistItem[] | null {
    if (added.length === 0) return [...items];
    if (items.length + added.length > QUICK_NOTE_CHECKLIST_LIMIT) {
      onLimit();
      return null;
    }
    const anchor = afterId ?? sections.unchecked.at(-1)?.id ?? null;
    const index = anchor === null ? -1 : items.findIndex((item) => item.id === anchor);
    const next = [...items];
    next.splice(index + 1, 0, ...added);
    return next;
  }

  /** Adds an empty unchecked item after the unchecked ones and focuses it. */
  export function appendItem(): void {
    if (readOnly) return;
    const item = newItem("", false);
    const next = insertAfter(null, [item]);
    if (!next) return;
    onChange(next);
    void focusItem(item.id);
  }

  /** The text of an empty unchecked item at the end of the unchecked ones, added when there is none. */
  export async function emptyItemText(): Promise<HTMLElement | null> {
    if (readOnly) return null;
    const last = sections.unchecked.at(-1);
    if (last && last.text.trim() === "") return textareaFor(last.id);
    const item = newItem("", false);
    const next = insertAfter(null, [item]);
    if (!next) return null;
    onChange(next);
    await tick();
    return textareaFor(item.id);
  }

  /** Focuses the first unchecked item, adding one when there is none. */
  export function focusFirst(): void {
    const first = sections.unchecked[0];
    if (first) void focusItem(first.id, 0);
    else appendItem();
  }

  /** Neighbors of an item within its own section, in display order. */
  function sectionOf(item: QuickNoteChecklistItem): QuickNoteChecklistItem[] {
    return item.checked ? sections.checked : sections.unchecked;
  }

  /** Puts a section's items back in the list slots that section held, so the other section keeps its places. */
  function withSectionOrder(checked: boolean, order: readonly QuickNoteChecklistItem[]): QuickNoteChecklistItem[] {
    let index = 0;
    return items.map((item) => (item.checked === checked ? order[index++] : item));
  }

  function moveWithinSection(item: QuickNoteChecklistItem, from: number, to: number): void {
    if (from === to) return;
    const order = [...sectionOf(item)];
    const [moved] = order.splice(from, 1);
    order.splice(to, 0, moved);
    onChange(withSectionOrder(item.checked, order));
  }

  function splitItem(item: QuickNoteChecklistItem, input: HTMLTextAreaElement): void {
    const before = input.value.slice(0, input.selectionStart);
    const after = input.value.slice(input.selectionEnd);
    const added = newItem(after, item.checked);
    const next = insertAfter(item.id, [added]);
    if (!next) return;
    onChange(next.map((current) => (current.id === item.id ? { ...current, text: before } : current)));
    void focusItem(added.id, 0);
  }

  /** Joins an item onto the end of the previous one in its section, or removes it when it is empty. */
  function joinBackward(item: QuickNoteChecklistItem): boolean {
    const section = sectionOf(item);
    const index = section.findIndex((current) => current.id === item.id);
    const previous = section[index - 1];
    if (!previous) {
      if (item.text.length > 0) return false;
      const following = section[index + 1];
      onChange(items.filter((current) => current.id !== item.id));
      if (following) void focusItem(following.id, 0);
      return true;
    }
    const caret = previous.text.length;
    const joined = (previous.text + item.text).slice(0, QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS);
    onChange(items
      .filter((current) => current.id !== item.id)
      .map((current) => (current.id === previous.id ? { ...current, text: joined } : current)));
    void focusItem(previous.id, caret);
    return true;
  }

  /** Joins the next item of the section onto the end of this one. */
  function joinForward(item: QuickNoteChecklistItem): boolean {
    const section = sectionOf(item);
    const following = section[section.findIndex((current) => current.id === item.id) + 1];
    if (!following) return false;
    const caret = item.text.length;
    const joined = (item.text + following.text).slice(0, QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS);
    onChange(items
      .filter((current) => current.id !== following.id)
      .map((current) => (current.id === item.id ? { ...current, text: joined } : current)));
    void focusItem(item.id, caret);
    return true;
  }

  function removeItem(item: QuickNoteChecklistItem): void {
    const section = sectionOf(item);
    const index = section.findIndex((current) => current.id === item.id);
    const neighbor = section[index + 1] ?? section[index - 1];
    const hadFocus = root?.querySelector(`[data-checklist-item="${CSS.escape(item.id)}"]`)?.contains(document.activeElement) ?? false;
    onChange(items.filter((current) => current.id !== item.id));
    if (hadFocus && neighbor) void focusItem(neighbor.id);
  }

  function handleKeydown(event: KeyboardEvent & { currentTarget: HTMLTextAreaElement }, item: QuickNoteChecklistItem): void {
    if (readOnly || event.isComposing) return;
    const input = event.currentTarget;
    const collapsed = input.selectionStart === input.selectionEnd;
    const section = sectionOf(item);
    const index = section.findIndex((current) => current.id === item.id);
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault();
      splitItem(item, input);
    } else if (event.key === "Backspace" && collapsed && input.selectionStart === 0) {
      if (joinBackward(item)) event.preventDefault();
    } else if (event.key === "Delete" && collapsed && input.selectionStart === input.value.length) {
      if (joinForward(item)) event.preventDefault();
    } else if (event.altKey && (event.key === "ArrowUp" || event.key === "ArrowDown")) {
      event.preventDefault();
      const to = Math.max(0, Math.min(section.length - 1, index + (event.key === "ArrowUp" ? -1 : 1)));
      moveWithinSection(item, index, to);
      void focusItem(item.id, input.selectionStart);
    } else if (event.key === "ArrowUp" && collapsed && input.selectionStart === 0 && section[index - 1]) {
      event.preventDefault();
      void focusItem(section[index - 1].id);
    } else if (event.key === "ArrowDown" && collapsed && input.selectionStart === input.value.length && section[index + 1]) {
      event.preventDefault();
      void focusItem(section[index + 1].id, 0);
    }
  }

  /**
   * Gives an item the first of several lines and adds one item after it for each other line, then puts the caret at
   * `caret` in the last one.
   *
   * @returns Whether the items were added, which the item limit can refuse.
   */
  function spreadLines(item: QuickNoteChecklistItem, lines: readonly string[], caret: number): boolean {
    const [head, ...rest] = lines.map((line) => checklistItemText(line).slice(0, QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS));
    const added = rest.map((line) => newItem(line, item.checked));
    const last = added.at(-1);
    const next = insertAfter(item.id, added);
    if (!next || !last) return false;
    onChange(next.map((current) => (current.id === item.id ? { ...current, text: head } : current)));
    void focusItem(last.id, caret);
    return true;
  }

  /** Pasting several lines into an item makes one item per line, starting at the caret. */
  function handlePaste(event: ClipboardEvent & { currentTarget: HTMLTextAreaElement }, item: QuickNoteChecklistItem): void {
    const text = event.clipboardData?.getData("text/plain") ?? "";
    const lines = text.replace(/\r\n?/gu, "\n").split("\n");
    if (readOnly || lines.length < 2) return;
    event.preventDefault();
    const input = event.currentTarget;
    const caret = lines[lines.length - 1].length;
    lines[0] = input.value.slice(0, input.selectionStart) + lines[0];
    lines[lines.length - 1] += input.value.slice(input.selectionEnd);
    spreadLines(item, lines, caret);
  }

  /**
   * Keeps an item on one line. A line break that reaches the text, as some phone keyboards send Enter, splits the item
   * there like Enter does.
   */
  function handleInput(event: Event & { currentTarget: HTMLTextAreaElement }, item: QuickNoteChecklistItem): void {
    const input = event.currentTarget;
    const value = input.value.replace(/\r\n?/gu, "\n");
    const lines = value.split("\n");
    const text = lines.length > 1 && spreadLines(item, lines, 0) ? lines[0] : value;
    const kept = checklistItemText(text).slice(0, QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS);
    // The box shows the stored text even when that text did not change, as after a split at its end.
    if (input.value !== kept) input.value = kept;
    if (lines.length === 1 || kept !== lines[0]) update(item.id, { text: kept });
  }

  /** Phone keyboards may skip the Backspace key event, so a backward delete at the start joins items here too. */
  function handleBeforeInput(event: InputEvent & { currentTarget: HTMLTextAreaElement }, item: QuickNoteChecklistItem): void {
    const input = event.currentTarget;
    if (readOnly || event.inputType !== "deleteContentBackward") return;
    if (input.selectionStart !== 0 || input.selectionEnd !== 0) return;
    if (joinBackward(item)) event.preventDefault();
  }

  /** Grows an item's text box with its wrapped lines, since items hold one line that may wrap. */
  function autosize(node: HTMLTextAreaElement, _text: string): { update: (text: string) => void; destroy: () => void } {
    const fit = () => {
      node.style.height = "auto";
      node.style.height = `${node.scrollHeight}px`;
    };
    fit();
    const observer = new ResizeObserver(fit);
    observer.observe(node);
    return { update: fit, destroy: () => observer.disconnect() };
  }

  function startDrag(event: PointerEvent, item: QuickNoteChecklistItem): void {
    if (readOnly || event.button !== 0 || !root) return;
    const rows = [...root.querySelectorAll<HTMLElement>("[data-checklist-unchecked] [data-checklist-item]")]
      .map((row) => row.getBoundingClientRect())
      .map((rect) => ({ top: rect.top, height: rect.height }));
    const from = sections.unchecked.findIndex((current) => current.id === item.id);
    if (from < 0 || rows.length !== sections.unchecked.length) return;
    event.preventDefault();
    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    drag = { id: item.id, pointerId: event.pointerId, startY: event.clientY, from, rows, offset: 0, to: from };
  }

  function moveDrag(event: PointerEvent): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const offset = event.clientY - drag.startY;
    const source = drag.rows[drag.from];
    const center = source.top + source.height / 2 + offset;
    let to = 0;
    drag.rows.forEach((row, index) => {
      if (index !== drag?.from && row.top + row.height / 2 < center) to += 1;
    });
    drag.offset = offset;
    drag.to = to;
  }

  function endDrag(event: PointerEvent, commit: boolean): void {
    if (!drag || event.pointerId !== drag.pointerId) return;
    const { id, from, to } = drag;
    drag = null;
    const item = items.find((current) => current.id === id);
    if (commit && item) moveWithinSection(item, from, to);
  }

  /** How far a row moves aside while another row is dragged over it. */
  function dragShift(index: number): number {
    if (!drag || index === drag.from) return 0;
    const height = drag.rows[drag.from].height;
    if (index > drag.from && index <= drag.to) return -height;
    if (index < drag.from && index >= drag.to) return height;
    return 0;
  }
</script>

{#snippet row(item: QuickNoteChecklistItem, index: number)}
  {@const dragged = drag?.id === item.id}
  <div
    class={["group relative flex items-start gap-1.5", dragged ? "z-10 rounded-md bg-(--quick-editor-bg) shadow-md" : drag && "transition-transform duration-150"]}
    style={dragged ? `transform: translateY(${drag?.offset ?? 0}px)` : item.checked ? undefined : `transform: translateY(${dragShift(index)}px)`}
    data-checklist-item={item.id}
  >
    {#if !readOnly && !item.checked}
      <button
        class={["-ml-1 flex w-5 shrink-0 cursor-grab touch-none items-center justify-center self-stretch rounded-sm opacity-45 transition-opacity focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current active:cursor-grabbing", mobileLayout ? "" : "pointer-fine:opacity-0 pointer-fine:group-hover:opacity-45 pointer-fine:group-focus-within:opacity-45"]}
        type="button"
        tabindex="-1"
        aria-label={t("quickNotes.checklist.reorder")}
        title={t("quickNotes.checklist.reorder")}
        onpointerdown={(event) => startDrag(event, item)}
        onpointermove={moveDrag}
        onpointerup={(event) => endDrag(event, true)}
        onpointercancel={(event) => endDrag(event, false)}
      ><GripVertical class="size-4" strokeWidth={1.5} aria-hidden="true" /></button>
    {:else if !readOnly}
      <span class="-ml-1 w-5 shrink-0" aria-hidden="true"></span>
    {/if}
    <Checkbox
      class={mobileLayout ? "mt-1" : "mt-1.25"}
      checked={item.checked}
      disabled={readOnly}
      label={t("quickNotes.checklist.done")}
      onChange={(checked) => update(item.id, { checked })}
    />
    <textarea
      use:autosize={item.text}
      rows="1"
      value={item.text}
      maxlength={QUICK_NOTE_CHECKLIST_ITEM_MAX_CHARS}
      readonly={readOnly}
      spellcheck={!readOnly}
      aria-label={t("quickNotes.checklist.item")}
      class={["min-w-0 flex-1 resize-none overflow-hidden bg-transparent leading-relaxed outline-none", mobileLayout ? "text-base" : "text-[0.92rem]", item.checked && "line-through opacity-60"]}
      onbeforeinput={(event) => handleBeforeInput(event, item)}
      oninput={(event) => handleInput(event, item)}
      onkeydown={(event) => handleKeydown(event, item)}
      onpaste={(event) => handlePaste(event, item)}
    ></textarea>
    {#if !readOnly}
      <button
        class={["flex size-7 shrink-0 items-center justify-center rounded-md transition-opacity hover:bg-current/10 focus-visible:opacity-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current", mobileLayout ? "opacity-0 group-focus-within:opacity-70" : "opacity-0 group-hover:opacity-70 group-focus-within:opacity-70"]}
        type="button"
        aria-label={t("quickNotes.checklist.remove")}
        title={t("quickNotes.checklist.remove")}
        onclick={() => removeItem(item)}
      ><X class="size-4" strokeWidth={1.5} aria-hidden="true" /></button>
    {/if}
  </div>
{/snippet}

<!-- Checkboxes and their marks follow the note's text color instead of the app accent. -->
<div bind:this={root} class="quick-note-checklist flex flex-col" data-quick-note-checklist>
  <div class="flex flex-col" data-checklist-unchecked>
    {#each sections.unchecked as item, index (item.id)}
      {@render row(item, index)}
    {/each}
  </div>
  {#if !readOnly}
    <button
      class={["flex items-center gap-1.5 self-start rounded-md py-1 pr-2 opacity-60 transition-opacity hover:opacity-90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-30", mobileLayout ? "min-h-11 text-base" : "text-[0.92rem]"]}
      type="button"
      disabled={full}
      onclick={appendItem}
    ><Plus class="ml-5 size-4" strokeWidth={1.5} aria-hidden="true" />{t("quickNotes.checklist.add")}</button>
  {/if}
  {#if sections.checked.length > 0}
    <div class="mt-1 border-t border-current/15 pt-1">
      <button
        class={["flex items-center gap-1.5 rounded-md py-1 pr-2 text-sm opacity-70 hover:opacity-90 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current", mobileLayout && "min-h-11"]}
        type="button"
        aria-expanded={checkedOpen}
        onclick={() => { checkedOpen = !checkedOpen; }}
      >
        <ChevronDown class={["size-4 transition-transform", !checkedOpen && "-rotate-90"]} strokeWidth={1.5} aria-hidden="true" />
        {t("quickNotes.checklist.checkedCount", sections.checked.length)}
      </button>
      {#if checkedOpen}
        <div class="flex flex-col">
          {#each sections.checked as item, index (item.id)}
            {@render row(item, index)}
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .quick-note-checklist {
    --primary: var(--quick-editor-fg);
    --primary-foreground: var(--quick-editor-bg);
    --foreground: var(--quick-editor-fg);
    --ring: var(--quick-editor-fg);
  }
</style>
