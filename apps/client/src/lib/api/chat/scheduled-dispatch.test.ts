import { listen } from "@tauri-apps/api/event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { listenForScheduledChatDispatch } from "./coordination";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

const DISPATCH = {
  processedCount: 1,
  dispatchedCount: 1,
  dispatchedChannelIds: ["channel:general"],
  dispatchedConversationIds: [],
  nextDispatchAt: null,
};

describe("scheduled Chat message notices", () => {
  const received = vi.fn();
  let send: (payload: unknown) => void = () => undefined;

  beforeEach(async () => {
    vi.clearAllMocks();
    vi.mocked(listen).mockImplementation(async (event, handler) => {
      send = (payload) => handler({ event: String(event), id: 1, payload: payload as never });
      return () => undefined;
    });
    await listenForScheduledChatDispatch(received);
  });

  it("reports the channels that the native dispatcher posted to", () => {
    send(DISPATCH);
    expect(received).toHaveBeenCalledExactlyOnceWith(DISPATCH);
  });

  it("ignores notices of other organizational changes", () => {
    send(null);
    expect(received).not.toHaveBeenCalled();
  });

  it("logs a notice it cannot read and keeps listening", () => {
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    send({ processedCount: "one" });
    expect(logged).toHaveBeenCalledOnce();
    send(DISPATCH);
    expect(received).toHaveBeenCalledOnce();
    logged.mockRestore();
  });
});
