/** The credits that a row of the acknowledgments opens. */
export type CreditsKind = "sounds" | "icons" | "rust" | "npm" | "other" | "scholarship";

/** What the about information dialog shows. `acknowledgments` lists the kinds of credits, and each opens its own dialog. */
export type AboutInformationKind = "license" | "acknowledgments" | CreditsKind;

/** The scholarship name, which stays in Spanish in every language. */
export const SCHOLARSHIP_NAME = "Líderes del Mañana";
