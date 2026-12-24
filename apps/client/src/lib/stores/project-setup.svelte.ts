/** Whether this window has the dialog that adds the person's first projects open. */
class ProjectSetupLauncher {
  isOpen = $state(false);

  /** Opens the dialog. */
  open(): void {
    this.isOpen = true;
  }

  /** Closes the dialog. */
  close(): void {
    this.isOpen = false;
  }
}

const launcher = new ProjectSetupLauncher();

/** The shared launcher of the first projects dialog of this window. */
export function getProjectSetupLauncher(): ProjectSetupLauncher {
  return launcher;
}
