import { describe, expect, it } from "vitest";
import { SYNC_SERVER_ERROR_CODES, SyncServerError, type SyncServerView } from "$lib/api/sync";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import { groupSyncFingerprint, syncServerErrorLabel, syncServerLines } from "./server";

const t: Translate = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;

const relay: SyncServerView = {
  mode: "relay",
  endpoints: ["relay.example:43823", "10.0.0.2:43823"],
  certificateFingerprint: "ab12cd34ef",
  canManage: true,
  probe: { protocolVersion: 1, compatible: true, problem: null },
  companion: null,
};

describe("server lines", () => {
  it("groups the fingerprint and keeps a short last group", () => {
    expect(groupSyncFingerprint("ab12cd34ef")).toBe("ab12 cd34 ef");
    expect(groupSyncFingerprint("")).toBe("");
  });

  it("lists addresses, certificate, and a reachable relay's protocol version", () => {
    expect(syncServerLines(t, relay)).toEqual([
      "Address: relay.example:43823, 10.0.0.2:43823",
      "Certificate: ab12 cd34 ef",
      "Reachable, protocol version 1",
    ]);
  });

  it("names the older side when the relay answers with another protocol version", () => {
    const older = syncServerLines(t, {
      ...relay,
      probe: { protocolVersion: 0, compatible: false, problem: "relayNeedsUpdate" },
    });
    expect(older.slice(2)).toEqual([
      "Reachable, protocol version 0",
      "Your server needs an update to sync with this version of Ganbaru.",
    ]);
    const newer = syncServerLines(t, {
      ...relay,
      probe: { protocolVersion: 2, compatible: false, problem: "deviceNeedsUpdate" },
    });
    expect(newer.slice(3)).toEqual(["This device needs an update to sync with your server."]);
  });

  it("names the older side once when the relay refuses the protocol without naming a version", () => {
    const lines = syncServerLines(t, {
      ...relay,
      probe: { protocolVersion: null, compatible: false, problem: "relayNeedsUpdate" },
    });
    expect(lines.slice(2)).toEqual(["Your server needs an update to sync with this version of Ganbaru."]);
  });

  it("adds the localized reason when the relay did not answer", () => {
    const lines = syncServerLines(t, {
      ...relay,
      probe: { protocolVersion: null, compatible: false, problem: "unreachable" },
    });
    expect(lines.slice(2)).toEqual([
      "Not reachable right now",
      "The server could not be reached, or its certificate did not match. If it has a firewall, allow its port (43823 by default).",
    ]);
  });

  it("shows no probe line for an anchor server", () => {
    expect(syncServerLines(t, { ...relay, mode: "anchor", endpoints: [], probe: null })).toEqual([
      "Certificate: ab12 cd34 ef",
    ]);
  });
});

describe("server error labels", () => {
  it("localizes every error code", () => {
    for (const code of SYNC_SERVER_ERROR_CODES) {
      const label = syncServerErrorLabel(t, new SyncServerError(code, null));
      expect(label).not.toContain("sync.server");
      expect(label.length).toBeGreaterThan(0);
    }
  });

  it("explains a relay refusal through its problem", () => {
    expect(syncServerErrorLabel(t, new SyncServerError("relay", "setupCodeRefused"))).toBe(
      "The server refused the setup code. It may have expired or been used already; print a new one on the server.",
    );
    expect(syncServerErrorLabel(t, new SyncServerError("relay", null))).toBe("The server could not be changed.");
  });
});
