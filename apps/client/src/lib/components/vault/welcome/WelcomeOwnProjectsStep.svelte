<script lang="ts">
  import { onMount, tick } from "svelte";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import { deleteProjectIconAssetsIfUnreferenced, projectIconAssetUrl } from "$lib/api/project-icons";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PictureCropDialog from "$lib/components/ui/PictureCropDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { createProjectPictureEditor, type ProjectPictureTarget } from "$lib/projects/picture-editor.svelte";
  import { getProjects } from "$lib/stores/projects.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { revealInScroller } from "$lib/utils/scroll-reveal";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import { createOwnProjectsEditor, type OwnGroupRow, type OwnProjectRow, type OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";
  import {
    ONBOARDING_SECONDARY_BUTTON_CLASS,
    WELCOME_COLUMN_CLASS,
    WELCOME_TOP_PADDING_CLASS,
  } from "$lib/vault/welcome-layout";
  import OwnNameMark from "./own-projects/OwnNameMark.svelte";
  import OwnPlaceAvatar from "./own-projects/OwnPlaceAvatar.svelte";
  import OwnPlaceFields from "./own-projects/OwnPlaceFields.svelte";
  import OwnPlacePanel from "./own-projects/OwnPlacePanel.svelte";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen where the person adds the projects they work on and, if they want, groups them. It is a list to
   * type into, where each project shows its picture as it is written: Enter goes to the next name, and Enter on the empty
   * last one moves on. Touch draws boxed sections with large rows; desktop draws one list of compact rows. The
   * picture of a project opens its picture and group to edit, in a panel or, on touch, in a sheet.
   * Nothing is required, so an empty list simply creates nothing. The host keeps `editor` while the screens change and
   * saves it when the person moves on.
   */
  let {
    editor = $bindable(null),
    onContinue,
  }: {
    editor?: OwnProjectsEditor | null;
    /** Moves to the next screen, for Enter on the empty last name. */
    onContinue: () => void;
  } = $props();

  const { t } = getLocalization();
  const fieldId = $props.id();
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const LAYOUT = touch
    ? {
        avatarSize: 40,
        badge: "size-5",
        badgeIconSize: 10,
        list: "gap-4",
        section: "flex min-w-0 flex-col divide-y divide-border overflow-hidden rounded-xl border border-border",
        groupSection: "",
        groupRows: "flex min-w-0 flex-col divide-y divide-border",
        row: "",
        groupRow: "bg-accent/50",
        picture: "grid size-14 shrink-0 place-items-center",
        field: "min-h-14 pr-3",
        markedField: "pr-11",
        remove: "mr-1.5 size-11",
        problem: "pr-3 pb-3 pl-14",
      }
    : {
        avatarSize: 30,
        badge: "size-4",
        badgeIconSize: 8,
        list: "",
        section: "flex min-w-0 flex-col",
        groupSection: "mt-6",
        groupRows: "flex min-w-0 flex-col",
        row: "group/row border-b border-border",
        groupRow: "group/row border-b border-border",
        picture: "mr-3 grid h-11 w-8 shrink-0 place-items-center",
        field: "min-h-11 pr-3",
        markedField: "pr-9",
        remove: "size-8 opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100",
        problem: "pb-2.5 pl-11",
      };

  /** Names suggested in the empty rows. The projects outside every group start with the first ones. */
  const PROJECT_PLACEHOLDERS = [
    "vaultSetup.ownProjects.projectPlaceholders.thesis",
    "vaultSetup.ownProjects.projectPlaceholders.startup",
    "vaultSetup.ownProjects.projectPlaceholders.novel",
    "vaultSetup.ownProjects.projectPlaceholders.physics",
    "vaultSetup.ownProjects.projectPlaceholders.website",
    "vaultSetup.ownProjects.projectPlaceholders.videoGame",
  ] as const;
  /** Where the groups start in {@link PROJECT_PLACEHOLDERS}, each one further than the last, so they suggest other names. */
  const GROUPED_PLACEHOLDER_START = 3;
  const GROUP_PLACEHOLDERS = [
    "vaultSetup.ownProjects.groupPlaceholders.university",
    "vaultSetup.ownProjects.groupPlaceholders.company",
    "vaultSetup.ownProjects.groupPlaceholders.personal",
  ] as const;

  const list = editor ?? createOwnProjectsEditor(getProjects(), deletePicture);
  const viewport = getViewport();
  let root = $state<HTMLElement | null>(null);
  let scroller = $state<HTMLElement | null>(null);
  /** The project or group whose picture was opened last, which keeps the focus and any error once it closes. */
  let pictureKey = $state<string | null>(null);
  let pictureOpen = $state(false);
  let loadFailed = $state(false);
  let pictureError = $state<string | null>(null);

  const openedPlace = $derived(
    pictureOpen && pictureKey !== null ? list.projectRow(pictureKey) ?? list.groupRow(pictureKey) : undefined,
  );

  const picture = createProjectPictureEditor({
    discard: list.discardImage,
    onError: (message) => {
      pictureError = message;
      // The panel would cover the message under the name; the sheet shows it inside.
      if (message !== null && !touch) pictureOpen = false;
    },
    onCropOpened: () => (pictureOpen = false),
    onCropClosed: () => pictureElement()?.focus({ preventScroll: true }),
  });

  function deletePicture(path: string): void {
    void deleteProjectIconAssetsIfUnreferenced([path]).catch((error: unknown) => {
      console.error("Failed to delete a discarded project picture", error);
    });
  }

  function pictureTarget(key: string): ProjectPictureTarget {
    return {
      image: () => (list.projectRow(key) ?? list.groupRow(key))?.image,
      setImage: (image) => list.setImage(key, image),
    };
  }

  async function load(): Promise<boolean> {
    try {
      await list.load();
      loadFailed = false;
    } catch (error: unknown) {
      console.error("Failed to load projects for the welcome screen", error);
      loadFailed = true;
    }
    return !loadFailed;
  }

  onMount(() => {
    editor = list;
    void load();
    // A soft keyboard would cover the screen before the person has read it.
    if (!touch) focusField(list.rowsOf(null).at(-1)?.key ?? null, true);
  });

  function focusField(key: string | null, instant = false): void {
    if (key === null) return;
    focusInView(root?.querySelector<HTMLInputElement>(`input[data-own-project-field="${key}"]`) ?? null, instant);
  }

  /**
   * Focuses a control of a project or group and scrolls to show it whole, a group with its projects, along with what
   * comes after it, such as the next name to fill or the button that creates a group.
   */
  function focusInView(element: HTMLElement | null, instant = false): void {
    if (!element) return;
    element.focus({ preventScroll: true });
    const row = element.closest("li");
    const section = element.closest("[role='group']") ?? row?.parentElement;
    const place = row ?? section;
    if (!scroller || !place) return;
    const next = place.nextElementSibling ?? section?.nextElementSibling ?? place;
    revealInScroller(scroller, place, next, { visibleBottom: viewport.visibleBottom, instant });
  }

  function pictureElement(): HTMLButtonElement | null {
    return root?.querySelector<HTMLButtonElement>(`button[data-own-project-picture="${pictureKey}"]`) ?? null;
  }

  $effect(() => {
    const key = list.focusKey;
    if (key === null) return;
    list.clearFocus();
    void tick().then(() => focusField(key));
  });

  function togglePicture(key: string): void {
    pictureOpen = !(pictureOpen && pictureKey === key);
    pictureKey = key;
    pictureError = null;
  }

  /** Follows a project to the group it was moved to, which can be off screen. */
  function showMovedProject(): void {
    pictureOpen = false;
    void tick().then(() => focusInView(pictureElement()));
  }

  /** Names a project or group to assistive technology, also before it has a name. */
  function placeLabel(place: OwnProjectRow | OwnGroupRow): string {
    return place.name.trim() || t("groupKey" in place ? "projects.navigator.projectNamePlaceholder" : "projects.navigator.groupName");
  }

  function addGroup(projectKey: string | null = null): void {
    pictureOpen = false;
    list.addGroup(projectKey);
  }

  /** Why the picture could not be changed, once neither its panel nor its sheet is in the way. */
  function pictureMessage(key: string): string | null {
    return !pictureOpen && pictureKey === key ? pictureError : null;
  }

  /** Why a name is missing, once the person tries to move on, since they can fill the list in any order. */
  function missingNameMessage(row: OwnProjectRow | OwnGroupRow): string | null {
    const problem = list.attempted ? list.problem(row.key) : null;
    if (problem === "groupUnnamed") return t("projects.navigator.groupNameRequired");
    return problem === "projectUnnamed" ? t("projects.settings.nameRequired") : null;
  }

  /** Why a repeated name cannot be used, shown as it is typed because the host does not let the person move on with it. */
  function takenNameMessage(row: OwnProjectRow | OwnGroupRow): string | null {
    if (list.problem(row.key) !== "nameTaken") return null;
    return t("groupKey" in row && row.groupKey !== null
      ? "projects.navigator.projectNameTaken"
      : "projects.navigator.ungroupedProjectNameTaken");
  }

  function handleProjectKeydown(event: KeyboardEvent, row: OwnProjectRow): void {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      if (!list.focusNext(row.key)) onContinue();
    } else if (event.key === "Backspace" && row.name === "" && list.focusPrevious(row.key)) {
      event.preventDefault();
    }
  }

  function handleGroupKeydown(event: KeyboardEvent, group: OwnGroupRow): void {
    if (event.key !== "Enter" || event.isComposing) return;
    event.preventDefault();
    list.focusFirstProject(group.key);
  }

  function handlePaste(event: ClipboardEvent, row: OwnProjectRow): void {
    const lines = (event.clipboardData?.getData("text/plain") ?? "").split(/\r?\n/u).map((line) => line.trim()).filter(Boolean);
    if (lines.length < 2 || row.name.trim()) return;
    event.preventDefault();
    list.pasteNames(row.key, lines);
  }
