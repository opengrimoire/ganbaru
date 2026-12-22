import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
import type { Translate } from "$lib/i18n/translator.svelte";

/**
 * Asks for the invitation server an invite or a code needs, before anything is shared.
 *
 * @param t The translator of the asking surface.
 * @param openInvitations Opens the setup in Contacts, called once the viewer agrees.
 */
export async function askForInvitationSetup(t: Translate, openInvitations: () => void): Promise<void> {
  const confirmed = await requestConfirmation({
    title: t("collaboration.share.setup.title"),
    message: t("collaboration.share.setup.message"),
    confirmLabel: t("collaboration.share.setup.confirm"),
  });
  if (confirmed) openInvitations();
}
