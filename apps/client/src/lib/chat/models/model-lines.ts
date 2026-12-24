/**
 * How model names are read: which company makes a model, which of the company's lines it belongs to, such as Opus,
 * Luna, or Neon, which version it is, and the short name people tag it by.
 *
 * Everything a company decides about its names lives in the table `model-lines.json`, shared with the Rust twin
 * `crates/ganbaru-chat-contracts/src/model_lines.rs`. Both run the cases of `test-fixtures/chat-model-names.json`, so
 * a name reads the same on either side.
 */
import type { ModelAvailability, ModelId } from "$lib/chat/contracts";
import table from "./model-lines.json";

/** The fields of a catalog model its name is read from. */
export interface NamedModel {
  id: ModelId;
  displayName: string;
}

/** A catalog model that may have stopped being offered. */
export interface OfferedModel extends NamedModel {
  availability: ModelAvailability;
}

/** One company of the table. The Rust twin documents each field. */
export interface ModelMaker {
  id: string;
  family?: string;
  brands: readonly string[];
  lines?: readonly string[];
  futureLines?: readonly string[];
  recommended?: readonly string[];
  everyAccount?: readonly string[];
  startsOff?: readonly string[];
  /** Whether the order of the company's own catalog is its ranking, strongest first. */
  ownCatalogOrder?: boolean;
  decimalVersions?: boolean;
  versionedOnly?: boolean;
  notOfLine?: readonly string[];
}

const MAKERS: readonly ModelMaker[] = table.companies;
const SIZE_WORDS: ReadonlySet<string> = new Set(table.sizeWords);

/** The most parts a version is read with, such as 5.5.1. */
const MAX_VERSION_PARTS = 3;
/** The most digits of a version's first part; longer numbers are dates and build numbers. */
const MAX_MAJOR_DIGITS = 3;
/** The most digits of a version's later parts; longer numbers are dates and build numbers. */
const MAX_MINOR_DIGITS = 2;
/** Variant words that trade the balanced setting for speed, price, or maximum effort. */
const VARIANT_WORDS: ReadonlySet<string> = new Set([
  "fast", "max", "xhigh", "low", "thinking", "mini", "nano", "lite", "flash", "spark",
]);

function allLines(maker: ModelMaker): string[] {
  return [...maker.lines ?? [], ...maker.futureLines ?? []];
}

/** The company whose own provider family is `familyId`, or `null` for a family that serves several companies. */
export function familyMaker(familyId: string): ModelMaker | null {
  return MAKERS.find((maker) => maker.family === familyId) ?? null;
}

function isBrand(maker: ModelMaker, word: string): boolean {
  return maker.brands.some((brand) => word.startsWith(brand) && /^(?:\d|$)/u.test(word.slice(brand.length)));
}

function runsLine(maker: ModelMaker, line: string, modelWords: readonly string[], hasVersion: boolean): boolean {
  return modelWords.includes(line)
    && (hasVersion || !maker.versionedOnly)
    && !modelWords.some((word) => maker.notOfLine?.includes(word));
}

/** The lowercase alphanumeric words of `text`. */
export function nameWords(text: string): string[] {
  return text.toLowerCase().split(/[^a-z0-9]+/u).filter(Boolean);
}

/** The part of a model id after the upstream providers it is routed through. */
function ownId(modelId: string): string {
  return modelId.slice(modelId.lastIndexOf("/") + 1);
}

function wordsOf(model: NamedModel): string[] {
  return nameWords(`${ownId(model.id)} ${model.displayName}`);
}

function makerOf(native: ModelMaker | null, model: NamedModel): ModelMaker | null {
  const own = wordsOf(model);
  const branded = (names: readonly string[]) => MAKERS.find((maker) => names.some((word) => isBrand(maker, word)));
  return branded(own)
    ?? branded(nameWords(model.id))
    ?? native
    // Chemical elements are everyday words, so they name a line only next to their brand.
    ?? MAKERS.find((maker) => !maker.futureLines && own.some((word) => maker.lines?.includes(word)))
    ?? null;
}

/**
 * The company that makes `model`, which the provider family `familyId` serves: the one a brand word names, else the
 * family's own company, else the one a line word names, or `null` when nothing says.
 */
export function modelMaker(familyId: string, model: NamedModel): ModelMaker | null {
  return makerOf(familyMaker(familyId), model);
}

/** The table's company `id`, or `null` for an integration that makes no models. */
export function modelMakerById(id: string): ModelMaker | null {
  return MAKERS.find((maker) => maker.id === id) ?? null;
}

/**
 * Every model line the provider family `familyId` can offer as a built-in agent, strongest first, with the names its
 * company has yet to use last. A family that serves several companies has none.
 */
export function familyModelLines(familyId: string): readonly string[] {
  const maker = familyMaker(familyId);
  return maker ? allLines(maker) : [];
}

/** Whether `name` is a released model line of any company, ignoring case, so no person's agent can take it. */
export function isModelLineName(name: string): boolean {
  const normalized = name.trim().toLowerCase();
  return MAKERS.some((maker) => maker.lines?.includes(normalized));
}

