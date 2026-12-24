#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, statSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/**
 * Writes a seeded measurement vault folder (marker and database, no assets) that a release build
 * opens as a normal vault. The seeder lives in the Tauri app's test code, so this drives its
 * ignored entry test through environment variables.
 *
 * Usage: pnpm -w run seed:vault -- <tiny | y1 | y4> <path>
 *
 * The path must be missing or an empty folder; a folder that already holds a vault or anything
 * else is refused. `GANBARU_VALIDATE_PROFILE=low-memory` builds with one Cargo job.
 */

const PROFILES = ["tiny", "y1", "y4"];
const VAULT_MARKER = "vault.json";
const ENTRY_TEST = "benchmark::seeded_vault::tests::write_seeded_vault_folder_from_the_environment";
const CARGO_JOBS = { standard: 4, "low-memory": 1 };

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

/**
 * Print the usage line with a reason and exit with a failure status.
 * @param {string} reason
 * @returns {never}
 */
function refuse(reason) {
  console.error(`seed:vault: ${reason}`);
  console.error(`Usage: pnpm -w run seed:vault -- <${PROFILES.join(" | ")}> <path>`);
  process.exit(1);
}

/**
 * The target folder as an absolute path, resolved against the folder pnpm was started from.
 * @param {string} path
 * @returns {string}
 */
function absoluteTarget(path) {
  if (isAbsolute(path)) return path;
  return resolve(process.env.INIT_CWD ?? process.cwd(), path);
}

/**
 * Refuse a target that holds a vault, holds anything else, or is not a folder.
 * @param {string} target
 */
function checkTarget(target) {
  if (!existsSync(target)) return;
  if (!statSync(target).isDirectory()) refuse(`${target} is not a folder`);
  if (existsSync(resolve(target, VAULT_MARKER))) refuse(`${target} already holds a vault`);
  if (readdirSync(target).length > 0) refuse(`${target} is not empty`);
}

/**
 * Cargo build jobs for the selected validation profile.
 * @returns {number}
 */
function cargoJobs() {
  const name = process.env.GANBARU_VALIDATE_PROFILE?.trim() || "standard";
  const jobs = CARGO_JOBS[/** @type {keyof typeof CARGO_JOBS} */ (name)];
  if (jobs === undefined) refuse(`GANBARU_VALIDATE_PROFILE=${name} is not a validation profile`);
  return jobs;
}

const args = process.argv.slice(2).filter((arg) => arg !== "--");
if (args.length !== 2) refuse("expected a profile and a path");
const [profile, path] = args;
if (!PROFILES.includes(profile)) refuse(`unknown profile ${profile}`);
const target = absoluteTarget(path);
checkTarget(target);

const result = spawnSync(
  "cargo",
  [
    "test",
    "-p",
    "ganbaru-tauri-app",
    "--lib",
    "-j",
    String(cargoJobs()),
    ENTRY_TEST,
    "--",
    "--exact",
    "--ignored",
    "--nocapture",
    "--test-threads=1",
  ],
  {
    cwd: repoRoot,
    stdio: "inherit",
    env: { ...process.env, GANBARU_SEED_PROFILE: profile, GANBARU_SEED_PATH: target },
  },
);
if (result.error) refuse(`could not start cargo: ${result.error.message}`);
process.exit(result.status ?? 1);
