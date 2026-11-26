import type { InvitationNotice } from "$lib/api/collaboration";
import { normalizeCollaborationError } from "$lib/api/collaboration";

/** What the claim runner needs from the native side. */
export interface NoticeClaimDeps {
  /** Claims the invitations not announced yet; the native side marks them announced as it returns them. */
  claim: () => Promise<readonly InvitationNotice[]>;
  /** Shows one claimed notice. */
  show: (notice: InvitationNotice) => Promise<void>;
  onError: (error: unknown) => void;
}

/** The claim runner's lifecycle: idle, claiming, or claiming with another claim asked for meanwhile; stopped is final. */
export type NoticeClaimState =
  | { phase: "idle" }
  | { phase: "claiming"; again: boolean }
  | { phase: "stopped" };

/** Runs claims one at a time; asking while one runs runs exactly one more after it. */
export interface NoticeClaimRunner {
  /** Asks for a claim: at start, after a collaboration change, and when a Focus phase ends. */
  request: () => void;
  /** Stops the runner; a claim in flight still finishes, but nothing it returns is shown. */
  dispose: () => void;
  readonly state: NoticeClaimState;
}

/**
 * Creates the runner that turns the native notice ledger into desktop notifications. Claims never overlap, so one
 * notice is never shown twice; a claim asked for while another runs waits for it, because the first may have run
 * before the change that prompted the second. A `desktop_only` refusal stops the runner for good.
 *
 * @param deps The claim and show commands and the error sink.
 * @returns The runner.
 */
export function createNoticeClaimRunner(deps: NoticeClaimDeps): NoticeClaimRunner {
  let state: NoticeClaimState = { phase: "idle" };

  async function run(): Promise<void> {
    let notices: readonly InvitationNotice[] = [];
    try {
      notices = await deps.claim();
    } catch (error) {
      if (normalizeCollaborationError(error).code === "desktop_only") {
        state = { phase: "stopped" };
        return;
      }
      deps.onError(error);
    }
    for (const notice of notices) {
      if (state.phase === "stopped") return;
      try {
        await deps.show(notice);
      } catch (error) {
        deps.onError(error);
      }
    }
    finish();
  }

  function finish(): void {
    if (state.phase !== "claiming") return;
    if (state.again) {
      state = { phase: "claiming", again: false };
      void run();
      return;
    }
    state = { phase: "idle" };
  }

  return {
    request() {
      if (state.phase === "stopped") return;
      if (state.phase === "claiming") {
        state = { phase: "claiming", again: true };
        return;
      }
      state = { phase: "claiming", again: false };
      void run();
    },
    dispose() {
      state = { phase: "stopped" };
    },
    get state() {
      return state;
    },
  };
}
