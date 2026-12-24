<!--
  @component
  A People property value of a Notes database row, through the shared people picker. It offers the people and agents
  the row's database can name, plus anyone by a typed name, and saves the whole value on each change. The table and
  row page pass `onSave` so the change runs through their own save path; other views let it save the row directly and
  reload through `onSaved`.
-->
<script lang="ts">
  import type { HTMLButtonAttributes } from "svelte/elements";
  import PeoplePicker from "$lib/components/people/PeoplePicker.svelte";
  import type { PeoplePickerText } from "$lib/components/people/people-picker";
  import { updateNotesDataSourceRowProperty } from "$lib/api/notes/databases";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    applyNotesPeopleEdit,
    notesPeopleHolders,
    notesPeopleTypedNames,
    notesPeopleWire,
    NOTES_PERSON_NAME_MAX_CHARS,
    readNotesPeopleEntries,
    sameNotesPeopleEntries,
    type NotesPersonEntry,
    type NotesPersonWireEntry,
  } from "$lib/notes/database/people";
  import { notesDatabasePropertyPayload } from "$lib/notes/database/property-display";
  import type { NotesDatabaseTableColumn } from "$lib/notes/database/table";
  import { notesRefusalCode } from "$lib/notes/refusals";
  import type { NotesPage } from "$lib/notes/types";
  import type { AssigneeFailureReason, PeopleEdit } from "$lib/projects/assignees";
  import { getNotesPeople } from "$lib/stores/notes-people.svelte";

  let {
    row,
    column,
    appearance = "cell",
    disabled = false,
    draft = false,
    onSave,
    onSaved,
    triggerProps = {},
  }: {
    row: NotesPage;
    column: NotesDatabaseTableColumn;
    /** `cell` fills a table or list cell, `property` is a row page or card line, and `card` sits on a card. */
    appearance?: "property" | "cell" | "card";
    disabled?: boolean;
    /** Whether the row does not exist yet; a draft row of a table takes people through `onSave`. */
    draft?: boolean;
    /** Saves the value through the host's save path; resolves whether it landed. */
    onSave?: (value: NotesPersonWireEntry[]) => Promise<boolean>;
    /** Called after the picker saved the row itself, so the host reloads it. */
    onSaved?: () => void | Promise<void>;
    /** Attributes the host puts on the trigger, such as grid position and keyboard navigation. */
    triggerProps?: Omit<HTMLButtonAttributes, "children" | "onclick" | "class" | "disabled">;
  } = $props();

  const { t } = getLocalization();
  const notesPeople = getNotesPeople();

  /** The value the latest landed change wrote, kept until the row on screen catches up with it. */
  let written = $state.raw<{ rowId: string; base: NotesPersonEntry[]; next: NotesPersonEntry[] } | null>(null);

  const dataSourceId = $derived(row.parent.type === "data_source_id" ? row.parent.data_source_id : null);
  const stored = $derived(readNotesPeopleEntries(notesDatabasePropertyPayload(row, column)));
  const entries = $derived(written !== null && written.rowId === row.id && sameNotesPeopleEntries(stored, written.base) ? written.next : stored);
  const holders = $derived(notesPeopleHolders(entries));
  const typedNames = $derived(notesPeopleTypedNames(entries));
  const peopleView = $derived(dataSourceId === null ? { phase: "loading" as const } : notesPeople.people(dataSourceId));
  const text = $derived.by((): PeoplePickerText => {
    const name = column.name;
    return {
      label: name,
      none: t("notes.databasePeople.none"),
      noneLabel: t("notes.databasePeople.noneLabel", name),
      holders: (names) => t("notes.databasePeople.holders", name, names),
      changeFailed: t("notes.databasePeople.changeFailed"),
      notAllowed: t("notes.databasePeople.notAllowed"),
      loadingPeople: t("notes.databasePeople.loadingPeople", name),
      peopleFailed: t("notes.databasePeople.peopleFailed", name),
      noEditAccess: t("notes.databasePeople.noEditAccess"),
      noIdentity: t("notes.databasePeople.noIdentity"),
      saveFirst: t("notes.databasePeople.saveFirst"),
      loading: t("notes.databasePeople.loading"),
      readFailed: t("notes.databasePeople.readFailed"),
      identityFailed: t("notes.databasePeople.identityFailed"),
      agentsFailed: t("notes.databasePeople.agentsFailed"),
      outsidePeople: t("notes.databasePeople.outsidePeople"),
      outsidePerson: t("notes.databasePeople.outsidePerson"),
      addOutsidePerson: t("notes.databasePeople.addOutsidePerson"),
      removeOutsidePerson: (person) => t("notes.databasePeople.removeOutsidePerson", person),
    };
  });

  $effect(() => {
    if (dataSourceId !== null) notesPeople.ensure(dataSourceId);
  });

  function failureReason(error: unknown): AssigneeFailureReason {
    return notesRefusalCode(error) === "not_nameable" ? "not_assignable" : "failed";
  }

  /** Saves the value after `edit` on row `rowId`, from the entries on screen, so a quick second change keeps the first. */
  async function write(rowId: string, edit: PeopleEdit): Promise<void> {
    const base = entries;
    const next = applyNotesPeopleEdit(base, edit);
    if (sameNotesPeopleEntries(base, next)) return;
    const value = notesPeopleWire(next);
    if (onSave) {
      if (!(await onSave(value))) throw new Error("The host did not save the People value");
    } else {
      if (dataSourceId === null) throw new Error("The row is not in a data source");
      await updateNotesDataSourceRowProperty(dataSourceId, rowId, { property_id: column.id, value });
    }
    written = { rowId, base: stored, next };
    if (dataSourceId !== null) notesPeople.refresh(dataSourceId);
    await onSaved?.();
  }
</script>

<PeoplePicker
  {peopleView}
  {holders}
  outsideNames={typedNames}
  allowOutside
  outsideMaxChars={NOTES_PERSON_NAME_MAX_CHARS}
  {text}
  recordKey={draft && !onSave ? null : row.id}
  {write}
  {failureReason}
  onOpen={() => { if (dataSourceId !== null) notesPeople.refresh(dataSourceId); }}
  onRetryLoad={() => { if (dataSourceId !== null) void notesPeople.reload(dataSourceId); }}
  marker="notes-people"
  {triggerProps}
  {appearance}
  {disabled}
/>
