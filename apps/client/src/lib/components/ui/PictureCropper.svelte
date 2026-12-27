<!--
  @component
  Opens the dialog that positions a picture inside its frame, which loads on its first use.
-->
<script lang="ts">
  import type { ComponentProps } from "svelte";
  import DeferredDialog from "$lib/components/ui/DeferredDialog.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type PictureCropDialog from "./PictureCropDialog.svelte";

  let props: ComponentProps<typeof PictureCropDialog> = $props();

  const { t } = getLocalization();
</script>

<DeferredDialog
  load={() => import("./PictureCropDialog.svelte")}
  dialogProps={props}
  label={t("settings.profileIdentity.cropTitle")}
  onClose={props.onCancel}
/>
