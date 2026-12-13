<script lang="ts">
  import { onMount, tick } from "svelte";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import Pencil from "@lucide/svelte/icons/pencil";
  import X from "@lucide/svelte/icons/x";
  import { deleteProjectIconAssetsIfUnreferenced, projectIconAssetUrl } from "$lib/api/project-icons";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import PictureCropDialog from "$lib/components/ui/PictureCropDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { createProjectPictureEditor, type ProjectPictureTarget } from "$lib/projects/picture-editor.svelte";
  import { getProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { moveTextInputCaretToPointer } from "$lib/utils/text-input-caret";
  import { createOwnProjectsEditor, type OwnGroupRow, type OwnProjectRow, type OwnProjectsEditor } from "$lib/vault/own-projects-editor.svelte";
  import {
    ONBOARDING_SECONDARY_BUTTON_CLASS,
    WELCOME_COLUMN_CLASS,
    WELCOME_TOP_PADDING_CLASS,
  } from "$lib/vault/welcome-layout";
  import OwnPlaceAvatar from "./own-projects/OwnPlaceAvatar.svelte";
  import OwnPlaceFields from "./own-projects/OwnPlaceFields.svelte";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen where the person adds the projects they work on and, if they want, groups them. It is a list to
   * type into, where each project shows its picture as it is written: Enter goes to the next name, and Enter on the empty
   * last one moves on. The picture and group of the selected project are edited beside the list, or in a sheet its
   * picture opens where there is no room. Nothing is required, so an empty list simply creates nothing. The host keeps
   * `editor` while the screens change and saves it when the person moves on.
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
  const AVATAR_SIZE = 40;
  /** Width in CSS pixels from which the selected project is edited beside the list; matches `@min-[760px]`. */
  const PANE_MIN_WIDTH = 760;
  const LIST_CLASS = "flex min-w-0 flex-col divide-y divide-border overflow-hidden rounded-xl border border-border";
  const PICTURE_CLASS = "grid size-14 shrink-0 place-items-center";

  const list = editor ?? createOwnProjectsEditor(getProjects(), deletePicture);
  let root = $state<HTMLElement | null>(null);
  let uploadButton = $state<HTMLButtonElement | null>(null);
  let width = $state(0);
  /** The field being typed in, whose name is not judged until the person leaves it or moves on. */
  let activeKey = $state<string | null>(null);
  let selectedKey = $state<string | null>(null);
  let sheetOpen = $state(false);
  let loadFailed = $state(false);
  let pictureError = $state<string | null>(null);

  const wide = $derived(width >= PANE_MIN_WIDTH);
  /** The project or group being edited; until one is picked, the first there is, or the empty row to type into. */
  const selected = $derived.by((): OwnProjectRow | OwnGroupRow => {
    const picked = selectedKey === null ? undefined : list.projectRow(selectedKey) ?? list.groupRow(selectedKey);
    const ungrouped = list.rowsOf(null);
    return picked ?? ungrouped.find((row) => !list.isBlank(row)) ?? list.groups[0] ?? ungrouped[0];
  });

  const picture = createProjectPictureEditor({
    discard: list.discardImage,
    onError: (message) => (pictureError = message),
    onCropOpened: () => (sheetOpen = false),
    onCropClosed: () => focusPicture(),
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
    if (!touch) focusField(list.rowsOf(null).at(-1)?.key ?? null);
  });

  function focusField(key: string | null): void {
    if (key === null) return;
    root?.querySelector<HTMLInputElement>(`input[data-own-project-field="${key}"]`)?.focus();
  }

  /** Returns focus to what opened the crop dialog. */
  function focusPicture(): void {
    const opener = wide ? uploadButton : root?.querySelector<HTMLButtonElement>(`button[data-own-project-picture="${selected.key}"]`);
    opener?.focus({ preventScroll: true });
  }

  $effect(() => {
    const key = list.focusKey;
    if (key === null) return;
    list.clearFocus();
    void tick().then(() => focusField(key));
  });

  function openPlace(key: string): void {
    selectedKey = key;
    pictureError = null;
    sheetOpen = !wide;
  }

  /** Names a project or group to assistive technology, also before it has a name. */
  function placeLabel(place: OwnProjectRow | OwnGroupRow): string {
    return place.name.trim() || t("groupKey" in place ? "projects.navigator.projectNamePlaceholder" : "projects.navigator.groupName");
  }

  function addGroup(projectKey: string | null = null): void {
    sheetOpen = false;
    list.addGroup(projectKey);
  }

  function problemMessage(row: OwnProjectRow | OwnGroupRow): string | null {
    const problem = list.problem(row.key);
    if (problem === null || (activeKey === row.key && !list.attempted)) return null;
    if (problem === "groupUnnamed") return t("projects.navigator.groupNameRequired");
    if (problem === "projectUnnamed") return t("projects.settings.nameRequired");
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
    selectedKey = row.key;
  }
</script>

{#snippet pictureButton(place: OwnProjectRow | OwnGroupRow)}
  <button
    type="button"
    class={cn(PICTURE_CLASS, "group outline-none")}
    data-own-project-picture={place.key}
    data-app-tooltip-disabled="true"
    aria-label={t("projects.picture.edit", placeLabel(place))}
    aria-haspopup={wide ? undefined : "dialog"}
    aria-pressed={wide ? selected.key === place.key : undefined}
    onclick={() => openPlace(place.key)}
  >
    <span
      class={cn(
        "relative flex rounded-[22%] ring-offset-2 ring-offset-background group-focus-visible:ring-2 group-focus-visible:ring-ring",
        wide && selected.key === place.key && "ring-2 ring-foreground",
      )}
    >
      <OwnPlaceAvatar {place} size={AVATAR_SIZE} />
      {#if !wide}
        <span
          class="absolute -right-1 -bottom-1 grid size-5 place-items-center rounded-full border border-border bg-card text-foreground transition-colors group-hover:bg-accent group-active:bg-accent"
          aria-hidden="true"
        >
          <Pencil size={10} strokeWidth={2} />
        </span>
      {/if}
    </span>
  </button>
{/snippet}

{#snippet removeButton(label: string, onRemove: () => void)}
  <button
    type="button"
    class="mr-1.5 grid size-11 shrink-0 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground active:bg-accent"
    aria-label={label}
    onclick={onRemove}
  >
    <X size={18} strokeWidth={1.75} aria-hidden="true" />
  </button>
{/snippet}

{#snippet problemText(key: string, message: string | null)}
  {#if message}
    <p id="{fieldId}-{key}" role="alert" class="pr-3 pb-3 pl-14 text-sm text-destructive">{message}</p>
  {/if}
{/snippet}

{#snippet projectRow(row: OwnProjectRow)}
  {@const blank = list.isBlank(row)}
  {@const message = problemMessage(row)}
  <li class="min-w-0">
    <div class="flex min-w-0 items-center">
      {#if blank}
        <label for="{fieldId}-{row.key}-name" class={cn(PICTURE_CLASS, "cursor-text")}>
          <OwnPlaceAvatar place={row} size={AVATAR_SIZE} outlined={!row.pictureEdited} />
        </label>
      {:else}
        {@render pictureButton(row)}
      {/if}
      <input
        id="{fieldId}-{row.key}-name"
        bind:value={() => row.name, (name) => {
          list.setProjectName(row.key, name);
          if (!list.isBlank(row)) selectedKey = row.key;
        }}
        data-own-project-field={row.key}
        class="field-bare min-h-14 pr-3 text-base text-foreground"
        placeholder={t("vaultSetup.ownProjects.addProject")}
        aria-label={t("projects.navigator.projectNamePlaceholder")}
        aria-invalid={message ? "true" : undefined}
        aria-describedby={message ? `${fieldId}-${row.key}` : undefined}
        autocomplete="off"
        autocapitalize="sentences"
        spellcheck="false"
        enterkeyhint="next"
        onfocus={() => {
          activeKey = row.key;
          // Moving on to the empty row leaves the project just written at hand, to pick its picture or group.
          if (!list.isBlank(row)) selectedKey = row.key;
        }}
        onblur={() => {
          activeKey = null;
          list.settleProject(row.key);
        }}
        onpointerdown={moveTextInputCaretToPointer}
        onkeydown={(event) => handleProjectKeydown(event, row)}
        onpaste={(event) => handlePaste(event, row)}
      />
      {#if list.canRemoveProject(row)}
        {@render removeButton(t("vaultSetup.ownProjects.removeProject", row.name.trim()), () => list.removeProject(row.key))}
      {/if}
    </div>
    {@render problemText(row.key, message)}
  </li>
{/snippet}

{#snippet groupHeader(group: OwnGroupRow)}
  {@const message = problemMessage(group)}
  <div class="min-w-0 bg-accent/50">
    <div class="flex min-w-0 items-center">
      {@render pictureButton(group)}
      <input
        bind:value={() => group.name, (name) => list.setGroupName(group.key, name)}
        data-own-project-field={group.key}
        class="field-bare min-h-14 pr-3 text-base font-semibold text-foreground"
        placeholder={t("projects.navigator.groupNamePlaceholder")}
        aria-label={t("projects.navigator.groupName")}
        aria-invalid={message ? "true" : undefined}
        aria-describedby={message ? `${fieldId}-${group.key}` : undefined}
        autocomplete="off"
        autocapitalize="sentences"
        spellcheck="false"
        enterkeyhint="next"
        onfocus={() => {
          activeKey = group.key;
          selectedKey = group.key;
        }}
        onblur={() => {
          activeKey = null;
          list.settleGroup(group.key);
        }}
        onpointerdown={moveTextInputCaretToPointer}
        onkeydown={(event) => handleGroupKeydown(event, group)}
      />
      {#if list.canRemoveGroup(group)}
        {@render removeButton(t("vaultSetup.ownProjects.removeGroup", group.name.trim()), () => list.removeGroup(group.key))}
      {/if}
    </div>
    {@render problemText(group.key, message)}
  </div>
{/snippet}

{#snippet placeFields()}
  <OwnPlaceFields
    editor={list}
    place={selected}
    busy={picture.picking}
    bind:uploadButton
    onUpload={() => void picture.choose(pictureTarget(selected.key))}
    onAdjust={() => picture.adjust(pictureTarget(selected.key))}
    onNewGroup={() => addGroup(selected.key)}
  />
  {#if pictureError}
    <Notice message={pictureError} />
  {/if}
{/snippet}

<section bind:this={root} bind:clientWidth={width} class="relative flex h-full flex-col">
  <div use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div
      class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-6 pb-4 @min-[860px]:gap-10 @min-[860px]:pb-6")}
      inert={list.saving}
    >
      <WelcomeStepHeader headline={t("vaultSetup.ownProjects.headline")} />

      <div class="grid items-start gap-12 @min-[760px]:grid-cols-2">
        <div class="flex min-w-0 flex-col gap-4">
          <ul class={LIST_CLASS} aria-label={t("vaultSetup.ownProjects.ungrouped")}>
            {#each list.rowsOf(null) as row (row.key)}
              {@render projectRow(row)}
            {/each}
          </ul>

          {#each list.groups as group (group.key)}
            <div role="group" aria-label={placeLabel(group)} class={LIST_CLASS}>
              {@render groupHeader(group)}
              <ul class="flex min-w-0 flex-col divide-y divide-border">
                {#each list.rowsOf(group.key) as row (row.key)}
                  {@render projectRow(row)}
                {/each}
              </ul>
            </div>
          {/each}

          <button type="button" class={cn(ONBOARDING_SECONDARY_BUTTON_CLASS, "w-full")} onclick={() => addGroup()}>
            <FolderPlus size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
            {t("vaultSetup.ownProjects.newGroup")}
          </button>

          {#if loadFailed}
            <Notice message={t("projects.loadFailed")} onRetry={load} />
          {:else if list.saveFailed}
            <Notice message={t("vaultSetup.ownProjects.saveFailed")} />
          {/if}
        </div>

        {#if wide}
          <div role="group" aria-label={placeLabel(selected)} class="sticky top-6 flex min-w-0 flex-col gap-5">
            {@render placeFields()}
          </div>
        {/if}
      </div>
    </div>
  </div>
</section>

{#if sheetOpen && !wide}
  <BottomSheet
    label={placeLabel(selected)}
    root={root?.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    onClose={() => (sheetOpen = false)}
  >
    <div class="flex min-h-0 flex-col gap-5 overflow-y-auto px-5 pt-3 pb-6">
      {@render placeFields()}
    </div>
  </BottomSheet>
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
