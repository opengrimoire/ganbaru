<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import PairingModal from "./PairingModal.svelte";

  /**
   * A modal with the code an enrolling device waits on while the coordinator user compares it. The answer comes from
   * the other device, so it closes on its own once the join ends.
   */
  let { code }: { code: string } = $props();

  const { t } = getLocalization();
</script>

<PairingModal labelledBy="enrollment-waiting-title">
  <h2 id="enrollment-waiting-title" class="text-base font-semibold text-foreground">{t("syncDevices.enrollmentWaitingTitle")}</h2>
  <div class="space-y-1">
    <p class="text-[0.8rem] text-muted-foreground">{t("syncDevices.enrollmentCode")}</p>
    <p class="font-mono text-2xl font-semibold tracking-wider text-foreground" dir="ltr">{code}</p>
  </div>
  <LoaderCircle size={18} strokeWidth={1.8} class="animate-spin text-muted-foreground" aria-hidden="true" />
</PairingModal>
