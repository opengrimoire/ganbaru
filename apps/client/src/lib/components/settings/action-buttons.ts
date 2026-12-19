/** Shared box of Settings action buttons that sit in rows beside fields and selects, without width or padding. */
const SETTINGS_ACTION_BOX_CLASS =
  "inline-flex h-(--control-height) shrink-0 items-center justify-center gap-1.5 rounded-md border border-border text-[0.8rem] font-medium transition-colors focus:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none disabled:opacity-55";

/** Shared look of text buttons that sit in Settings rows beside fields and selects. */
const SETTINGS_ACTION_BUTTON_CLASS = `${SETTINGS_ACTION_BOX_CLASS} px-2.5`;

/** Quiet colors shared by the text and icon variants of the secondary Settings action. */
const SETTINGS_SECONDARY_COLORS_CLASS = "bg-card text-foreground hover:bg-accent dark:bg-transparent";

/** Quiet Settings action, such as reload, export, or clear. */
export const SETTINGS_SECONDARY_BUTTON_CLASS = `${SETTINGS_ACTION_BUTTON_CLASS} ${SETTINGS_SECONDARY_COLORS_CLASS}`;

/** Square icon companion of {@link SETTINGS_SECONDARY_BUTTON_CLASS}, such as copy or open beside a text action. */
export const SETTINGS_SECONDARY_ICON_BUTTON_CLASS = `${SETTINGS_ACTION_BOX_CLASS} w-(--control-height) ${SETTINGS_SECONDARY_COLORS_CLASS}`;

/** The one main action of a Settings block, such as saving an edited file. */
export const SETTINGS_PRIMARY_BUTTON_CLASS = `${SETTINGS_ACTION_BUTTON_CLASS} border-primary bg-primary text-primary-foreground hover:bg-primary/90`;

/** Square icon button that matches the reset button beside Settings selects. */
export const SETTINGS_ICON_BUTTON_CLASS =
  "flex size-(--control-height) shrink-0 items-center justify-center rounded-md border border-border bg-secondary text-secondary-foreground transition-colors hover:bg-accent hover:text-accent-foreground disabled:pointer-events-none disabled:opacity-40";
