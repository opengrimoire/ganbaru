<script lang="ts">
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";

  /** Stands in for the list of a view's pages or channels while it loads, or shows why it did not. */
  let {
    frameStyle,
    failure,
    rootElement = $bindable(),
    onPointerEnter,
    onPointerLeave,
  }: {
    frameStyle: string;
    /** What failed and how to try again, or null while loading. */
    failure: { readonly message: string; readonly retry: () => void } | null;
    rootElement?: HTMLDivElement;
    onPointerEnter: () => void;
    onPointerLeave: (event: PointerEvent) => void;
  } = $props();
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={rootElement}
  class="surface-floating fixed z-81 flex flex-col overflow-hidden"
  style={`${frameStyle}; height: auto`}
  onpointerenter={onPointerEnter}
  onpointerleave={onPointerLeave}
>
  <div class="surface-floating-body min-h-0 overflow-y-auto">
    {#if failure}
      <Notice class="px-3 py-2" message={failure.message} onRetry={failure.retry} />
    {:else}
      <Loading layout="rows" rows={3} />
    {/if}
  </div>
</div>
