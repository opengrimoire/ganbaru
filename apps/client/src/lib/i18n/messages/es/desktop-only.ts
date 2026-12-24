import { benchmark } from "./benchmark";
import { diagnostics } from "./diagnostics";

/** Texts of the surfaces only desktop builds hold. */
export const desktopOnly = { benchmark, diagnostics } as const;
