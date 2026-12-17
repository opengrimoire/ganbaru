/**
 * Cross-component launcher for showing the notifications list from outside the title bar, such as from a system
 * notification that sums up several events. Each request carries its own token, so consuming an older request cannot
 * clear a newer one.
 */

/** A request to show the notifications list. */
export interface NotificationsOpenRequest {
  readonly token: symbol;
}

class NotificationsLauncherStore {
  request = $state<NotificationsOpenRequest | null>(null);

  /** Requests that the notifications list show, replacing any request not yet consumed. */
  open(): void {
    this.request = { token: Symbol("notifications open") };
  }

  /** Marks a request handled, unless a newer one replaced it. */
  consume(request: NotificationsOpenRequest): void {
    if (this.request?.token === request.token) this.request = null;
  }
}

const notificationsLauncher = new NotificationsLauncherStore();

/** Returns the shared notifications launcher. */
export function getNotificationsLauncher(): NotificationsLauncherStore {
  return notificationsLauncher;
}
