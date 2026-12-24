import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn<(command: string) => Promise<string | null>>();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (command: string) => invokeMock(command),
}));

beforeEach(() => {
  vi.resetModules();
  invokeMock.mockReset();
});

describe("readBootBenchmarkState", () => {
  it("reads the state once for every startup reader of the window", async () => {
    invokeMock.mockResolvedValue("{\"stage\":\"phase-a-pending\"}");
    const { readBootBenchmarkState } = await import("./boot-state");
    const [first, second] = await Promise.all([readBootBenchmarkState(), readBootBenchmarkState()]);
    await expect(readBootBenchmarkState()).resolves.toBe(first);
    expect(second).toBe(first);
    expect(invokeMock).toHaveBeenCalledOnce();
    expect(invokeMock).toHaveBeenCalledWith("read_benchmark_state");
  });

  it("reads again after a failed read", async () => {
    invokeMock.mockRejectedValueOnce(new Error("state file busy")).mockResolvedValue(null);
    const { readBootBenchmarkState } = await import("./boot-state");
    await expect(readBootBenchmarkState()).rejects.toThrow("state file busy");
    await expect(readBootBenchmarkState()).resolves.toBeNull();
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });
});
