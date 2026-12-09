<script lang="ts">
  import type { Snippet } from "svelte";
  import Search from "@lucide/svelte/icons/search";

  /**
   * Search field at the top of every builder side panel. It uses a plain text input so WebKit does not draw its native
   * search styling, and Escape clears it. The input keeps the height of the action buttons so every panel's field matches. `actions` renders trailing buttons inside the field.
   */
  let { value, label, onInput, actions, inputAttributes = {} }: {
    value: string;
    label: string;
    onInput: (value: string) => void;
    actions?: Snippet;
    inputAttributes?: Record<`data-${string}`, string>;
  } = $props();

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !value) return;
    event.preventDefault();
    onInput("");
  }
</script>

<div class="shrink-0 p-2">
  <div class="field flex items-center gap-2 px-2.5">
    <Search size={13} class="shrink-0 text-muted-foreground" />
    <input
      {...inputAttributes}
      {value}
      oninput={(event) => onInput(event.currentTarget.value)}
      onkeydown={handleKeydown}
      type="text"
      inputmode="search"
      enterkeyhint="search"
      autocomplete="off"
      aria-label={label}
      placeholder={label}
      class="field-bare min-h-6 text-[0.7rem]"
    />
    {@render actions?.()}
  </div>
</div>
