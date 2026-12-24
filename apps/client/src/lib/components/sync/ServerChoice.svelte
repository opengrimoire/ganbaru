<script lang="ts" generics="Id extends string">
  import { SETTINGS_SECONDARY_BUTTON_CLASS } from "$lib/components/settings/action-buttons";
  import HelpMark from "$lib/components/ui/HelpMark.svelte";
  import StepsDialog from "$lib/components/ui/StepsDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  /**
   * One question about the server, answered with radio buttons in place. A button opens what sets the answers apart,
   * where each one can also be picked. The radio buttons are native, so the arrow keys work inside any modal.
   */
  let {
    question,
    help,
    options,
    value = $bindable(),
    disabled = false,
  }: {
    question: string;
    /** Explains a term of the question that may be new. */
    help?: string;
    options: readonly {
      id: Id;
      label: string;
      /** A short remark beside the label where the answers are compared, which has room for it. */
      remark?: string;
      /** What picking this answer means, one short line each. */
      points: readonly string[];
    }[];
    value: Id;
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const id = $props.id();
  let comparing = $state(false);

  function pick(next: Id): void {
    value = next;
    comparing = false;
  }
</script>

<div class="min-w-0 flex-1">
  <p class="text-sm leading-5 text-foreground"><span id={`${id}-question`}>{question}</span>{#if help}<HelpMark text={help} />{/if}</p>
  <div role="radiogroup" aria-labelledby={`${id}-question`} class="mt-1.5 flex flex-wrap gap-x-5">
    {#each options as option (option.id)}
      <label class={cn("flex min-h-7 items-center gap-2 text-sm text-foreground pointer-coarse:min-h-11", disabled ? "opacity-55" : "cursor-pointer")}>
        <input type="radio" name={id} value={option.id} bind:group={value} {disabled} class="size-4 shrink-0 accent-primary" />
        {option.label}
      </label>
    {/each}
  </div>
  <button
    type="button"
    class={cn(SETTINGS_SECONDARY_BUTTON_CLASS, "mt-1.5")}
    aria-haspopup="dialog"
    {disabled}
    onclick={() => { comparing = true; }}
  >{t("sync.serverSetup.compare")}</button>
</div>

{#if comparing}
  <StepsDialog title={question} layer="second" onClose={() => { comparing = false; }}>
    <div class="flex flex-col gap-2">
      {#each options as option (option.id)}
        <button
          type="button"
          class={cn(
            "rounded-lg border px-4 py-3 text-start transition-colors hover:bg-accent",
            option.id === value ? "border-primary" : "border-border",
          )}
          aria-pressed={option.id === value}
          onclick={() => pick(option.id)}
        >
          <span class="block text-sm font-medium text-foreground">
            {option.label}
            {#if option.remark}<span class="font-normal text-muted-foreground">{option.remark}</span>{/if}
          </span>
          {#each option.points as point (point)}
            <span class="mt-1.5 flex gap-2 text-[0.8rem] leading-5 text-muted-foreground">
              <span aria-hidden="true">•</span>
              <span class="min-w-0">{point}</span>
            </span>
          {/each}
        </button>
      {/each}
    </div>
  </StepsDialog>
{/if}
