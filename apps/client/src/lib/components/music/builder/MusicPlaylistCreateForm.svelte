<!--
  @component
  Inline form that creates a playlist from a name and an optional icon. Playback and repeat start at the library
  defaults; people change them later where they play the playlist.
-->
<script lang="ts">
  import ListPlus from "@lucide/svelte/icons/list-plus";
  import { onMount } from "svelte";
  import IconPicker from "$lib/components/icon-picker/IconPicker.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import MusicPlaylistIcon from "./MusicPlaylistIcon.svelte";

  let {
    name = $bindable(""),
    icon = $bindable("lucide:list-music"),
    busy = false,
    error = null,
    onSubmit,
    onCancel,
    class: className = "",
  }: {
    name?: string;
    icon?: string;
    busy?: boolean;
    error?: string | null;
    onSubmit: () => void;
    onCancel: () => void;
    class?: string;
  } = $props();

  const { t } = getLocalization();
  let nameInput = $state<HTMLInputElement | null>(null);

  onMount(() => nameInput?.focus());

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    onCancel();
  }
</script>

<form class={className} onsubmit={(event) => { event.preventDefault(); onSubmit(); }} data-music-playlist-create-form>
  <div class="flex items-center gap-2">
    <IconPicker value={icon} onChange={(value) => icon = value} ariaLabel={t("music.builder.selectPlaylistIcon")} showUpload={false}>
      {#snippet trigger({ open, toggle, panelId })}
        <button
          type="button"
          class={`grid size-(--control-height) shrink-0 place-items-center rounded-md bg-secondary text-foreground transition-colors hover:bg-accent ${open ? "bg-accent" : ""}`}
          aria-label={t("music.builder.selectPlaylistIcon")}
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-controls={panelId}
          title={t("music.builder.selectPlaylistIcon")}
          onclick={toggle}
        >
          <MusicPlaylistIcon {icon} size={16} strokeWidth={1.6} />
        </button>
      {/snippet}
    </IconPicker>
    <input bind:this={nameInput} bind:value={name} onkeydown={handleKeydown} aria-label={t("music.builder.inlinePlaylistName")} class="field min-w-0 flex-1 px-2.5 text-sm" placeholder={t("music.builder.inlinePlaylistName")} />
  </div>
  {#if error}<Notice class="mt-1.5 text-xs" message={error} />{/if}
  <div class="mt-2 flex justify-end gap-2">
    <button type="button" onclick={onCancel} class="h-(--control-height) rounded-md bg-secondary px-2.5 text-xs font-medium">{t("music.builder.cancel")}</button>
    <button type="submit" disabled={!name.trim() || busy} class="inline-flex h-(--control-height) items-center gap-1.5 rounded-md bg-primary px-2.5 text-xs font-medium text-primary-foreground disabled:opacity-40"><ListPlus size={14} />{t("music.builder.createPlaylist")}</button>
  </div>
</form>
