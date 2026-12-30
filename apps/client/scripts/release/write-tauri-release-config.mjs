#!/usr/bin/env node

import { writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { appImageSystemLicenseFiles } from "./appimage-system-licenses.mjs";
import { SPEECH_MODELS } from "../speech-models/speech-models.mjs";
import { packageRepoPublicKey, updaterPublicKey } from "./release-public-keys.mjs";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const CLIENT_ROOT = path.resolve(SCRIPT_DIR, "..", "..");
const RELEASE_CONFIG_PATH = path.join(
  CLIENT_ROOT,
  "src-tauri",
  "tauri.release.conf.json",
);
const PACKAGE_REPO_PUBLIC_KEY_BUNDLE_SOURCE =
  "release-keys/ganbaru-package-repo.asc";
const PACKAGE_REPO_PUBLIC_KEY_INSTALL_PATH =
  "/usr/lib/ganbaru/package-repo/ganbaru-package-repo.asc";
const POLKIT_POLICY_BUNDLE_SOURCE =
  "packaging/linux/org.opengrimoire.ganbaru.policy";
const POLKIT_POLICY_INSTALL_PATH =
  "/usr/share/polkit-1/actions/org.opengrimoire.ganbaru.policy";
const SYNC_FIREWALL_HELPER_BUNDLE_SOURCE =
  "../../../target/release/ganbaru-sync-firewall";
const SYNC_FIREWALL_HELPER_INSTALL_PATH =
  "/usr/lib/ganbaru/ganbaru-sync-firewall";
const SANDBOX_HELPER_BUNDLE_SOURCE = "../../../target/release/ganbaru-sandbox";
const SANDBOX_HELPER_INSTALL_PATH = "/usr/lib/ganbaru/ganbaru-sandbox";
const PACKAGE_UPDATE_HELPER_BUNDLE_SOURCE =
  "../../../target/release/ganbaru-package-update";
const PACKAGE_UPDATE_HELPER_INSTALL_PATH =
  "/usr/lib/ganbaru/ganbaru-package-update";
const NATIVE_HOST_BUNDLE_SOURCE =
  "../../../target/release/ganbaru-native-messaging";
const NATIVE_HOST_INSTALL_PATH =
  "/usr/lib/ganbaru/ganbaru-native-messaging";
const DICTATION_HELPER_BUNDLE_SOURCE = "../../../target/release/ganbaru-dictation";
const DICTATION_HELPER_INSTALL_PATH = "/usr/lib/ganbaru/ganbaru-dictation";
const SPEECH_MODEL_BUNDLE_FOLDER = "../../../crates/ganbaru-dictation/models";
const SPEECH_MODEL_INSTALL_FOLDER = "/usr/lib/ganbaru/dictation";
// The subfolder keeps the resource copy of a Windows build from landing on its own source in target/release.
const WINDOWS_NATIVE_HOST_RESOURCE_PATH =
  "native-host/ganbaru-native-messaging.exe";
// The dictation helper and its models share one folder beside the app.
const WINDOWS_DICTATION_RESOURCE_FOLDER = "dictation";
const GITHUB_REPOSITORY_PATTERN = /^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/u;

/**
 * Builds the release feed URL used by Tauri's updater.
 *
 * @returns {string} HTTPS endpoint for the static updater JSON.
 */
function updaterEndpoint() {
  const override = process.env.TAURI_UPDATER_ENDPOINT?.trim();
  if (override) {
    if (!override.startsWith("https://")) {
      throw new Error("TAURI_UPDATER_ENDPOINT must use https");
    }
    return override;
  }

  const repository =
    process.env.GANBARU_RELEASE_REPOSITORY?.trim() ||
    process.env.GITHUB_REPOSITORY?.trim();
  if (!repository || !GITHUB_REPOSITORY_PATTERN.test(repository)) {
    throw new Error("GANBARU_RELEASE_REPOSITORY must be an owner/name repository");
  }

  return `https://github.com/${repository}/releases/latest/download/latest.json`;
}

/** The dictation helper and its models in Linux packages, as bundle sources keyed by install path. */
const linuxDictationFiles = {
  [DICTATION_HELPER_INSTALL_PATH]: DICTATION_HELPER_BUNDLE_SOURCE,
  ...Object.fromEntries(
    SPEECH_MODELS.map(({ file }) => [
      `${SPEECH_MODEL_INSTALL_FOLDER}/${file}`,
      `${SPEECH_MODEL_BUNDLE_FOLDER}/${file}`,
    ]),
  ),
};

/** The same files as Windows resources, as resource paths keyed by bundle source. */
const windowsDictationResources = {
  [`${DICTATION_HELPER_BUNDLE_SOURCE}.exe`]: `${WINDOWS_DICTATION_RESOURCE_FOLDER}/ganbaru-dictation.exe`,
  ...Object.fromEntries(
    SPEECH_MODELS.map(({ file }) => [
      `${SPEECH_MODEL_BUNDLE_FOLDER}/${file}`,
      `${WINDOWS_DICTATION_RESOURCE_FOLDER}/${file}`,
    ]),
  ),
};

// The bundled package repository key is the committed file itself; reading it validates the format and any
// configured copy before the bundle refers to it.
packageRepoPublicKey();

const config = {
  $schema: "https://schema.tauri.app/config/2",
  bundle: {
    createUpdaterArtifacts: false,
    ...(process.platform === "win32" && {
      resources: {
        [`${NATIVE_HOST_BUNDLE_SOURCE}.exe`]: WINDOWS_NATIVE_HOST_RESOURCE_PATH,
        ...windowsDictationResources,
      },
    }),
    linux: {
      appimage: {
        files: {
          ...(process.platform === "linux" && appImageSystemLicenseFiles()),
          [NATIVE_HOST_INSTALL_PATH]: NATIVE_HOST_BUNDLE_SOURCE,
          ...linuxDictationFiles,
        },
      },
      deb: {
        files: {
          [PACKAGE_REPO_PUBLIC_KEY_INSTALL_PATH]: PACKAGE_REPO_PUBLIC_KEY_BUNDLE_SOURCE,
          [POLKIT_POLICY_INSTALL_PATH]: POLKIT_POLICY_BUNDLE_SOURCE,
          [SYNC_FIREWALL_HELPER_INSTALL_PATH]: SYNC_FIREWALL_HELPER_BUNDLE_SOURCE,
          [SANDBOX_HELPER_INSTALL_PATH]: SANDBOX_HELPER_BUNDLE_SOURCE,
          [PACKAGE_UPDATE_HELPER_INSTALL_PATH]: PACKAGE_UPDATE_HELPER_BUNDLE_SOURCE,
          [NATIVE_HOST_INSTALL_PATH]: NATIVE_HOST_BUNDLE_SOURCE,
          ...linuxDictationFiles,
        },
        postInstallScript: "packaging/deb/postinst",
        preRemoveScript: "packaging/deb/prerm",
        postRemoveScript: "packaging/deb/postrm",
      },
      rpm: {
        files: {
          [PACKAGE_REPO_PUBLIC_KEY_INSTALL_PATH]: PACKAGE_REPO_PUBLIC_KEY_BUNDLE_SOURCE,
          [POLKIT_POLICY_INSTALL_PATH]: POLKIT_POLICY_BUNDLE_SOURCE,
          [SYNC_FIREWALL_HELPER_INSTALL_PATH]: SYNC_FIREWALL_HELPER_BUNDLE_SOURCE,
          [SANDBOX_HELPER_INSTALL_PATH]: SANDBOX_HELPER_BUNDLE_SOURCE,
          [PACKAGE_UPDATE_HELPER_INSTALL_PATH]: PACKAGE_UPDATE_HELPER_BUNDLE_SOURCE,
          [NATIVE_HOST_INSTALL_PATH]: NATIVE_HOST_BUNDLE_SOURCE,
          ...linuxDictationFiles,
        },
        postInstallScript: "packaging/rpm/postinstall.sh",
        preRemoveScript: "packaging/rpm/preremove.sh",
        postRemoveScript: "packaging/rpm/postremove.sh",
      },
    },
  },
  plugins: {
    updater: {
      pubkey: updaterPublicKey(),
      endpoints: [updaterEndpoint()],
      windows: {
        installMode: "passive",
      },
    },
  },
};

writeFileSync(RELEASE_CONFIG_PATH, `${JSON.stringify(config, null, 2)}\n`, "utf8");
console.log(`Wrote ${path.relative(CLIENT_ROOT, RELEASE_CONFIG_PATH)}`);
