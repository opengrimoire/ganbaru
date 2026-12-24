/**
 * Classes of the phone dialog that holds the Calendar options, shared with the onboarding film that draws it. The dialog
 * leaves the Calendar in view around it, and its rows scroll under a fixed title once they pass the height limit. They
 * take the note text size and a full touch height, because a phone is read at arm's length.
 */
export const CALENDAR_OPTIONS_DIALOG = {
  surface:
    "flex max-h-[min(36rem,75%)] max-w-88 flex-col overflow-hidden p-0 text-panel [--menu-item-gap:0.75rem] [--panel-detail-font-size:calc(var(--paragraph-font-size)*0.875)] [--panel-font-size:var(--paragraph-font-size)] [--panel-row-height:2.75rem]",
  /** The title starts where the content of the rows below it starts. */
  header: "flex shrink-0 items-center gap-1 ps-5 pe-1.5 pt-1.5",
  title: "min-w-0 flex-1 truncate font-semibold",
  close: "flex size-11 shrink-0 items-center justify-center rounded-md text-muted-foreground",
  rows: "min-h-0 px-3 pb-3 [&_.menu-item>svg]:size-5",
} as const;
