import type { ProviderModel } from "$lib/chat/contracts";
import {
  compareVersionsDescending,
  familyMaker,
  familyModelLines,
  makerVersion,
  modelLine,
  modelMakerById,
  namesParameterCount,
  nameWords,
  newestModelOfLine,
  type ModelMaker,
  type NamedModel,
  type OfferedModel,
} from "./model-lines";

/** Model ids that route to whatever the provider decides instead of naming a model. */
const PROVIDER_ROUTE_MODEL_IDS: ReadonlySet<string> = new Set(["auto", "default"]);

/** Words of the stronger variants of a model, which come before its plain one. */
const STRONG_WORDS: ReadonlySet<string> = new Set(["pro", "max", "ultra", "large", "plus"]);
/** Words of the smaller or faster variants of a model, which come after its plain one. */
const SMALL_WORDS: ReadonlySet<string> = new Set([
  "flash", "fast", "small", "mini", "air", "turbo", "spark", "highspeed", "nano", "lite", "tiny", "micro",
]);

/** Where a model stands in its company's group, first to last. */
const PLACE = {
  /** A name the table does not know yet, on a model at least as new as every known one. */
  newName: 0,
  line: 1,
  other: 2,
  route: 3,
} as const;

interface RankedModel<Model> {
  model: Model;
  index: number;
  line: number;
  version: number[];
  tier: number;
  words: number;
  sized: boolean;
}

/** Whether `model` only routes to the model the provider picks. */
export function isProviderRoute(model: Pick<ProviderModel, "id">): boolean {
  return PROVIDER_ROUTE_MODEL_IDS.has(model.id.toLowerCase());
}

/**
 * Orders the models of one company that the provider family `familyId` serves, strongest first.
 *
 * A company that ranks its own catalog keeps that order where its own provider serves it. The models of another
 * company with known lines go line by line, each newest first, and its remaining models follow, newest first. A name
 * the table does not know leads when nothing known is newer, in the order the provider sends, since companies announce
 * new names at the top of their range far more often than below it. Companies without lines go by major version, then
 * by strength.
 *
 * @param companyId The company, or the integration for models whose company is not known, which group by brand.
 */
export function sortCompanyModels<Model extends NamedModel>(
  familyId: string,
  companyId: string,
  models: readonly Model[],
): Model[] {
  const maker = modelMakerById(companyId);
  if (maker?.ownCatalogOrder && maker.family === familyId) {
    return [...models.filter((model) => !isProviderRoute(model)), ...models.filter(isProviderRoute)];
  }
  const ranked = models.map((model, index) => rankModel(maker, model, index));
  const compare = maker?.lines ? lineOrder(maker, ranked) : brandOrder(maker, ranked);
  return ranked
    .sort((left, right) => compare(left, right) || left.index - right.index)
    .map((entry) => entry.model);
}

function rankModel<Model extends NamedModel>(maker: ModelMaker | null, model: Model, index: number): RankedModel<Model> {
  const words = nameWords(model.displayName);
  const line = maker ? modelLine(maker, model) : null;
  return {
    model,
    index,
    line: line === null ? -1 : maker?.lines?.indexOf(line) ?? -1,
    version: makerVersion(maker, model),
    tier: words.some((word) => SMALL_WORDS.has(word)) ? 2 : words.some((word) => STRONG_WORDS.has(word)) ? 0 : 1,
    words: words.length,
    sized: namesParameterCount(model),
  };
}

type RankedComparison = (left: RankedModel<NamedModel>, right: RankedModel<NamedModel>) => number;

function lineOrder(maker: ModelMaker, ranked: readonly RankedModel<NamedModel>[]): RankedComparison {
  const newest = ranked
    .filter((entry) => entry.line !== -1)
    .map((entry) => entry.version)
    .sort(compareVersionsDescending)[0] ?? null;
  const placeOf = (entry: RankedModel<NamedModel>): number => {
    if (isProviderRoute(entry.model)) return PLACE.route;
    if (entry.line !== -1) return PLACE.line;
    const secondary = entry.sized
      || entry.tier === 2
      || nameWords(entry.model.displayName).some((word) => maker.notOfLine?.includes(word));
    const current = entry.version.length === 0
      || (newest !== null && compareVersionsDescending(entry.version, newest) <= 0);
    return !secondary && current ? PLACE.newName : PLACE.other;
  };
  return (left, right) => {
    const place = placeOf(left);
    return place - placeOf(right)
      || (place === PLACE.newName ? left.index - right.index : 0)
      || left.line - right.line
      || compareVersionsDescending(left.version, right.version)
      || left.tier - right.tier
      || left.words - right.words;
  };
}

function brandOrder(maker: ModelMaker | null, ranked: readonly RankedModel<NamedModel>[]): RankedComparison {
  const brands = maker ? [] : ranked.map((entry) => brandOf(entry.model));
  // A model without a version is its company's current one, unless its name only tells a size.
  const major = (entry: RankedModel<NamedModel>): number => (
    entry.version[0] ?? (entry.sized ? -1 : Number.MAX_SAFE_INTEGER)
  );
  return (left, right) => (
    Number(isProviderRoute(left.model)) - Number(isProviderRoute(right.model))
    || (maker ? 0 : brands.indexOf(brandOf(left.model)) - brands.indexOf(brandOf(right.model)))
    || major(right) - major(left)
    || left.tier - right.tier
    || compareVersionsDescending(left.version, right.version)
  );
}

/** The brand a model name starts with, such as `glm` for `GLM-5.2`. */
function brandOf(model: NamedModel): string {
  const name = model.displayName.slice(model.displayName.lastIndexOf("/") + 1);
  return /\p{L}+/u.exec(name)?.[0].toLowerCase() ?? "";
}

/**
 * The model lines of `familyId`, strongest first: in the order its catalog `models` lists them for a company that
 * ranks its own catalog, with the lines the catalog lacks after them, else in the order of the table.
 */
export function orderedFamilyLines(familyId: string, models: readonly OfferedModel[]): readonly string[] {
  const lines = familyModelLines(familyId);
  if (!familyMaker(familyId)?.ownCatalogOrder) return lines;
  const placeOf = (line: string): number => {
    const newest = newestModelOfLine(familyId, line, models);
    return newest ? models.indexOf(newest) : models.length;
  };
  const places = new Map(lines.map((line) => [line, placeOf(line)]));
  return [...lines].sort((left, right) => (places.get(left) ?? 0) - (places.get(right) ?? 0));
}
