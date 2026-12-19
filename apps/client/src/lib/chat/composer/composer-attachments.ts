import type { ChatAttachmentRead, ProjectWorkingFolderId, ProjectWorkingFolderRead } from "$lib/chat/contracts";

/** What decides which working folder a composer of a project imports attachments into. */
export interface ProjectAttachmentFolderInput {
  /** The project the composer posts in. */
  projectId: string;
  /** Whether this device runs agents and binds working folders itself, as desktops do. */
  localExecution: boolean;
  /** The project's effective primary working folder, or `null` when it has none here. */
  primaryFolderId: ProjectWorkingFolderId | null;
  /** The working folders this device knows, with how each is bound here. */
  workingFolders: readonly ProjectWorkingFolderRead[];
}

/**
 * Picks the working folder a composer of a project imports attachments into, or `null` when the project has none on
 * this device. A device without local execution imports only into the project's primary folder, the one its import
 * command accepts. A desktop imports into a folder it has bound, preferring the primary folder and otherwise the
 * project's first available folder.
 *
 * @param input - The project, the device's execution capability, the primary folder, and the known folders.
 * @returns The folder to import into, or `null` when attaching is unavailable here.
 */
export function projectAttachmentFolderId(input: ProjectAttachmentFolderInput): ProjectWorkingFolderId | null {
  if (!input.localExecution) return input.primaryFolderId;
  const available = input.workingFolders.filter((entry) =>
    entry.workingFolder.projectId === input.projectId
    && entry.workingFolder.archivedAt === null
    && entry.bindingStatus === "available");
  const primary = available.find((entry) => entry.workingFolder.id === input.primaryFolderId);
  return (primary ?? available[0])?.workingFolder.id ?? null;
}

/** How a pending attachment chip names its attachment. */
export type ComposerAttachmentChipName =
  | { kind: "text_snippet"; name: string }
  | { kind: "image"; number: number };

/**
 * Names each pending attachment for its chip: a text attachment by its file name, an image by its 1-based position
 * among the images, so the names stay short and in the order they were attached.
 *
 * @param attachments - The pending attachments in order.
 * @returns One name per attachment, in the same order.
 */
export function composerAttachmentChipNames(
  attachments: readonly Pick<ChatAttachmentRead, "kind" | "originalDisplayName">[],
): ComposerAttachmentChipName[] {
  let images = 0;
  return attachments.map((attachment) => attachment.kind === "text_snippet"
    ? { kind: "text_snippet", name: attachment.originalDisplayName }
    : { kind: "image", number: ++images });
}
