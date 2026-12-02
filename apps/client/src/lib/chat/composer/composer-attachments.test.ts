import { describe, expect, it } from "vitest";
import type { ProjectWorkingFolderRead, WorkingFolderBindingStatus } from "$lib/chat/contracts";
import { composerAttachmentChipNames, projectAttachmentFolderId } from "./composer-attachments";

function folder(
  id: string,
  projectId: string,
  bindingStatus: WorkingFolderBindingStatus = "available",
  archivedAt: string | null = null,
): ProjectWorkingFolderRead {
  return {
    workingFolder: {
      id,
      projectId,
      displayName: id,
      kind: "managed",
      managedRelativePath: `projects/${id}`,
      sortOrder: 0,
      repositoryKind: "none",
      repositoryIdentity: null,
      createdAt: "2026-08-04T19:00:00.000Z",
      updatedAt: "2026-08-04T19:00:00.000Z",
      archivedAt,
      revision: 1,
    },
    bindingStatus,
    canonicalPath: null,
    lastVerifiedAt: null,
    currentBranch: null,
    trust: "undecided",
  };
}

describe("projectAttachmentFolderId", () => {
  it("uses the primary folder on a device without local execution, even when it binds none", () => {
    expect(projectAttachmentFolderId({ projectId: "p", localExecution: false, primaryFolderId: "f:primary", workingFolders: [] })).toBe("f:primary");
    expect(projectAttachmentFolderId({ projectId: "p", localExecution: false, primaryFolderId: null, workingFolders: [folder("f:a", "p")] })).toBeNull();
  });

  it("prefers the bound primary folder on a desktop and otherwise the project's first available folder", () => {
    const folders = [folder("f:other", "q"), folder("f:first", "p"), folder("f:primary", "p")];
    expect(projectAttachmentFolderId({ projectId: "p", localExecution: true, primaryFolderId: "f:primary", workingFolders: folders })).toBe("f:primary");
    expect(projectAttachmentFolderId({ projectId: "p", localExecution: true, primaryFolderId: "f:unbound", workingFolders: folders })).toBe("f:first");
  });

  it("finds nothing on a desktop whose folders of the project are unbound, missing, or archived", () => {
    const folders = [
      folder("f:unbound", "p", "unbound"),
      folder("f:missing", "p", "missing"),
      folder("f:archived", "p", "available", "2026-08-05T00:00:00.000Z"),
      folder("f:elsewhere", "q"),
    ];
    expect(projectAttachmentFolderId({ projectId: "p", localExecution: true, primaryFolderId: "f:unbound", workingFolders: folders })).toBeNull();
  });
});

describe("composerAttachmentChipNames", () => {
  it("names text attachments by file and numbers images among images only", () => {
    expect(composerAttachmentChipNames([
      { kind: "image", originalDisplayName: "a.png" },
      { kind: "text_snippet", originalDisplayName: "Pasted text (12 lines).txt" },
      { kind: "image", originalDisplayName: "b.png" },
    ])).toEqual([
      { kind: "image", number: 1 },
      { kind: "text_snippet", name: "Pasted text (12 lines).txt" },
      { kind: "image", number: 2 },
    ]);
    expect(composerAttachmentChipNames([])).toEqual([]);
  });
});
