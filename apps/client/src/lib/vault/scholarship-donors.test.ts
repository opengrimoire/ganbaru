import { describe, expect, it } from "vitest";
import androidCapability from "../../../src-tauri/capabilities/android.json?raw";
import desktopCapability from "../../../src-tauri/capabilities/desktop.json?raw";
import {
  filterDonors,
  groupDonorsByLetter,
  SCHOLARSHIP_ALLIES_URL,
  SCHOLARSHIP_DONATE_URL,
  SCHOLARSHIP_DONOR_WALL_URL,
  SCHOLARSHIP_DONORS,
  SCHOLARSHIP_URL,
  UNIVERSITY_RANKING_URL,
} from "./scholarship-donors";

describe("scholarship donors", () => {
  it("lists every donor once whatever the case, accents, or punctuation", () => {
    const keys = SCHOLARSHIP_DONORS.map((donor) => (
      donor.normalize("NFD").replace(/[^\p{L}\p{N}]/gu, "").toLowerCase()
    ));
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("gives each letter one group and keeps every donor", () => {
    const groups = groupDonorsByLetter(SCHOLARSHIP_DONORS);
    const letters = groups.map((group) => group.letter);
    expect(new Set(letters).size).toBe(letters.length);
    expect(groups.flatMap((group) => group.donors)).toEqual(SCHOLARSHIP_DONORS);
  });

  it("groups accented initials with their base letter", () => {
    expect(groupDonorsByLetter(["Edna", "Érica", "Franser"])).toEqual([
      { letter: "E", donors: ["Edna", "Érica"] },
      { letter: "F", donors: ["Franser"] },
    ]);
  });

  it("finds donors by any words of the name without accents or case", () => {
    const donors = ["Eric Hágsater Gartenberg", "Familia Terrazas Seyffert", "Federico Terrazas"];
    expect(filterDonors(donors, "HAGSATER")).toEqual(["Eric Hágsater Gartenberg"]);
    expect(filterDonors(donors, " terrazas  fed ")).toEqual(["Federico Terrazas"]);
    expect(filterDonors(donors, "nobody")).toEqual([]);
    expect(filterDonors(donors, "  ")).toEqual(donors);
  });

  it("keeps every link inside the desktop and Android opener scopes", () => {
    for (const url of [
      SCHOLARSHIP_URL,
      SCHOLARSHIP_DONATE_URL,
      SCHOLARSHIP_DONOR_WALL_URL,
      SCHOLARSHIP_ALLIES_URL,
      UNIVERSITY_RANKING_URL,
    ]) {
      expect(desktopCapability).toContain(`"url": "${url}"`);
      expect(androidCapability).toContain(`"url": "${url}"`);
    }
  });
});
