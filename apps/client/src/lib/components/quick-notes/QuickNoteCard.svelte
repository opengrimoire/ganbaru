<script lang="ts">
  import Archive from "@lucide/svelte/icons/archive";
  import ArchiveRestore from "@lucide/svelte/icons/archive-restore";
  import Bell from "@lucide/svelte/icons/bell";
  import CirclePlay from "@lucide/svelte/icons/circle-play";
  import GitCompareArrows from "@lucide/svelte/icons/git-compare-arrows";
  import Pin from "@lucide/svelte/icons/pin";
  import PinOff from "@lucide/svelte/icons/pin-off";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Square from "@lucide/svelte/icons/square";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getQuickNoteColor } from "$lib/quick-notes/colors";
  import { withQuickNoteTagLook } from "$lib/quick-notes/tags";
  import { quickNoteHasBodyText } from "$lib/quick-notes/body-text";
  import { partitionChecklist } from "$lib/quick-notes/checklist";
  import { formatPlaybackTime } from "$lib/music/playback";
  import type { EventColor } from "$lib/calendar/types";
  import { quickNoteReminderLabel, upcomingQuickNoteReminders } from "$lib/quick-notes/reminders";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import type { QuickNote, QuickNotesCollection, QuickNoteTag, QuickNoteTagLook } from "$lib/quick-notes/types";
  import type { Theme } from "$lib/themes";
  import QuickNoteBackgroundArt from "./QuickNoteBackgroundArt.svelte";
  import QuickNoteColorPicker from "./QuickNoteColorPicker.svelte";
  import QuickNoteImageMosaic from "./QuickNoteImageMosaic.svelte";
  import QuickNoteCopyTextButton from "./QuickNoteCopyTextButton.svelte";
  import QuickNoteRichText from "./QuickNoteRichText.svelte";
  import QuickNoteReminderPicker from "./QuickNoteReminderPicker.svelte";
  import QuickNoteTagPicker from "./QuickNoteTagPicker.svelte";

  let {
    note,
    collection,
    theme,
    tags,
    untaggedColor,
    onOpen,
    onPin,
    onColor,
    onBackground,
    onTag,
    onCreateTag,
    onAddReminder,
    onRemoveReminder,
    onArchive,
    onUnarchive,
    onTrash,
    onCopyText,
    onRestore,
    onDelete,
    mobileLayout = false,
    selecting = false,
  }: {
    note: QuickNote;
    collection: QuickNotesCollection;
    theme: Theme;
    tags: readonly QuickNoteTag[];
    /** Color of untagged notes, which a new tag avoids. */
    untaggedColor: EventColor;
    onOpen: () => void;
    onPin: (pinned: boolean) => void;
    onColor: (color: QuickNote["color"]) => void;
    onBackground: (background: QuickNote["background"]) => void;
    onTag: (tagId: string | null) => void;
    onCreateTag: (name: string, color: EventColor, background: QuickNote["background"]) => Promise<QuickNoteTag>;
    onAddReminder: (remindAtMs: number) => void;
    onRemoveReminder: (remindAtMs: number) => void;
    onArchive: () => void;
    onUnarchive: () => void;
    onTrash: () => void;
    onCopyText: () => Promise<boolean>;
    onRestore: () => void;
    onDelete: () => void;
    mobileLayout?: boolean;
    /** Whether notes are being selected, which steps the card's own actions aside for the selection bar. */
    selecting?: boolean;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
  /** Look of a tag being created from this card, shown until the tag is set or its creation is canceled. */
  let newTagLook = $state.raw<QuickNoteTagLook | null>(null);
  const look = $derived(withQuickNoteTagLook(note, newTagLook));
  const colors = $derived(getQuickNoteColor(look.color, theme));
  const tag = $derived(tags.find((candidate) => candidate.id === note.tagId) ?? null);
  /** Reminders still ahead, which a trashed note never rings. */
  const upcoming = $derived(collection === "trash" ? [] : upcomingQuickNoteReminders(note.reminders, Date.now()));
  const nextReminderLabel = $derived.by(() => {
    const next = upcoming[0];
    if (next === undefined) return null;
    return quickNoteReminderLabel(next, { locale: localization.locale, timeZone, timeFormat: preferences.calendarTimeFormat, t, nowMs: Date.now() });
  });
  /** Number of unchecked items a card lists before it hints at more. */
  const PREVIEW_ITEMS = 8;
  /** An image-only note shows just its mosaic; any other note keeps its text area, even when empty. */
  const hasText = $derived(
    note.hasConflict
      || tag !== null
      || upcoming.length > 0
      || note.title.length > 0
      || note.runs.length > 0
      || note.checklistSize > 0
      || note.recordings.length > 0
      || note.images.length === 0,
  );
  /** Unchecked items the card lists, which a listed note already limits and an opened note may not. */
  const previewItems = $derived(partitionChecklist(note.checklist).unchecked.slice(0, PREVIEW_ITEMS));
  const moreUnchecked = $derived(note.checklistSize - note.checklistChecked > previewItems.length);
  /** Preview runs; text the listing cut short ends with an ellipsis, as text the line clamp cuts does. */
  const previewRuns = $derived.by(() => {
    const last = note.runs.at(-1);
    if (!note.previewTruncated || !last) return note.runs;
    return [...note.runs.slice(0, -1), { ...last, content: `${last.content.trimEnd()}…` }];
  });
  const surfaceStyle = $derived(`--quick-card-bg: ${colors.bg}; --quick-card-fg: ${colors.text};`);
  const actionClass = "flex size-7 items-center justify-center rounded-md transition-colors hover:bg-black/10 aria-expanded:bg-black/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current dark:hover:bg-white/10 dark:aria-expanded:bg-white/10";
</script>

<article
  class="quick-note-card group relative isolate overflow-hidden rounded-xl"
  style={surfaceStyle}
>
  {#if look.background}<QuickNoteBackgroundArt design={look.background} {colors} />{/if}
  <!-- The focus ring is drawn over the images, which would otherwise cover an inset ring. -->
  <button
    type="button"
    class={`relative block w-full text-left outline-none after:pointer-events-none after:absolute after:inset-0 focus-visible:after:ring-2 focus-visible:after:ring-current focus-visible:after:ring-inset ${mobileLayout ? "min-h-12" : ""}`}
    onclick={onOpen}
  >
    {#if note.images.length > 0}
      <!-- The images keep the text's inset from the card edges. -->
      <span class={`block px-3.5 pt-3 ${hasText ? "" : mobileLayout ? "pb-3" : "pb-2"}`}>
        <QuickNoteImageMosaic images={note.images} variant="preview" />
      </span>
    {/if}
    {#if hasText}
      <span class={`block px-3.5 pt-3 ${mobileLayout ? "pb-3" : "pb-2"}`}>
        {#if note.hasConflict || tag || nextReminderLabel}
          <!-- The negative margin cancels the chip padding, so the first chip's text lines up with the title and body. -->
          <span class={`-ml-1.5 flex max-w-full flex-wrap items-center gap-1 ${note.title || note.runs.length > 0 || note.checklistSize > 0 ? "mb-1.5" : ""}`}>
            {#if note.hasConflict}
              <span class="inline-flex items-center gap-1 rounded-md bg-black/8 px-1.5 py-0.5 text-[0.65rem] font-medium dark:bg-white/10" title={t("quickNotes.conflict.cardHint")}>
                <GitCompareArrows class="size-3" strokeWidth={1.75} aria-hidden="true" />{t("quickNotes.conflict.badge")}
              </span>
            {/if}
            {#if tag}<span class="inline-flex max-w-full truncate rounded-md bg-black/8 px-1.5 py-0.5 text-[0.65rem] font-medium dark:bg-white/10">{tag.name}</span>{/if}
            {#if nextReminderLabel}
              <span class="inline-flex max-w-full items-center gap-1 truncate rounded-md bg-black/8 px-1.5 py-0.5 text-[0.65rem] font-medium dark:bg-white/10">
                <Bell class="size-3 shrink-0" strokeWidth={1.75} aria-hidden="true" />
                <span class="truncate">{nextReminderLabel}</span>
                {#if upcoming.length > 1}<span class="sr-only">{t("quickNotes.reminder.moreCount", upcoming.length - 1)}</span><span aria-hidden="true">+{upcoming.length - 1}</span>{/if}
              </span>
            {/if}
          </span>
        {/if}
        {#if note.title}
          <h3 class="mb-1.5 wrap-break-word text-[0.92rem] font-semibold leading-snug">{note.title}</h3>
        {/if}
        {#if note.runs.length > 0}
          <!-- The line clamp counts lines across the line blocks and ends the last shown line with an ellipsis; card headings stay within the title size. -->
          <div class="quick-note-preview line-clamp-12 text-[0.82rem] leading-relaxed [--quick-note-heading-1:1.12em] [--quick-note-heading-2:1.04em]">
            <QuickNoteRichText runs={previewRuns} />
          </div>
        {/if}
        {#if note.checklistSize > 0}
          <span class={["block text-[0.82rem] leading-relaxed", note.runs.length > 0 && "mt-1.5"]}>
            {#each previewItems as item (item.id)}
              <span class="flex items-start gap-2">
                <Square class="mt-[0.3rem] size-3.5 shrink-0 opacity-60" strokeWidth={1.5} aria-hidden="true" />
                <span class="line-clamp-3 min-w-0 wrap-break-word">{item.text}</span>
              </span>
            {/each}
            {#if moreUnchecked}<span class="block pl-5.5 opacity-60" aria-hidden="true">…</span>{/if}
            {#if note.checklistChecked > 0}
              <span class="mt-0.5 block opacity-70">{t("quickNotes.checklist.moreChecked", note.checklistChecked)}</span>
            {/if}
          </span>
        {/if}
        {#if note.recordings.length > 0}
          {@const first = note.recordings[0]}
          <span class={["flex items-center gap-2 text-xs", (note.runs.length > 0 || note.checklistSize > 0 || note.title) && "mt-2"]}>
            <span class="sr-only">{t("quickNotes.recordings.count", note.recordings.length)}</span>
            <span class="flex min-w-0 flex-1 items-center gap-2 rounded-xl bg-current/10 px-2 py-1.5" aria-hidden="true">
              <CirclePlay class="size-4 shrink-0" strokeWidth={1.5} />
              <span class="h-1 min-w-4 flex-1 rounded-full bg-current/25"></span>
              <span class="shrink-0 tabular-nums">{formatPlaybackTime(first?.durationMs ?? 0)}</span>
            </span>
            {#if note.recordings.length > 1}<span class="shrink-0 opacity-70" aria-hidden="true">+{note.recordings.length - 1}</span>{/if}
          </span>
        {/if}
      </span>
    {/if}
  </button>
  {#if !mobileLayout}
    <!-- The side padding lines the first icon up with the text above, past the space around the icon in its button.
      The row's empty space belongs to the card: a click there opens the note and a press there drags it, as above the row.
      Keyboard users open the note from the card's own button. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
    <div
      class={["quick-note-actions flex min-h-9 cursor-default items-center px-1.5 pb-1.5", selecting && "pointer-events-none invisible"]}
      role="toolbar"
      onclick={(event) => { if (event.target === event.currentTarget) onOpen(); }}
    >
      <span class="contents" data-quick-note-no-drag>
        {#if collection === "active"}
          <button class={actionClass} type="button" aria-label={note.pinned ? t("quickNotes.action.unpin") : t("quickNotes.action.pin")} title={note.pinned ? t("quickNotes.action.unpin") : t("quickNotes.action.pin")} onclick={() => onPin(!note.pinned)}>
            {#if note.pinned}<PinOff class="size-3.5" strokeWidth={1.5} />{:else}<Pin class="size-3.5" strokeWidth={1.5} />{/if}
          </button>
        {/if}
        {#if collection !== "trash"}
          <QuickNoteColorPicker color={note.color} background={note.background} {theme} onSelect={onColor} onSelectBackground={onBackground} buttonClass={actionClass} />
          <QuickNoteTagPicker tagId={note.tagId} {tags} {theme} defaultColor={untaggedColor} onSelect={onTag} onCreate={onCreateTag} onPreview={(next) => { newTagLook = next; }} buttonClass={actionClass} />
          <QuickNoteReminderPicker reminders={note.reminders} onAdd={onAddReminder} onRemove={onRemoveReminder} buttonClass={actionClass} />
          <button class={actionClass} type="button" aria-label={collection === "archive" ? t("quickNotes.action.unarchive") : t("quickNotes.action.archive")} title={collection === "archive" ? t("quickNotes.action.unarchive") : t("quickNotes.action.archive")} onclick={collection === "archive" ? onUnarchive : onArchive}>
            {#if collection === "archive"}<ArchiveRestore class="size-3.5" strokeWidth={1.5} />{:else}<Archive class="size-3.5" strokeWidth={1.5} />{/if}
          </button>
          <button class={actionClass} type="button" aria-label={t("quickNotes.action.trash")} title={t("quickNotes.action.trash")} onclick={onTrash}>
            <Trash2 class="size-3.5" strokeWidth={1.5} />
          </button>
          <QuickNoteCopyTextButton buttonClass={actionClass} iconClass="size-3.5" disabled={!quickNoteHasBodyText(note)} onCopy={onCopyText} />
        {:else}
          <button class={actionClass} type="button" aria-label={t("quickNotes.action.restore")} title={t("quickNotes.action.restore")} onclick={onRestore}>
            <RotateCcw class="size-3.5" strokeWidth={1.5} />
          </button>
          <button class={actionClass} type="button" aria-label={t("quickNotes.action.deletePermanently")} title={t("quickNotes.action.deletePermanently")} onclick={onDelete}>
            <Trash2 class="size-3.5" strokeWidth={1.5} />
          </button>
        {/if}
      </span>
    </div>
  {/if}
</article>

<style>
  .quick-note-card {
    background: var(--quick-card-bg);
    color: var(--quick-card-fg);
  }

  /* The actions appear without a fade: an opacity transition gives them a compositing layer for its duration, and WebKitGTK
     can blank the whole card while a fast pointer adds and drops those layers on many cards. */
  @media (hover: hover) and (pointer: fine) {
    .quick-note-actions {
      opacity: 0;
    }

    /* Keyboard focus shows the actions, while a clicked button keeps no hold on them once the pointer leaves. An open color
       or tag picker covers the card with its backdrop and takes focus, so its expanded trigger keeps the actions shown. */
    .quick-note-card:hover .quick-note-actions,
    .quick-note-card:has(:focus-visible) .quick-note-actions,
    .quick-note-actions:has(:global([aria-expanded="true"])) {
      opacity: 1;
    }

    /* An open note covers the card, whose actions stay hidden under the pointer. */
    :global([data-quick-notes-covered]) .quick-note-card .quick-note-actions {
      opacity: 0;
    }
  }
</style>
