import { invoke } from "@tauri-apps/api/core";
import { ensureDbUrl } from "$lib/api/db";
import { SHARED_SCOPE_KINDS, type ScopeRef, type SharedScopeKind } from "$lib/api/collaboration";
import { readProjectTaskAgent } from "$lib/api/projects";
import type { NotesPeopleLabel } from "$lib/notes/database/people";
import type { ProjectTaskAgent } from "$lib/projects/types";

/**
 * Who the People properties of a Notes data source can name: the shared space the database lives in, whose active
 * members it offers, or null for a database outside any shared space, which offers only the viewer; the agents its
 * home offers, followed by the agents its values name that the home no longer offers; and the labels of every person
 * and agent its values name.
 */
export interface NotesPeopleCandidates {
  scope: ScopeRef | null;
  /** The project the database lives in, or null outside projects. */
  projectId: string | null;
  agents: ProjectTaskAgent[];
  labels: NotesPeopleLabel[];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isSharedScopeKind(value: unknown): value is SharedScopeKind {
  return typeof value === "string" && (SHARED_SCOPE_KINDS as readonly string[]).includes(value);
}

function readScope(value: unknown, label: string): ScopeRef | null {
  if (value === null || value === undefined) return null;
  if (!isRecord(value) || !isSharedScopeKind(value.kind) || typeof value.rootKey !== "string" || value.rootKey === "") {
    throw new Error(`${label} must be a shared scope or null`);
  }
  return { kind: value.kind, rootKey: value.rootKey };
}

function readOptionalText(value: unknown, label: string): string | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "string") throw new Error(`${label} must be a string or null`);
  return value;
}

function readHue(value: unknown, label: string): number | null {
  if (value === null || value === undefined) return null;
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 359) throw new Error(`${label} must be a hue or null`);
  return value;
}

/**
 * Reads one label of a candidates answer.
 *
 * @throws {Error} When the row does not have the shape of a label.
 */
export function readNotesPeopleLabel(value: unknown, label: string): NotesPeopleLabel {
  if (!isRecord(value)) throw new Error(`${label} must be an object`);
  if (typeof value.id !== "string" || value.id === "") throw new Error(`${label}.id must be a non-empty string`);
  if (typeof value.own !== "boolean") throw new Error(`${label}.own must be a boolean`);
  return { id: value.id, name: readOptionalText(value.name, `${label}.name`), hue: readHue(value.hue, `${label}.hue`), own: value.own };
}

/**
 * Reads a candidates answer.
 *
 * @throws {Error} When the answer does not have the shape of the candidates of a data source.
 */
export function readNotesPeopleCandidates(value: unknown): NotesPeopleCandidates {
  const label = "notes_people_candidates";
  if (!isRecord(value)) throw new Error(`${label} must be an object`);
  if (!Array.isArray(value.agents)) throw new Error(`${label}.agents must be an array`);
  if (!Array.isArray(value.labels)) throw new Error(`${label}.labels must be an array`);
  return {
    scope: readScope(value.scope, `${label}.scope`),
    projectId: readOptionalText(value.projectId, `${label}.projectId`),
    agents: value.agents.map((agent, index) => readProjectTaskAgent(agent, `${label}.agents[${index}]`)),
    labels: value.labels.map((item, index) => readNotesPeopleLabel(item, `${label}.labels[${index}]`)),
  };
}

/** Reads who the People properties of data source `dataSourceId` can name. */
export async function loadNotesPeopleCandidates(dataSourceId: string): Promise<NotesPeopleCandidates> {
  const dbUrl = await ensureDbUrl();
  return readNotesPeopleCandidates(await invoke<unknown>("notes_people_candidates", { dbUrl, dataSourceId }));
}
