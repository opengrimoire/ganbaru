<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Plus from "@lucide/svelte/icons/plus";
  import Power from "@lucide/svelte/icons/power";
  import Trash2 from "@lucide/svelte/icons/trash";
  import UnavailableAction from "$lib/components/ui/UnavailableAction.svelte";
  import type { DistractionsStatisticsScope } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import DistractionsStatisticsButton from "./statistics/DistractionsStatisticsButton.svelte";

  interface DistractionsRuleListItem {
    id: string;
    label: string;
    enabled: boolean;
    /** Short detail beside the name, such as where an app runs. */
    detail?: string;
    locked?: boolean;
    stateLabel?: string;
  }

  const { t } = getLocalization();

  let {
    id,
    heading,
    description,
    placeholder,
    emptyText,
    items,
    onAdd,
    onOpenSelector,
    selectorUnavailable = null,
    selectorLabel = t("settings.distractions.shared.add"),
    onEnabledChange,
    onDelete,
    statisticsScope,
  }: {
    id: string;
    heading: string;
    description: string;
    placeholder: string;
    emptyText: string;
    items: readonly DistractionsRuleListItem[];
    /** Adds the typed text and resolves to the message that explains why it was not added, or `null` once it is. */
    onAdd?: (text: string) => Promise<string | null>;
    onOpenSelector?: () => void;
    /** Why the selector cannot open yet, or `null` when it can. */
    selectorUnavailable?: string | null;
    selectorLabel?: string;
    /** Turns a rule on or off; a list without it can only add and remove. */
    onEnabledChange?: (id: string, enabled: boolean) => void;
    onDelete: (id: string) => void;
    /** The part of the blocker that the rules belong to, when each rule offers its own statistics. The id of a rule names it there. */
    statisticsScope?: DistractionsStatisticsScope;
  } = $props();

  let draft = $state("");
  let error = $state("");
  let adding = $state(false);

  /** Text typed while the add runs stays in the field. */
  async function addItem(): Promise<void> {
    if (!onAdd || adding) return;
    const submitted = draft;
    adding = true;
    const problem = await onAdd(submitted);
    adding = false;
    if (problem === null && draft === submitted) draft = "";
    error = problem ?? "";
  }

  function submitAdd(event: SubmitEvent): void {
    event.preventDefault();
    void addItem();
  }
</script>

<div class="flex flex-col gap-2 px-1 py-1">
  <div class="min-w-0">
    <label for={id} class="text-[0.866667rem] text-foreground">{heading}</label>
    <div class="mt-0.5 text-[0.8rem] text-muted-foreground">
      {description}
    </div>
  </div>
  <div class="flex flex-col">
    {#if onOpenSelector && selectorUnavailable}
      <UnavailableAction
        reason={selectorUnavailable}
        class="flex h-10 min-w-0 items-center gap-1.5 border-b border-border/70 px-1 text-[0.8rem] font-medium text-muted-foreground"
      >
        <Plus size={13} strokeWidth={2.25} />
        <span>{selectorLabel}</span>
      </UnavailableAction>
    {:else if onOpenSelector}
      <button
        type="button"
        onclick={onOpenSelector}
        class="flex h-10 min-w-0 items-center gap-1.5 border-b border-border/70 px-1 text-[0.8rem] font-medium text-muted-foreground transition-colors hover:text-foreground"
      >
        <Plus size={13} strokeWidth={2.25} />
        <span>{selectorLabel}</span>
      </button>
    {:else}
      <form
        class="flex min-w-0 items-center gap-2 border-b border-border/70 py-1.5"
        onsubmit={submitAdd}
      >
        <input
          {id}
          bind:value={draft}
          oninput={() => {
            error = "";
          }}
          type="text"
          spellcheck="false"
          {placeholder}
          class="flex h-(--control-height) min-w-0 flex-1 items-center bg-transparent px-1 text-[0.8rem] leading-snug text-foreground outline-none placeholder:text-muted-foreground"
        />
        <button
          type="submit"
          disabled={!draft.trim() || adding}
          class="flex h-(--control-height) shrink-0 items-center justify-center gap-1.5 px-1 text-[0.8rem] font-medium text-muted-foreground transition-colors hover:text-foreground disabled:cursor-not-allowed disabled:opacity-40"
        >
          <Plus size={13} strokeWidth={2.25} />
          <span>{t("settings.distractions.shared.add")}</span>
        </button>
      </form>
    {/if}
    {#if error}
      <div class="px-1 pt-1.5 text-[0.8rem] text-destructive">{error}</div>
    {/if}
    <div class="flex flex-col">
      {#each items as item (item.id)}
        <div
          class="flex min-w-0 items-center gap-2 border-b border-border/70 py-1.5"
          role="group"
          aria-label={item.enabled
            ? item.label
            : t("settings.distractions.limits.disabledLabel", item.label)}
        >
          <span
            class={cn(
              "flex h-(--control-height) min-w-0 flex-1 items-center truncate px-1 text-[0.8rem] leading-snug text-foreground",
              !item.enabled && "opacity-50 line-through",
            )}
          >
            {item.label}
          </span>
          {#if item.detail}
            <span class="shrink-0 text-[0.8rem] text-muted-foreground">{item.detail}</span>
          {/if}
          {#if item.locked}
            <span class="flex h-(--control-height) w-32 shrink-0 items-center justify-center rounded-md border border-border bg-card px-2 text-[0.8rem] text-muted-foreground dark:bg-transparent">
              {item.stateLabel ?? t("settings.distractions.shared.locked")}
            </span>
          {:else}
            {#if onEnabledChange}
              <button
                type="button"
                onclick={() => onEnabledChange(item.id, !item.enabled)}
                aria-label={item.enabled
                  ? t("settings.distractions.shared.disable", item.label)
                  : t("settings.distractions.shared.enable", item.label)}
                data-app-tooltip-disabled="true"
                class="flex h-(--control-height) w-24 shrink-0 items-center justify-center gap-1.5 rounded-md border border-border bg-card px-2 text-[0.8rem] text-foreground hover:bg-accent dark:bg-transparent"
              >
                {#if item.enabled}
                  <Check size={13} strokeWidth={2.25} class="shrink-0" />
                  <span>{t("settings.distractions.shared.enabled")}</span>
                {:else}
                  <Power size={13} strokeWidth={2} class="shrink-0" />
                  <span>{t("settings.distractions.shared.disabled")}</span>
                {/if}
              </button>
            {/if}
            {#if statisticsScope}
              <DistractionsStatisticsButton scope={statisticsScope} target={{ key: item.id, label: item.label }} />
            {/if}
            <button
              type="button"
              onclick={() => onDelete(item.id)}
              aria-label={t("settings.distractions.shared.remove", item.label)}
              data-app-tooltip-disabled="true"
              class="flex size-(--control-height) shrink-0 items-center justify-center rounded-md border border-border bg-card text-foreground transition-colors hover:bg-accent dark:bg-transparent"
            >
              <Trash2 size={13} strokeWidth={2} />
            </button>
          {/if}
        </div>
      {:else}
        <div class="flex h-10 items-center border-b border-border/70 px-1 text-[0.8rem] text-muted-foreground">
          {emptyText}
        </div>
      {/each}
    </div>
  </div>
</div>
