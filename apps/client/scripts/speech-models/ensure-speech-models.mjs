#!/usr/bin/env node

import path from "node:path";
import { fileURLToPath } from "node:url";
import { ensureSpeechModels } from "./speech-models.mjs";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..");
/** The folder that development runs, packages, and the Android project read the models from. */
const MODEL_DIRECTORY = path.join(REPO_ROOT, "crates", "ganbaru-dictation", "models");

const downloaded = await ensureSpeechModels(MODEL_DIRECTORY);
if (downloaded.length > 0) console.log(`Downloaded ${downloaded.join(" and ")}`);
