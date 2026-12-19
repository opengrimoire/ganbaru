import type { MobileBackStack } from "./mobile-back-stack-contracts";

const noop = (): void => undefined;

const desktopMobileBackStack: MobileBackStack = {
  get hasActiveLayer(): boolean {
    return false;
  },

  activate(): () => void {
    return noop;
  },

  consume(): boolean {
    return false;
  },
};

/** Return the allocation-free Android Back adapter used by desktop and iOS builds; it ignores whether the caller is shown. */
export function getMobileBackStack(_shown?: () => boolean): MobileBackStack {
  return desktopMobileBackStack;
}
