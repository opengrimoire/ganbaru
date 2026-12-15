import { beforeEach, describe, expect, it, vi } from "vitest";
import { prepareDesktopWorkspace } from "./desktop-workspace-readiness";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";

const dependencies = vi.hoisted(() => ({
  database: vi.fn<() => Promise<string>>(),
  projects: vi.fn<() => Promise<void>>(),
  notes: vi.fn<() => Promise<void>>(),
  chat: vi.fn<(projectId: string | null) => Promise<void>>(),
}));
vi.mock("$lib/api/db", () => ({ ensureDbUrl: dependencies.database }));
vi.mock("$lib/stores/projects.svelte", () => ({
  getProjects: () => ({ ensureLoaded: dependencies.projects, selectedProjectId: "project" }),
}));
vi.mock("$lib/stores/notes.svelte", () => ({ getNotes: () => ({ ensureLoaded: dependencies.notes }) }));
vi.mock("$lib/stores/chat.svelte", () => ({ getChat: () => ({ prewarmForProject: dependencies.chat }) }));

describe("desktop workspace readiness", () => {
  beforeEach(() => {
    dependencies.database.mockReset().mockResolvedValue("sqlite:ganbaru.sqlite");
    dependencies.projects.mockReset().mockResolvedValue();
    dependencies.notes.mockReset().mockResolvedValue();
    dependencies.chat.mockReset().mockResolvedValue();
  });

  it("shares startup work and waits for workspace data before allowing entry", async () => {
    let finishProjects!: () => void;
    let finishNotes!: () => void;
    dependencies.projects.mockReturnValue(new Promise((resolve) => { finishProjects = resolve; }));
    dependencies.notes.mockReturnValue(new Promise((resolve) => { finishNotes = resolve; }));
    const first = prepareDesktopWorkspace();
    expect(prepareDesktopWorkspace()).toBe(first);
    await vi.waitFor(() => expect(dependencies.projects).toHaveBeenCalledOnce());
    expect(dependencies.notes).not.toHaveBeenCalled();
    finishProjects();
    await vi.waitFor(() => expect(dependencies.notes).toHaveBeenCalledOnce());
    expect(dependencies.chat).toHaveBeenCalledExactlyOnceWith("project");
    const ready = vi.fn();
    void first.then(ready);
    await Promise.resolve();
    expect(ready).not.toHaveBeenCalled();
    finishNotes();
    await first;
    expect(ready).toHaveBeenCalledOnce();
  });

  it("allows a failed preparation to be retried", async () => {
    dependencies.notes.mockRejectedValueOnce(new Error("workspace unavailable"));
    await expect(prepareDesktopWorkspace()).rejects.toThrow("workspace unavailable");
    await prepareDesktopWorkspace();
    expect(dependencies.notes).toHaveBeenCalledTimes(2);
  });

  it("prepares a vault's workspace once for the bootstrap and the shell, and again for another vault", async () => {
    setActiveVaultIdentity("vault-a");
    try {
      await prepareDesktopWorkspace();
      await prepareDesktopWorkspace();
      expect(dependencies.database).toHaveBeenCalledOnce();
      expect(dependencies.chat).toHaveBeenCalledOnce();

      setActiveVaultIdentity("vault-b");
      await prepareDesktopWorkspace();
      expect(dependencies.database).toHaveBeenCalledTimes(2);
    } finally {
      setActiveVaultIdentity(null);
    }
  });
});
