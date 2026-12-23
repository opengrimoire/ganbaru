import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
import { deliveryOffHost } from "./mailbox-setup";

/** Returns what opens the dialog that turns on the delivery of the vault's full copy, or null when none waits for it. */
export async function stoppedDelivery(): Promise<(() => void) | null> {
  const server = getInvitationServer();
  await server.refresh();
  return deliveryOffHost(server.setup) === null ? null : () => server.openDialog();
}
