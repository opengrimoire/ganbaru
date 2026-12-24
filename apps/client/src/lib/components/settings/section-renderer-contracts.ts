import type {
  ChatProviderSetupTarget,
  DistractionsLimitEditorTarget,
  DistractionsSettingsTab,
  NotesTransferOperation,
  SectionId,
} from "$lib/settings/types";

/** Props shared by the compile-time desktop and mobile settings renderers. */
export interface SettingsSectionRendererProps {
  readonly activeSection: SectionId;
  readonly initialDistractionsTab?: DistractionsSettingsTab;
  readonly onOpenDistractionsLimitEditor: (target: DistractionsLimitEditorTarget) => void;
  readonly onOpenNotesTransferPanel: (operation: NotesTransferOperation) => void;
  readonly onOpenChatProviderSetup: (target: ChatProviderSetupTarget) => void;
}