/** Whether every account of the provider family `familyId` starts with the agent of `line`, before a catalog loads. */
export function everyAccountHasLine(familyId: string, line: string): boolean {
  return familyMaker(familyId)?.everyAccount?.includes(line) ?? false;
}

/** The line of `maker` that `model` belongs to, or `null` for a model of none. */
export function modelLine(maker: ModelMaker, model: NamedModel): string | null {
  const modelWords = wordsOf(model);
  const hasVersion = modelVersion(model, false).length > 0;
  return allLines(maker).find((line) => runsLine(maker, line, modelWords, hasVersion)) ?? null;
}

/** Whether `model`, from the catalog of `familyId`, belongs to the family's own line `line`. */
export function isFamilyLineModel(familyId: string, line: string, model: NamedModel): boolean {
  const maker = familyMaker(familyId);
  return maker !== null
    && makerOf(maker, model) === maker
    && runsLine(maker, line, wordsOf(model), modelVersion(model, false).length > 0);
}

/**
 * The newest model of `line` that `models`, the catalog of `familyId`, offers, or `null` when nothing selectable of
 * that line is left. Plain variants win over fast, low-effort, or maximum-effort ones. Dispatch makes the same choice
 * on the executing device.
 */
export function newestModelOfLine<Model extends OfferedModel>(
  familyId: string,
  line: string,
  models: readonly Model[],
): Model | null {
  const maker = familyMaker(familyId);
  if (!maker || !allLines(maker).includes(line)) return null;
  const ranked = models
    .filter((model) => (
      model.availability !== "deprecated"
      && model.availability !== "unavailable"
      && isFamilyLineModel(familyId, line, model)
    ))
    .map((model, index) => ({ model, index, version: makerVersion(maker, model), ...variantCounts(model) }))
    .sort((left, right) => compareVersionsDescending(left.version, right.version)
      || left.variants - right.variants
      || left.extra - right.extra
      || left.index - right.index);
  return ranked[0]?.model ?? null;
}

/**
 * How many words of `model` trade its balanced setting for another, and how many name neither its company, its line,
 * nor its version.
 */
function variantCounts(model: NamedModel): { variants: number; extra: number } {
  const modelWords = wordsOf(model);
  return {
    variants: modelWords.filter((word) => VARIANT_WORDS.has(word)).length,
    extra: modelWords.filter((word) => !isIdentityWord(word)).length,
  };
}

function isIdentityWord(word: string): boolean {
  return /^\d+$/u.test(word) || MAKERS.some((maker) => maker.brands.includes(word) || maker.lines?.includes(word));
}

/** The version of `model` as `maker` compares versions, or as whole numbers for an unknown maker. */
export function makerVersion(maker: ModelMaker | null, model: NamedModel): number[] {
  return modelVersion(model, maker?.decimalVersions ?? false);
}

/** Compares versions newest first. A model without a version comes after every versioned one. */
export function compareVersionsDescending(left: readonly number[], right: readonly number[]): number {
  const length = Math.max(left.length, right.length);
  for (let index = 0; index < length; index += 1) {
    const comparison = (right[index] ?? -1) - (left[index] ?? -1);
    if (comparison !== 0) return comparison;
  }
  return 0;
}

/** The version a model's name gives, else the one its id gives. */
function modelVersion(model: NamedModel, decimal: boolean): number[] {
  const version = versionIn(model.displayName, decimal);
  return version.length > 0 ? version : versionIn(ownId(model.id), decimal);
}

/**
 * The first version in `text`, such as `[5, 5]` for `claude-opus-5-5` and `[2, 1]` for `MiniMax-M2.1`. Dates, build
 * numbers, and sizes such as `35B` or `1M` are no versions. With `decimal`, the parts after the first compare as
 * decimals, so 4.20 comes before 4.7.
 */
function versionIn(text: string, decimal: boolean): number[] {
  for (const run of text.matchAll(/\d+(?:[.-]\d+)*/gu)) {
    const numbers = [...run[0].matchAll(/\d+/gu)];
    let from = 0;
    while (from < numbers.length) {
      const parts: number[] = [];
      for (const number of numbers.slice(from, from + MAX_VERSION_PARTS)) {
        const digits = number[0];
        const longest = parts.length === 0 ? MAX_MAJOR_DIGITS : MAX_MINOR_DIGITS;
        if (digits.length > longest || isSizeUnit(text, run.index + number.index + digits.length)) break;
        parts.push(decimal && parts.length > 0 && digits.length === 1 ? Number(digits) * 10 : Number(digits));
      }
      if (parts.length > 0) return parts;
      from += 1;
    }
  }
  return [];
}

/** Whether the number that ends at `end` counts parameters or tokens, as `35B`, `8x7B`, `1M`, and `200k` do. */
function isSizeUnit(text: string, end: number): boolean {
  return /^[bmkx](?![a-z])/iu.test(text.slice(end, end + 2));
}

