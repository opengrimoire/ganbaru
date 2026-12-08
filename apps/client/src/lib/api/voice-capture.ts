import { Channel, invoke } from "@tauri-apps/api/core";
import { mapQuickNoteRecordingFile } from "$lib/api/quick-notes";
import {
  VoiceCaptureFailure,
  type VoiceCaptureBackend,
  type VoiceCaptureEvents,
  type VoiceInput,
  type VoiceRecorderFailure,
} from "$lib/quick-notes/voice-recorder";

/** What the native capture streams while it records. */
export type NativeVoiceCaptureEvent =
  | { kind: "level"; level: number; bytes: number }
  | { kind: "failed" };

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${label} must be an object`);
  return value as Record<string, unknown>;
}

function finiteNumber(value: unknown, label: string): number {
  if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`${label} must be a finite number`);
  return value;
}

/** Validates a microphone the native side listed. */
export function mapVoiceInput(value: unknown, label = "voice input"): VoiceInput {
  const row = record(value, label);
  if (typeof row.id !== "string" || row.id === "") throw new Error(`${label}.id must be a non-empty string`);
  if (typeof row.label !== "string") throw new Error(`${label}.label must be a string`);
  if (typeof row.isDefault !== "boolean") throw new Error(`${label}.isDefault must be a boolean`);
  return { id: row.id, label: row.label, isDefault: row.isDefault };
}

/** Validates one event of a native capture. */
export function mapNativeVoiceCaptureEvent(value: unknown): NativeVoiceCaptureEvent {
  const row = record(value, "voice capture event");
  if (row.kind === "failed") return { kind: "failed" };
  if (row.kind !== "level") throw new Error("voice capture event.kind is invalid");
  return {
    kind: "level",
    level: Math.min(1, Math.max(0, finiteNumber(row.level, "voice capture event.level"))),
    bytes: Math.max(0, finiteNumber(row.bytes, "voice capture event.bytes")),
  };
}

/** The reason to show for a native capture error. */
export function nativeVoiceCaptureFailure(error: unknown): VoiceRecorderFailure {
  const code = typeof error === "object" && error !== null && "code" in error ? error.code : null;
  if (code === "unavailable" || code === "no_microphone" || code === "too_large") return code;
  return "failed";
}

async function invokeCapture<T>(command: string, args?: Parameters<typeof invoke>[1]): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error: unknown) {
    const message = typeof error === "object" && error !== null && "message" in error && typeof error.message === "string"
      ? error.message
      : command;
    throw new VoiceCaptureFailure(nativeVoiceCaptureFailure(error), message);
  }
}

function deliver(events: VoiceCaptureEvents, value: unknown): void {
  let event: NativeVoiceCaptureEvent;
  try {
    event = mapNativeVoiceCaptureEvent(value);
  } catch {
    return;
  }
  if (event.kind === "failed") {
    events.onFailed();
    return;
  }
  events.onLevel(event.level);
  events.onBytes(event.bytes);
}

/** Native capture of the Linux app, which records through GStreamer instead of the webview. */
export function createNativeVoiceCaptureBackend(): VoiceCaptureBackend {
  return {
    async listInputs() {
      const inputs = await invokeCapture<unknown>("quick_notes_recording_inputs");
      if (!Array.isArray(inputs)) throw new Error("voice inputs must be an array");
      return inputs.map((input, index) => mapVoiceInput(input, `voice inputs[${index}]`));
    },
    async open(inputId, events) {
      const channel = new Channel<unknown>();
      channel.onmessage = (value) => deliver(events, value);
      const started = record(
        await invokeCapture<unknown>("quick_notes_recording_start", { inputId, onEvent: channel }),
        "voice capture start",
      );
      const session = finiteNumber(started.session, "voice capture start.session");
      const input = started.input === null ? null : mapVoiceInput(started.input, "voice capture start.input");
      let open = true;
      return {
        input,
        async finish() {
          open = false;
          return mapQuickNoteRecordingFile(await invokeCapture<unknown>("quick_notes_recording_finish", { session }));
        },
        cancel() {
          if (!open) return;
          open = false;
          channel.onmessage = () => undefined;
          // Cancel releases the microphone as the dialog closes; a session the native side already ended needs nothing more.
          void invokeCapture("quick_notes_recording_cancel", { session }).catch(() => undefined);
        },
      };
    },
  };
}
