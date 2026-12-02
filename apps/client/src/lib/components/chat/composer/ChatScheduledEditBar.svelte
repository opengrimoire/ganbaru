<script lang="ts">
  import Pencil from "@lucide/svelte/icons/pencil";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  const { t } = getLocalization();

  let {
    label = t("chat.organization.editingScheduledMessage"),
    discardDisabled = false,
    saveDisabled = false,
    onDiscard,
    onSave,
  }: {
    /** What the bar says is being edited. */
    label?: string;
    /** Turns off discarding while the edit is being saved. */
    discardDisabled?: boolean;
    /** Turns off saving while the edit cannot be saved, as when the message is empty. */
    saveDisabled?: boolean;
    onDiscard: () => void;
    onSave: () => void;
  } = $props();
</script>

<div class="scheduled-edit-bar" data-scheduled-edit>
  <Pencil size={13} />
  <span>{label}</span>
  <button type="button" data-scheduled-edit-action="discard" disabled={discardDisabled} onclick={onDiscard}>{t("chat.organization.discardScheduledMessageEdit")}</button>
  <button type="button" data-scheduled-edit-action="save" disabled={saveDisabled} onclick={onSave}>{t("chat.composer.pendingInputs.save")}</button>
</div>

<style>
  .scheduled-edit-bar { display:flex; min-height:2rem; align-items:center; gap:0.45rem; margin:0 0.35rem 0.35rem; border-radius:0.55rem; background:color-mix(in srgb,var(--accent) 58%,var(--cal-bg)); padding:0.25rem 0.35rem 0.25rem 0.55rem; color:var(--muted-foreground); }
  .scheduled-edit-bar > span { min-width:0; flex:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-size:calc(0.7rem * var(--type-scale)); }
  .scheduled-edit-bar button { min-height:1.75rem; border-radius:0.4rem; padding:0.2rem 0.45rem; font-size:calc(0.68rem * var(--type-scale)); font-weight:500; }
</style>
