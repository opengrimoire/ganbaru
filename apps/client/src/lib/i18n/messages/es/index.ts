import type { MessageCatalog } from "../en";
import type { MessageShape } from "../types";
import { calendar } from "./calendar";
import { chat } from "./chat";
import { chatErrors } from "./chat-errors";
import { collaboration } from "./collaboration";
import { collections } from "./collections";
import { common } from "./common";
import { desktopOnly } from "$lib/i18n/messages/es/desktop-only";
import { dictation } from "./dictation";
import { focusDialog, pomodoroNotification, pomodoroOverlay } from "./focus";
import { format } from "./format";
import { music } from "./music";
import { mobile } from "./mobile";
import { notes } from "./notes";
import { contacts } from "./contacts";
import { notifications } from "./notifications";
import { projects } from "./projects";
import { quickNotes } from "./quick-notes";
import { settings } from "./settings";
import { sync } from "./sync";
import { theme } from "./theme";
import { titleBar } from "./title-bar";
import { updates } from "./updates";
import { dataFolderError, language, syncDevices, vaultSetup } from "./vault";
import { window } from "./window";

export const es = {
  common,
  window,
  vaultSetup,
  dataFolderError,
  language,
  syncDevices,
  focusDialog,
  pomodoroOverlay,
  pomodoroNotification,
  calendar,
  chat,
  chatErrors,
  collaboration,
  collections,
  settings,
  updates,
  dictation,
  ...desktopOnly,
  notes,
  notifications,
  contacts,
  projects,
  quickNotes,
  sync,
  music,
  mobile,
  titleBar,
  format,
  theme,
} as const satisfies MessageShape<MessageCatalog>;
