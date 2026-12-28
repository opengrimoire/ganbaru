import { defineConfig, type Plugin, type ViteDevServer } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "path";
import { fileURLToPath } from "node:url";
import { touchHoverPostcss } from "./src/lib/build/touch-hover";

const host = process.env.TAURI_DEV_HOST;
const TAURI_DEV_READY_PATH = "/__ganbaru_dev_ready";
const TAURI_BUILD_PLATFORMS = ["linux", "windows", "macos", "android", "ios"] as const;
const ANDROID_WEBVIEW_BUILD_TARGET = "chrome111";
type TauriBuildPlatform = (typeof TAURI_BUILD_PLATFORMS)[number];
type DesktopBuildPlatform = Extract<TauriBuildPlatform, "linux" | "windows" | "macos">;
const TAURI_BUILD_PLATFORM_SET = new Set<string>(TAURI_BUILD_PLATFORMS);
const configDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(configDir, "../..");
const appVersion = readAppVersion();
const buildRef = `${appVersion}+${readGitCommit()}${isGitDirty() ? "-dirty" : ""}`;
const githubRepository = process.env.GANBARU_RELEASE_REPOSITORY?.trim() || "opengrimoire/ganbaru";
const buildPlatform = resolveTauriBuildPlatform(process.env.TAURI_ENV_PLATFORM);
const isMobileBuild = buildPlatform === "android" || buildPlatform === "ios";
const isAndroidBuild = buildPlatform === "android";

function hostDesktopBuildPlatform(): DesktopBuildPlatform {
  if (process.platform === "win32") return "windows";
  if (process.platform === "darwin") return "macos";
  return "linux";
}

function isTauriBuildPlatform(value: string): value is TauriBuildPlatform {
  return TAURI_BUILD_PLATFORM_SET.has(value);
}

function resolveTauriBuildPlatform(value: string | undefined): TauriBuildPlatform {
  if (value === undefined || value.length === 0) return hostDesktopBuildPlatform();
  if (value === "darwin") return "macos";
  if (isTauriBuildPlatform(value)) return value;
  throw new Error(`Unsupported TAURI_ENV_PLATFORM value: ${value}`);
}

function readAppVersion(): string {
  const raw = readFileSync(path.join(configDir, "package.json"), "utf8");
  const parsed: unknown = JSON.parse(raw);
  if (typeof parsed === "object" && parsed !== null && "version" in parsed) {
    const version = parsed.version;
    if (typeof version === "string" && version.length > 0) return version;
  }
  return "0.0.0";
}

function readGitCommit(): string {
  return gitOutput(["rev-parse", "--short", "HEAD"]) ?? "unknown";
}

function isGitDirty(): boolean {
  const status = gitOutput(["status", "--short"]);
  return status !== undefined && status.length > 0;
}