</script>

{#snippet pictureButton(place: OwnProjectRow | OwnGroupRow)}
  <button
    type="button"
    class={cn(LAYOUT.picture, "group outline-none")}
    data-own-project-picture={place.key}
    data-app-tooltip-disabled="true"
    aria-label={t("projects.picture.edit", placeLabel(place))}
    aria-haspopup="dialog"
    aria-expanded={openedPlace?.key === place.key}
    onclick={() => togglePicture(place.key)}
  >
    <span class="relative flex rounded-[22%] ring-offset-2 ring-offset-background group-focus-visible:ring-2 group-focus-visible:ring-ring">
      <OwnPlaceAvatar {place} size={LAYOUT.avatarSize} />
      <span
        class={cn(
          "absolute -right-1 -bottom-1 grid place-items-center rounded-full border border-border bg-card text-foreground transition-colors group-hover:bg-accent group-active:bg-accent",
          LAYOUT.badge,
          openedPlace?.key === place.key && "bg-accent",
        )}
        aria-hidden="true"
      >
        {#if picture.picking && pictureKey === place.key}
          <LoaderCircle size={LAYOUT.badgeIconSize + 1} strokeWidth={2} class="animate-spin motion-reduce:animate-none" />
        {:else}
          <Pencil size={LAYOUT.badgeIconSize} strokeWidth={2} />
        {/if}
      </span>
    </span>
  </button>
{/snippet}

{#snippet removeButton(label: string, onRemove: () => void)}
  <button
    type="button"
    class={cn(
      "grid shrink-0 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground active:bg-accent",
      LAYOUT.remove,
    )}
    aria-label={label}
    onclick={onRemove}
  >
    <X size={touch ? 18 : 16} strokeWidth={1.75} aria-hidden="true" />
  </button>
{/snippet}

{#snippet problemText(key: string, message: string | null)}
  {#if message}
    <p id="{fieldId}-{key}" role="alert" class={cn("text-sm text-destructive", LAYOUT.problem)}>{message}</p>
  {/if}
{/snippet}

<!-- The mark follows the name inside its field: an unseen copy of the name holds its place, and a long name ends before it. -->
{#snippet nameMark(row: OwnProjectRow | OwnGroupRow, message: string | null, nameClass = "")}
  {#if message}
    <div class="pointer-events-none absolute inset-0 flex items-center text-base">
      <span class={cn("invisible min-w-0 overflow-hidden whitespace-pre", nameClass)}>{row.name}</span>
      <OwnNameMark id="{fieldId}-{row.key}" {message} />
    </div>
  {/if}
{/snippet}

{#snippet projectRow(row: OwnProjectRow, placeholderIndex: number)}
  {@const blank = list.isBlank(row)}
  {@const missing = missingNameMessage(row)}
  {@const taken = takenNameMessage(row)}
  <li class={cn("min-w-0", LAYOUT.row)}>
    <div class="flex min-w-0 items-center">
      {#if blank}
        <label for="{fieldId}-{row.key}-name" class={cn(LAYOUT.picture, "cursor-text")}>
          {#if touch || row.pictureEdited}
            <OwnPlaceAvatar place={row} size={LAYOUT.avatarSize} outlined={!row.pictureEdited} />
          {:else}
            <Plus size={16} strokeWidth={1.75} class="text-muted-foreground" aria-hidden="true" />
          {/if}
        </label>
      {:else}
        {@render pictureButton(row)}
      {/if}
      <div class="relative flex min-w-0 flex-1">
        <input
          id="{fieldId}-{row.key}-name"
          bind:value={() => row.name, (name) => list.setProjectName(row.key, name)}
          data-own-project-field={row.key}
          class={cn("field-bare text-base text-ellipsis text-foreground", LAYOUT.field, taken && LAYOUT.markedField)}
          placeholder={t(PROJECT_PLACEHOLDERS[placeholderIndex % PROJECT_PLACEHOLDERS.length])}
          aria-label={t("projects.navigator.projectNamePlaceholder")}
          aria-invalid={missing || taken ? "true" : undefined}
          aria-describedby={missing || taken ? `${fieldId}-${row.key}` : undefined}
          autocomplete="off"
          autocapitalize="sentences"
          spellcheck="false"
          enterkeyhint="next"
          onblur={() => list.settleProject(row.key)}
          onpointerdown={moveTextInputCaretToPointer}
          onkeydown={(event) => handleProjectKeydown(event, row)}
          onpaste={(event) => handlePaste(event, row)}
        />
        {@render nameMark(row, taken)}
      </div>
      {#if list.canRemoveProject(row)}
        {@render removeButton(t("vaultSetup.ownProjects.removeProject", row.name.trim()), () => list.removeProject(row.key))}
      {/if}
    </div>
    {@render problemText(row.key, missing)}
    {@render problemText(`${row.key}-picture`, pictureMessage(row.key))}
  </li>
{/snippet}

{#snippet groupHeader(group: OwnGroupRow, index: number)}
  {@const missing = missingNameMessage(group)}
  {@const taken = takenNameMessage(group)}
  <div class={cn("min-w-0", LAYOUT.groupRow)}>
    <div class="flex min-w-0 items-center">
      {@render pictureButton(group)}
      <div class="relative flex min-w-0 flex-1">
        <input
          bind:value={() => group.name, (name) => list.setGroupName(group.key, name)}
          data-own-project-field={group.key}
          class={cn("field-bare text-base font-semibold text-ellipsis text-foreground", LAYOUT.field, taken && LAYOUT.markedField)}
          placeholder={t(GROUP_PLACEHOLDERS[index % GROUP_PLACEHOLDERS.length])}
          aria-label={t("projects.navigator.groupName")}
          aria-invalid={missing || taken ? "true" : undefined}
          aria-describedby={missing || taken ? `${fieldId}-${group.key}` : undefined}
          autocomplete="off"
          autocapitalize="sentences"
          spellcheck="false"
          enterkeyhint="next"
          onblur={() => list.settleGroup(group.key)}
          onpointerdown={moveTextInputCaretToPointer}
          onkeydown={(event) => handleGroupKeydown(event, group)}
        />
        {@render nameMark(group, taken, "font-semibold")}
      </div>
      {#if list.canRemoveGroup(group)}
        {@render removeButton(t("vaultSetup.ownProjects.removeGroup", group.name.trim()), () => list.removeGroup(group.key))}
      {/if}
    </div>
    {@render problemText(group.key, missing)}
    {@render problemText(`${group.key}-picture`, pictureMessage(group.key))}
  </div>
{/snippet}

<section bind:this={root} class="relative flex h-full flex-col">
  <div bind:this={scroller} use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div
      class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-6 pb-4 @min-[860px]:gap-10 @min-[860px]:pb-6")}
      inert={list.saving}
    >
      <WelcomeStepHeader headline={t("vaultSetup.ownProjects.headline")} />

      <div class={cn("flex min-w-0 flex-col", LAYOUT.list)}>
        <ul class={LAYOUT.section} aria-label={t("vaultSetup.ownProjects.ungrouped")}>
          {#each list.rowsOf(null) as row, index (row.key)}
            {@render projectRow(row, index)}
          {/each}
        </ul>

        {#each list.groups as group, groupIndex (group.key)}
          <div role="group" aria-label={placeLabel(group)} class={cn(LAYOUT.section, LAYOUT.groupSection)}>
            {@render groupHeader(group, groupIndex)}
            <ul class={LAYOUT.groupRows}>
              {#each list.rowsOf(group.key) as row, index (row.key)}
                {@render projectRow(row, GROUPED_PLACEHOLDER_START + groupIndex + index)}
              {/each}
            </ul>
          </div>
        {/each}

        {#if touch}
          <button type="button" class={cn(ONBOARDING_SECONDARY_BUTTON_CLASS, "w-full")} onclick={() => addGroup()}>
            <FolderPlus size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
            {t("vaultSetup.ownProjects.createGroup")}
          </button>
        {:else}
          <!-- A new button for each group, since the pressed one moves away from the pointer and its hover color would linger. -->
          {#key list.groups.length}
            <button
              type="button"
              class={cn(
                "flex min-h-11 min-w-0 items-center gap-3 text-left text-base text-muted-foreground transition-colors hover:text-foreground",
                LAYOUT.groupSection,
              )}
              onclick={() => addGroup()}
            >
              <span class="grid w-8 shrink-0 place-items-center" aria-hidden="true"><FolderPlus size={16} strokeWidth={1.75} /></span>
              {t("vaultSetup.ownProjects.createGroup")}
            </button>
          {/key}
        {/if}

        {#if loadFailed}
          <Notice class={LAYOUT.groupSection} message={t("projects.loadFailed")} onRetry={load} />
        {:else if list.saveFailed}
          <Notice class={LAYOUT.groupSection} message={t("vaultSetup.ownProjects.saveFailed")} />
        {/if}
      </div>
    </div>
  </div>
</section>

{#if openedPlace && touch}
  {@const place = openedPlace}
  <BottomSheet
    label={placeLabel(place)}
    root={root?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    onClose={() => (pictureOpen = false)}
  >
    <div class="flex min-h-0 flex-col gap-5 overflow-y-auto px-5 pt-3 pb-6">
      <OwnPlaceFields
        editor={list}
        {place}
        busy={picture.picking}
        onUpload={() => void picture.choose(pictureTarget(place.key))}
        onAdjust={() => picture.adjust(pictureTarget(place.key))}
        onNewGroup={() => addGroup(place.key)}
      />
      {#if pictureError}
        <Notice message={pictureError} />
      {/if}
    </div>
  </BottomSheet>
{:else if openedPlace}
  {@const place = openedPlace}
  {#key place.key}
    {@const anchor = pictureElement()}
    {#if anchor}
      <OwnPlacePanel
        editor={list}
        {place}
        {anchor}
        label={t("projects.picture.edit", placeLabel(place))}
        busy={picture.picking}
        onUpload={() => void picture.choose(pictureTarget(place.key))}
        onAdjust={() => picture.adjust(pictureTarget(place.key))}
        onNewGroup={() => addGroup(place.key)}
        onMoved={showMovedProject}
        onClose={() => (pictureOpen = false)}
      />
    {/if}
  {/key}
{/if}

{#if picture.cropEditor}
  {@const crop = picture.cropEditor}
  {#key crop.path}
    <PictureCropDialog
      imagePath={crop.path}
      loadImageUrl={projectIconAssetUrl}
      initialCrop={crop.crop}
      onApply={picture.applyCrop}
      onCancel={picture.cancelCrop}
    />
  {/key}
{/if}
