<script lang="ts">
  import { onMount, tick } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import Folder from "@lucide/svelte/icons/folder";
  import FolderPlus from "@lucide/svelte/icons/folder-plus";
  import X from "@lucide/svelte/icons/x";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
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
  import OwnProjectMenu from "./own-projects/OwnProjectMenu.svelte";
  import WelcomeStepHeader from "./WelcomeStepHeader.svelte";

  /**
   * The welcome screen where the person names the projects they work on and, if they want, groups them. It is a list to
   * type into: Enter goes to the next name, and Enter on the empty last one moves on. Nothing is required, so an empty
   * list simply creates nothing. The host keeps `editor` while the screens change and saves it when the person moves on.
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
  const AVATAR_SIZE = 32;
  const ICON_BUTTON_CLASS =
    "grid size-11 shrink-0 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground active:bg-accent";

  const list = editor ?? createOwnProjectsEditor(getProjects());
  let root = $state<HTMLElement | null>(null);
  /** The field being typed in, whose name is not judged until the person leaves it or moves on. */
  let activeKey = $state<string | null>(null);
  let loadFailed = $state(false);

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

  $effect(() => {
    const key = list.focusKey;
    if (key === null) return;
    list.clearFocus();
    void tick().then(() => focusField(key));
  });

  function problemMessage(row: OwnProjectRow | OwnGroupRow): string | null {
    const problem = list.problem(row.key);
    if (problem === null || (activeKey === row.key && !list.attempted)) return null;
    if (problem === "groupUnnamed") return t("projects.navigator.groupNameRequired");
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

{#snippet emptyPicture(Icon: typeof Plus)}
  <span class="grid size-8 shrink-0 place-items-center rounded-[22%] border border-dashed border-border text-muted-foreground" aria-hidden="true">
    <Icon size={14} strokeWidth={1.75} />
  </span>
{/snippet}

{#snippet projectField(row: OwnProjectRow)}
  {@const blank = list.isBlank(row)}
  {@const message = problemMessage(row)}
  <li class="flex flex-col gap-1">
    <div class="flex min-w-0 items-center gap-2">
      {#if blank}
        {@render emptyPicture(Plus)}
      {:else}
        <ProjectAvatar place={row} size={AVATAR_SIZE} />
      {/if}
      <input
        bind:value={() => row.name, (name) => list.setProjectName(row.key, name)}
        data-own-project-field={row.key}
        class="field min-h-11 min-w-0 flex-1 px-3 text-base text-foreground"
        placeholder={t("vaultSetup.ownProjects.addProject")}
        aria-label={t("projects.navigator.projectNamePlaceholder")}
        aria-invalid={message ? "true" : undefined}
        aria-describedby={message ? `${fieldId}-${row.key}` : undefined}
        autocomplete="off"
        autocapitalize="sentences"
        spellcheck="false"
        enterkeyhint="next"
        onfocus={() => (activeKey = row.key)}
        onblur={() => {
          activeKey = null;
          list.settleProject(row.key);
        }}
        onpointerdown={moveTextInputCaretToPointer}
        onkeydown={(event) => handleProjectKeydown(event, row)}
        onpaste={(event) => handlePaste(event, row)}
      />
      <OwnProjectMenu editor={list} {row} class={cn(ICON_BUTTON_CLASS, blank && "invisible")} />
    </div>
    {#if message}
      <p id="{fieldId}-{row.key}" role="alert" class="pl-10 text-sm text-destructive">{message}</p>
    {/if}
  </li>
{/snippet}

<section bind:this={root} class="relative flex h-full flex-col">
  <div use:scrollEdgeFadeAction={{ edges: "bottom" }} class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto">
    <div
      class={cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-6 pb-4 @min-[860px]:gap-10 @min-[860px]:pb-6")}
      inert={list.saving}
    >
      <WelcomeStepHeader headline={t("vaultSetup.ownProjects.headline")} body={t("vaultSetup.ownProjects.body")} />

      <div class="grid items-start gap-x-12 gap-y-6 @min-[760px]:grid-cols-2">
        <ul class="flex min-w-0 flex-col gap-2" aria-label={t("vaultSetup.ownProjects.ungrouped")}>
          {#each list.rowsOf(null) as row (row.key)}
            {@render projectField(row)}
          {/each}
        </ul>

        {#each list.groups as group (group.key)}
          {@const message = problemMessage(group)}
          <div role="group" aria-label={group.name.trim() || t("projects.navigator.groupName")} class="flex min-w-0 flex-col gap-2">
            <div class="flex min-w-0 items-center gap-2">
              {#if group.name.trim()}
                <ProjectAvatar place={group} size={AVATAR_SIZE} />
              {:else}
                {@render emptyPicture(Folder)}
              {/if}
              <input
                bind:value={() => group.name, (name) => list.setGroupName(group.key, name)}
                data-own-project-field={group.key}
                class="field min-h-11 min-w-0 flex-1 px-3 text-base font-medium text-foreground"
                placeholder={t("projects.navigator.groupNamePlaceholder")}
                aria-label={t("projects.navigator.groupName")}
                aria-invalid={message ? "true" : undefined}
                aria-describedby={message ? `${fieldId}-${group.key}` : undefined}
                autocomplete="off"
                autocapitalize="sentences"
                spellcheck="false"
                enterkeyhint="next"
                onfocus={() => (activeKey = group.key)}
                onblur={() => {
                  activeKey = null;
                  list.settleGroup(group.key);
                }}
                onpointerdown={moveTextInputCaretToPointer}
                onkeydown={(event) => handleGroupKeydown(event, group)}
              />
              {#if list.canRemoveGroup(group)}
                <button
                  type="button"
                  class={ICON_BUTTON_CLASS}
                  aria-label={t("vaultSetup.ownProjects.removeGroup", group.name.trim())}
                  onclick={() => list.removeGroup(group.key)}
                >
                  <X size={18} strokeWidth={1.75} aria-hidden="true" />
                </button>
              {/if}
            </div>
            {#if message}
              <p id="{fieldId}-{group.key}" role="alert" class="pl-10 text-sm text-destructive">{message}</p>
            {/if}
            <ul class="flex min-w-0 flex-col gap-2 pl-6">
              {#each list.rowsOf(group.key) as row (row.key)}
                {@render projectField(row)}
              {/each}
            </ul>
          </div>
        {/each}
      </div>

      <button type="button" class={cn(ONBOARDING_SECONDARY_BUTTON_CLASS, "self-start")} onclick={() => list.addGroup()}>
        <FolderPlus size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
        {t("vaultSetup.ownProjects.newGroup")}
      </button>

      {#if loadFailed}
        <Notice message={t("projects.loadFailed")} onRetry={load} />
      {:else if list.saveFailed}
        <Notice message={t("vaultSetup.ownProjects.saveFailed")} />
      {/if}
    </div>
  </div>
</section>