/** Whether the name of `model` tells its size, such as `120B`, which open-weight models do. */
export function namesParameterCount(model: NamedModel): boolean {
  return /\d[bx](?![a-z])/iu.test(`${ownId(model.id)} ${model.displayName}`);
}

/** The name of the model line `line`, such as `Opus` for `opus`, as its built-in agent shows it. */
export function lineDisplayName(line: string): string {
  return line.charAt(0).toUpperCase() + line.slice(1);
}

/**
 * The short name of `model`, which the provider family `familyId` serves.
 *
 * A model of a known line is named by its line and version, without its company's brand, so `Claude Opus 5.5`,
 * `GPT-6-Luna`, and `Gemini 4 Neon` read `Opus 5.5`, `Luna 6`, and `Neon 4`; a version the name leaves out comes from
 * the id. Another OpenAI model drops `GPT` only when a name remains, so `GPT-5.3 Codex` reads `Codex 5.3` while
 * `GPT-5.4 mini` stays whole. Any other model keeps the name its company gives it.
 */
export function shortModelName(familyId: string, model: NamedModel): string {
  const displayName = /\s/u.test(model.displayName.trim()) ? model.displayName : ownId(model.displayName);
  const named = { id: model.id, displayName };
  const tokens = displayName.replaceAll("-", " ").split(/\s+/u).filter(Boolean);
  const maker = modelMaker(familyId, named);
  if (!maker) return versionLast(tokens);
  const lineName = lineModelName(maker, named, tokens);
  if (lineName) return lineName;
  return maker.id === "openai" ? openAiModelName(model.id, tokens) : versionLast(tokens);
}

function lineModelName(maker: ModelMaker, model: NamedModel, tokens: readonly string[]): string | null {
  const hasVersion = modelVersion(model, false).length > 0;
  const modelWords = wordsOf(model);
  const tokenWords = tokens.map(tokenWord);
  const line = allLines(maker).find((entry) => (
    tokenWords.includes(entry) && runsLine(maker, entry, modelWords, hasVersion)
  ));
  if (!line) return null;
  const { version, rest } = takeVersion(tokens.filter((token) => {
    const word = tokenWord(token);
    return word !== line && !maker.brands.includes(word);
  }));
  return [lineDisplayName(line), version ?? versionIn(ownId(model.id), false).join("."), ...rest]
    .filter(Boolean)
    .join(" ");
}

/** Takes the first version out of `tokens`, joining one split at its dots, such as `5 5`. */
function takeVersion(tokens: readonly string[]): { version: string | null; rest: string[] } {
  const start = tokens.findIndex((token) => isVersionToken(token) && /^\d*/u.exec(token)![0].length <= MAX_MAJOR_DIGITS);
  if (start === -1) return { version: null, rest: [...tokens] };
  let end = start + 1;
  if (!tokens[start].includes(".")) {
    while (
      end < tokens.length
      && end - start < MAX_VERSION_PARTS
      && tokens[end].length <= MAX_MINOR_DIGITS
      && /^\d+$/u.test(tokens[end])
    ) end += 1;
  }
  return { version: tokens.slice(start, end).join("."), rest: [...tokens.slice(0, start), ...tokens.slice(end)] };
}

function openAiModelName(modelId: string, tokens: readonly string[]): string {
  const unbranded = tokens[0]?.toLowerCase() === "gpt" ? tokens.slice(1) : tokens;
  const namesNothing = (rest: readonly string[]) => rest.every((token) => SIZE_WORDS.has(tokenWord(token)));
  const [first, ...afterFirst] = unbranded;
  if (first && isVersionToken(first)) {
    return namesNothing(afterFirst) ? ["GPT", ...unbranded].join(" ") : [...afterFirst, first].join(" ");
  }
  const last = unbranded.at(-1);
  const beforeLast = unbranded.slice(0, -1);
  if (last && isVersionToken(last) && namesNothing(beforeLast) && nameWords(ownId(modelId)).includes("gpt")) {
    return ["GPT", last, ...beforeLast].join(" ");
  }
  return tokens.join(" ");
}

/** `tokens` as one name, with a version that leads it moved to its end. */
function versionLast(tokens: readonly string[]): string {
  const [first, ...rest] = tokens;
  return first && isVersionToken(first) && rest.length > 0 ? [...rest, first].join(" ") : tokens.join(" ");
}

/** The lowercase word a token holds, without the punctuation around it. */
function tokenWord(token: string): string {
  return token.replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, "").toLowerCase();
}

function isVersionToken(token: string): boolean {
  return /^\d[\d.]*$/u.test(token);
}

/**
 * Whether `model` is only another way to ask for a line of `familyId`, such as the `opus` alias or a Helium without a
 * version, so the line's agent already runs it.
 */
export function isLineAlias(familyId: string, model: NamedModel): boolean {
  const lines = familyModelLines(familyId);
  return lines.includes(model.id.toLowerCase()) || lines.includes(shortModelName(familyId, model).toLowerCase());
}
