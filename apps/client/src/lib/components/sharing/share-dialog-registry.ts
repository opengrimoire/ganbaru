import { createLazyComponentLoader, type LazyComponentImporter } from "$lib/lazy-component-loader";
import { SHARE_DIALOG_LOAD_KEY, type ShareDialogLoadKey } from "./entry-open";

/** The Share dialog constructor, loaded on the first open so its pickers, code lists, and sheet stay out of route closures. */
export type ShareDialogComponent = typeof import("$lib/components/sharing/ShareDialog.svelte").default;

const IMPORTERS = {
  [SHARE_DIALOG_LOAD_KEY]: () => import("$lib/components/sharing/ShareDialog.svelte"),
} satisfies Readonly<Record<ShareDialogLoadKey, LazyComponentImporter<ShareDialogComponent>>>;

const loader = createLazyComponentLoader<ShareDialogLoadKey, ShareDialogComponent>(IMPORTERS);

/** Loads and caches the Share dialog constructor; `retry` starts the import again after a failure. */
export function loadShareDialog(retry = false): Promise<ShareDialogComponent> {
  return retry ? loader.retry(SHARE_DIALOG_LOAD_KEY) : loader.load(SHARE_DIALOG_LOAD_KEY);
}

/** Returns the cached Share dialog constructor, or null before its first load lands. */
export function readShareDialog(): ShareDialogComponent | null {
  return loader.read(SHARE_DIALOG_LOAD_KEY);
}