function gitOutput(args: string[]): string | undefined {
  try {
    return execFileSync("git", args, {
      cwd: repoRoot,
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
  } catch {
    return undefined;
  }
}

function chunkNameForModule(id: string): string | undefined {
  const moduleId = id.replaceAll("\\", "/");
  if (moduleId.endsWith("/src/lib/chat/workspace/code-editor-runtime.ts")) return "chat-editor-runtime";
  if (!moduleId.includes("node_modules")) return undefined;

  const reviewCatalogChunk = reviewCatalogChunkName(moduleId);
  if (reviewCatalogChunk) return reviewCatalogChunk;

  const codeEditorCatalogChunk = codeEditorCatalogChunkName(moduleId);
  if (codeEditorCatalogChunk) return codeEditorCatalogChunk;

  if (isCodeEditorCoreModule(moduleId)) return "chat-editor-runtime";

  if (moduleId.includes("/node_modules/svelte/") || moduleId.includes("/node_modules/esm-env/")) {
    return "vendor-svelte";
  }
  if (
    moduleId.includes("/node_modules/@js-temporal/polyfill/") ||
    moduleId.includes("/node_modules/jsbi/")
  ) {
    return "vendor-temporal";
  }
  if (moduleId.includes("/node_modules/ical.js/")) {
    return "vendor-ical";
  }
  if (moduleId.includes("/node_modules/@tauri-apps/")) {
    return "vendor-tauri";
  }
  if (moduleId.includes("/node_modules/@lucide/svelte/")) {
    return "vendor-icons";
  }

  // Keep other dependencies with their import owners so shared boot helpers
  // cannot pull terminal, Markdown, or review code into vault setup.
  return undefined;
}

function codeEditorCatalogChunkName(moduleId: string): string | undefined {
  if (moduleId.includes("/node_modules/@replit/codemirror-lang-svelte/")) {
    return "chat-editor-language-svelte";
  }
  const languageMatch = moduleId.match(/\/node_modules\/@codemirror\/lang-([^/]+)\//u);
  if (languageMatch?.[1]) return `chat-editor-language-${languageMatch[1]}`;
  const parserMatch = moduleId.match(/\/node_modules\/@lezer\/([^/]+)\//u);
  if (parserMatch?.[1] && !["common", "highlight", "lr"].includes(parserMatch[1])) {
    return `chat-editor-parser-${parserMatch[1]}`;
  }
  const legacyMarker = "/node_modules/@codemirror/legacy-modes/mode/";
  const legacyIndex = moduleId.lastIndexOf(legacyMarker);
  if (legacyIndex >= 0) {
    const relativeModule = moduleId.slice(legacyIndex + legacyMarker.length).split("?", 1)[0] ?? "mode";
    const suffix = relativeModule
      .replace(/\.[^.]+$/u, "")
      .replace(/[^a-zA-Z0-9]+/gu, "-")
      .replace(/^-+|-+$/gu, "")
      .toLowerCase();
    return `chat-editor-language-legacy-${suffix || "mode"}`;
  }
  return undefined;
}

function isCodeEditorCoreModule(moduleId: string): boolean {
  return moduleId.includes("/node_modules/codemirror/")
    || moduleId.includes("/node_modules/@codemirror/autocomplete/")
    || moduleId.includes("/node_modules/@codemirror/commands/")
    || moduleId.includes("/node_modules/@codemirror/language-data/")
    || moduleId.includes("/node_modules/@codemirror/language/")
    || moduleId.includes("/node_modules/@codemirror/lint/")
    || moduleId.includes("/node_modules/@codemirror/search/")
    || moduleId.includes("/node_modules/@codemirror/state/")
    || moduleId.includes("/node_modules/@codemirror/view/")
    || moduleId.includes("/node_modules/@lezer/common/")
    || moduleId.includes("/node_modules/@lezer/highlight/")
    || moduleId.includes("/node_modules/@lezer/lr/")
    || moduleId.includes("/node_modules/crelt/")
    || moduleId.includes("/node_modules/style-mod/")
    || moduleId.includes("/node_modules/w3c-keyname/");
}

function reviewCatalogChunkName(moduleId: string): string | undefined {
  const catalogs = [
    ["/node_modules/@shikijs/langs/dist/", "chat-review-language"],
    ["/node_modules/@shikijs/themes/dist/", "chat-review-theme"],
    ["/node_modules/@pierre/theme/dist/", "chat-review-pierre-theme"],
  ] as const;
  for (const [marker, prefix] of catalogs) {
    const markerIndex = moduleId.lastIndexOf(marker);
    if (markerIndex < 0) continue;
    const relativeModule = moduleId.slice(markerIndex + marker.length).split("?", 1)[0] ?? "module";
    const chunkSuffix = relativeModule
      .replace(/\.[^.]+$/u, "")
      .replace(/[^a-zA-Z0-9]+/gu, "-")
      .replace(/^-+|-+$/gu, "")
      .toLowerCase();
    return `${prefix}-${chunkSuffix || "module"}`;
  }
  return undefined;
}

/**
 * Compiles the entry and the main screens before Tauri opens the window. The screens load through dynamic imports, which
 * Vite does not follow on its own, and a window that has to wait for them passes the native reveal timeout.
 */
async function warmTauriDevEntry(server: ViteDevServer): Promise<void> {
  const clientEnvironment = server.environments.client;
  const entry = await clientEnvironment.transformRequest("/src/main.ts");
  if (!entry) throw new Error("Vite did not transform the Tauri development entry");
  const warmupUrls = isMobileBuild
    ? [
        "/src/main-mobile.ts",
        "/src/MobileApp.svelte",
        "/src/lib/components/calendar/CalendarView.svelte",
      ]
    : [
        "/src/main-desktop.ts",
        "/src/App.svelte",
        "/src/lib/windows/desktop-workspace-readiness.ts",
      ];
  await Promise.all(warmupUrls.map((url) => clientEnvironment.warmupRequest(url)));
  await server.waitForRequestsIdle();
}

/**
 * Serves the page the Tauri window opens first, which answers once the main screens are compiled. The work starts with
 * the server, while Cargo still builds: Tauri waits only for the port, so work that starts with the page would run
 * against the native reveal timeout.
 */
function tauriDevReady(): Plugin {
  let readyPromise: Promise<void> | null = null;
  return {
    name: "ganbaru:tauri-dev-ready",
    apply: "serve",
    configureServer(server) {
      const prepare = (): Promise<void> => {
        readyPromise ??= warmTauriDevEntry(server).catch((error: unknown) => {
          readyPromise = null;
          throw error;
        });
        return readyPromise;
      };
      // A failure here is left to the page, which tries again and shows the error.
      server.httpServer?.once("listening", () => void prepare().catch(() => undefined));

      server.middlewares.use((req, res, next) => {
        const requestUrl = req.url ? new URL(req.url, "http://localhost") : null;
        if (requestUrl?.pathname !== TAURI_DEV_READY_PATH) {
          next();
          return;
        }

        prepare()
          .then(() => {
            res.statusCode = 302;
            res.setHeader("Location", "/");
            res.setHeader("Cache-Control", "no-store");
            res.end();
          })
          .catch((error: unknown) => next(error instanceof Error ? error : new Error(String(error))));
      });
    },
  };
}

function normalizedBundleModuleId(id: string): string {
  const withoutQuery = id.replaceAll("\\", "/").split("?", 1)[0] ?? id;
  const relative = path.relative(configDir, withoutQuery).replaceAll(path.sep, "/");
  return relative.startsWith("../") ? withoutQuery : relative;
}

function firstUseBundleMetadata(): Plugin {
  return {
    name: "ganbaru:first-use-bundle-metadata",
    apply: "build",
    generateBundle(_options, bundle) {
      const chunks = Object.values(bundle)
        .filter((item) => item.type === "chunk")
        .map((chunk) => ({
          fileName: chunk.fileName,
          isEntry: chunk.isEntry,
          facadeModuleId: chunk.facadeModuleId
            ? normalizedBundleModuleId(chunk.facadeModuleId)
            : null,
          imports: [...chunk.imports].sort(),
          dynamicImports: [...chunk.dynamicImports].sort(),
          modules: [...new Set(Object.keys(chunk.modules).map(normalizedBundleModuleId))].sort(),
        }))
        .sort((left, right) => left.fileName.localeCompare(right.fileName));
      this.emitFile({
        type: "asset",
        fileName: "first-use-bundle-metadata.json",
        source: `${JSON.stringify({ schemaVersion: 1, chunks }, null, 2)}\n`,
      });
    },
  };
}

const SVELTE_STYLE_VIRTUAL_ID = /\?svelte&type=style/u;

function hasCompiledSvelteCss(meta: Record<string, unknown> | undefined): boolean {
  const svelteMeta = meta?.svelte;
  return typeof svelteMeta === "object" && svelteMeta !== null && "css" in svelteMeta && Boolean(svelteMeta.css);
}

/**
 * Compile a Svelte component before serving its style virtual
 * (`?svelte&type=style&lang.css`) when the component has not been compiled
 * by this dev server yet. vite-plugin-svelte reads component CSS from the
 * compiled component's module metadata, but the Tauri webview's network cache
 * speculatively revalidates every subresource of the previous page load in
 * parallel, so a fresh dev server can receive style requests before the
 * components that import them. Those requests can also name a component whose
 * `<style>` block was removed since that load; it gets an empty stylesheet,
 * because Vite's default loader would hand the raw `.svelte` source to the CSS
 * pipeline.
 */
function compileSvelteStyleOwners(): Plugin {
  return {
    name: "ganbaru:compile-svelte-style-owners",
    apply: "serve",
    enforce: "pre",
    load: {
      filter: { id: SVELTE_STYLE_VIRTUAL_ID },
      async handler(id) {
        if (this.environment.mode !== "dev") return null;
        const [ownerFile] = id.split("?", 1);
        const owner = ownerFile ? await this.resolve(ownerFile) : null;
        if (!owner || hasCompiledSvelteCss(this.getModuleInfo(owner.id)?.meta)) return null;
        await this.environment.transformRequest(owner.id);
        return hasCompiledSvelteCss(this.getModuleInfo(owner.id)?.meta) ? null : "";
      },
    },
  };
}

/**
 * Skip Svelte component style virtuals (`?svelte&type=style&lang.css`) in
 * Tailwind's transform. None of the project's `<style>` blocks use Tailwind
 * directives, and when a component's compiled CSS is unavailable (for
 * example after a compile error), Vite's default loader hands Tailwind the
 * raw `.svelte` source and the CSS parser explodes on JS imports.
 */
function skipSvelteStyleVirtuals(plugins: Plugin[]): Plugin[] {
  for (const plugin of plugins) {
    if (!plugin.name?.startsWith("@tailwindcss/vite:generate")) continue;
    const transform = plugin.transform;
    if (!transform || typeof transform !== "object") continue;
    const original = transform.handler;
    if (typeof original !== "function") continue;
    transform.handler = function (code, id, opts) {
      if (id.includes("?svelte&type=style")) return null;
      return original.call(this, code, id, opts);
    };
  }
  return plugins;
}

export default defineConfig({
  // Desktop and mobile dev servers resolve different modules, so a shared cache makes each run invalidate the other.
  cacheDir: `node_modules/.vite/${buildPlatform}`,
  plugins: [
    tauriDevReady(),
    firstUseBundleMetadata(),
    ...skipSvelteStyleVirtuals(tailwindcss()),
    compileSvelteStyleOwners(),
    svelte(),
  ],
  css: {
    // Touch screens keep :hover on the last tapped element, so hand-written hover styles apply only where hovering is possible.
    postcss: { plugins: [touchHoverPostcss()] },
  },
  define: {
    __GANBARU_BUILD_REF__: JSON.stringify(buildRef),
    __GANBARU_GITHUB_REPOSITORY__: JSON.stringify(githubRepository),
    __GANBARU_BUILD_PLATFORM__: JSON.stringify(buildPlatform),
  },
  resolve: {
    alias: {
      "$lib/api/profile-image-picker": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/api/profile-image-picker.mobile.ts"
          : "src/lib/api/profile-image-picker.ts",
      ),
      "$lib/api/project-picture-picker": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/api/project-picture-picker.mobile.ts"
          : "src/lib/api/project-picture-picker.ts",
      ),
      "$lib/i18n/messages/en/desktop-only": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/i18n/messages/en/desktop-only.mobile.ts"
          : "src/lib/i18n/messages/en/desktop-only.ts",
      ),
      "$lib/i18n/messages/es/desktop-only": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/i18n/messages/es/desktop-only.mobile.ts"
          : "src/lib/i18n/messages/es/desktop-only.ts",
      ),
      "$lib/components/settings/SettingsSectionRenderer.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/settings/SettingsSectionRenderer.mobile.svelte"
          : "src/lib/components/settings/SettingsSectionRenderer.svelte",
      ),
      "$lib/components/settings/detail-registry": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/settings/detail-registry.mobile.ts"
          : "src/lib/components/settings/detail-registry.ts",
      ),
      "$lib/components/settings/distractions/DistractionsAppSelector.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/settings/distractions/DistractionsAppSelector.mobile.svelte"
          : "src/lib/components/settings/distractions/DistractionsAppSelector.svelte",
      ),
      "$lib/components/settings/distractions/DistractionsBrowserConnectionStatus.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/settings/distractions/DistractionsBrowserConnectionStatus.mobile.svelte"
          : "src/lib/components/settings/distractions/DistractionsBrowserConnectionStatus.svelte",
      ),
      "$lib/components/settings/distractions/DistractionsMobileAccess.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/settings/distractions/DistractionsMobileAccess.mobile.svelte"
          : "src/lib/components/settings/distractions/DistractionsMobileAccess.svelte",
      ),
      "$lib/components/music/mobile/MusicMobileSheet.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/music/mobile/MusicMobileSheet.mobile.svelte"
          : "src/lib/components/music/mobile/MusicMobileSheet.svelte",
      ),
      "$lib/components/quick-notes/QuickNoteTagCreateDialog.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/quick-notes/QuickNoteTagCreateDialog.mobile.svelte"
          : "src/lib/components/quick-notes/QuickNoteTagCreateDialog.svelte",
      ),
      "$lib/components/chat/timeline/ChatReplyThreadSheet.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/chat/timeline/ChatReplyThreadSheet.mobile.svelte"
          : "src/lib/components/chat/timeline/ChatReplyThreadSheet.svelte",
      ),
      "$lib/components/themes/editor/mobile-editor-loader": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/themes/editor/mobile-editor-loader.mobile.ts"
          : "src/lib/components/themes/editor/mobile-editor-loader.ts",
      ),
      "$lib/chat/workspace/local-execution-ui": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/chat/workspace/local-execution-ui.mobile.ts"
          : "src/lib/chat/workspace/local-execution-ui.ts",
      ),
      "$lib/chat/review/diff-loader": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/chat/review/diff-loader.mobile.ts"
          : "src/lib/chat/review/diff-loader.ts",
      ),
      "$lib/vault/automatic-backup-events": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/vault/automatic-backup-events.mobile.ts"
          : "src/lib/vault/automatic-backup-events.ts",
      ),
      "$lib/api/collaboration-events": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/api/collaboration-events.mobile.ts"
          : "src/lib/api/collaboration-events.ts",
      ),
      "$lib/vault/welcome-websites-loader": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/vault/welcome-websites-loader.mobile.ts"
          : "src/lib/vault/welcome-websites-loader.ts",
      ),
      "$lib/vault/welcome-extension-loader": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/vault/welcome-extension-loader.mobile.ts"
          : "src/lib/vault/welcome-extension-loader.ts",
      ),
      "$lib/vault/welcome-music-tab-loader": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/vault/welcome-music-tab-loader.mobile.ts"
          : "src/lib/vault/welcome-music-tab-loader.ts",
      ),
      "$lib/vault/welcome-agents-loader": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/vault/welcome-agents-loader.mobile.ts"
          : "src/lib/vault/welcome-agents-loader.ts",
      ),
      "$lib/api/db": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/api/db.mobile.ts"
          : "src/lib/api/db.ts",
      ),
      "$lib/music/platform-library": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/music/platform-library.mobile.ts"
          : "src/lib/music/platform-library.ts",
      ),
      "$lib/music/platform-paths": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/music/platform-paths.mobile.ts"
          : "src/lib/music/platform-paths.ts",
      ),
      "$lib/music/session/platform-controls": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/music/session/platform-controls.mobile.ts"
          : "src/lib/music/session/platform-controls.ts",
      ),
      "$lib/windows/sync-transport": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/windows/sync-transport.mobile.ts"
          : "src/lib/windows/sync-transport.ts",
      ),
      "$lib/stores/zoom.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/stores/zoom.mobile.svelte.ts"
          : "src/lib/stores/zoom.svelte.ts",
      ),
      "$lib/stores/mobile-back-stack.svelte": path.resolve(
        configDir,
        isAndroidBuild
          ? "src/lib/stores/mobile-back-stack.svelte.ts"
          : "src/lib/stores/mobile-back-stack.desktop.ts",
      ),
      "$lib/components/projects/component-registry": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/projects/component-registry.mobile.ts"
          : "src/lib/components/projects/component-registry.ts",
      ),
      "$lib/components/notes/working-markdown/platform": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/notes/working-markdown/platform.mobile.ts"
          : "src/lib/components/notes/working-markdown/platform.ts",
      ),
      "$lib/components/notes/editor-platform-importers": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/notes/editor-platform-importers.mobile.ts"
          : "src/lib/components/notes/editor-platform-importers.ts",
      ),
      "$lib/components/notes/project-platform-importers": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/notes/project-platform-importers.mobile.ts"
          : "src/lib/components/notes/project-platform-importers.ts",
      ),
      "$lib/stores/music-player/external-controls": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/stores/music-player/external-controls.mobile.ts"
          : "src/lib/stores/music-player/external-controls.ts",
      ),
      "$lib/stores/music-player/device-volume": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/stores/music-player/device-volume.mobile.ts"
          : "src/lib/stores/music-player/device-volume.ts",
      ),
      "$lib/stores/music-player/track-artwork": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/stores/music-player/track-artwork.mobile.ts"
          : "src/lib/stores/music-player/track-artwork.ts",
      ),
      "$lib/components/music/MusicTabAccessGuide.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/music/MusicTabAccessGuide.mobile.svelte"
          : "src/lib/components/music/MusicTabAccessGuide.svelte",
      ),
      "$lib/components/music/builder/MusicOnlineLinkGuide.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/music/builder/MusicOnlineLinkGuide.mobile.svelte"
          : "src/lib/components/music/builder/MusicOnlineLinkGuide.svelte",
      ),
      "$lib/components/music/builder/MusicPlaylistReadProgress.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/music/builder/MusicPlaylistReadProgress.mobile.svelte"
          : "src/lib/components/music/builder/MusicPlaylistReadProgress.svelte",
      ),
      "$lib/components/music/builder/MusicItemRepairDialog.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/music/builder/MusicItemRepairDialog.mobile.svelte"
          : "src/lib/components/music/builder/MusicItemRepairDialog.svelte",
      ),
      "$lib/components/music/builder/MusicRelinkWizard.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/music/builder/MusicRelinkWizard.mobile.svelte"
          : "src/lib/components/music/builder/MusicRelinkWizard.svelte",
      ),
      "$lib/components/projects/settings/ProjectSettingsWorkingFoldersSection.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/projects/settings/ProjectSettingsWorkingFoldersSection.mobile.svelte"
          : "src/lib/components/projects/settings/ProjectSettingsWorkingFoldersSection.svelte",
      ),
      "$lib/components/notes/working-markdown/NotesWorkingMarkdownEditor.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/notes/working-markdown/NotesWorkingMarkdownEditor.mobile.svelte"
          : "src/lib/components/notes/working-markdown/NotesWorkingMarkdownEditor.svelte",
      ),
      "$lib/components/notes/NotesProjectSettingsPanel.svelte": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/components/notes/NotesProjectSettingsPanel.mobile.svelte"
          : "src/lib/components/notes/NotesProjectSettingsPanel.svelte",
      ),
      "$lib/notifications/device-updates": path.resolve(
        configDir,
        isMobileBuild
          ? "src/lib/notifications/device-updates.mobile.ts"
          : "src/lib/notifications/device-updates.ts",
      ),
      $lib: path.resolve("./src/lib"),
      "virtual:ganbaru-platform-entry": path.resolve(
        configDir,
        isMobileBuild
          ? "src/main-mobile.ts"
          : "src/main-desktop.ts",
      ),
    },
  },
  clearScreen: false,
  build: {
    target: isAndroidBuild ? ANDROID_WEBVIEW_BUILD_TARGET : undefined,
    cssTarget: isAndroidBuild ? ANDROID_WEBVIEW_BUILD_TARGET : undefined,
    rolldownOptions: {
      preserveEntrySignatures: "allow-extension",
      output: {
        strictExecutionOrder: true,
        codeSplitting: {
          includeDependenciesRecursively: false,
          groups: [
            {
              name: (id) => chunkNameForModule(id) ?? null,
              priority: 10,
            },
          ],
        },
      },
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
});
