import { describe, expect, it } from "vitest";
import type { PoidsPdf } from "../coeur";
import { auNiveau, comparaison, enPourcent, memesReglages, REGLAGES, reglagesAvances } from "./compression";

const poids = (parts: [PoidsPdf["parts"][number]["sorte"], number][]): PoidsPdf => ({
  total: parts.reduce((somme, [, octets]) => somme + octets, 0),
  parts: parts.map(([sorte, octets]) => ({ sorte, octets, nombre: 0 })),
  images: [],
  polices: [],
  signe: false,
  pdfa: null,
  versions: 1,
});

describe("compression", () => {
  it("a les réglages des niveaux du cœur", () => {
    expect([REGLAGES.legere, REGLAGES.moyenne, REGLAGES.forte].map((r) => [r.ppp, r.qualite])).toEqual([
      [300, 85],
      [200, 72],
      [150, 60],
    ]);
    for (const reglages of Object.values(REGLAGES)) {
      expect(reglages).toMatchObject({ images: true, vignettes: true, donneesPrivees: true, metadonnees: false, piecesJointes: false, balises: false });
    }
  });

  it("garde ce que l'on retire quand le niveau change", () => {
    const choisis = { ...REGLAGES.moyenne, images: false, ppp: 72, piecesJointes: true };
    expect(auNiveau("forte", choisis)).toEqual({ ...REGLAGES.forte, piecesJointes: true });
    expect(memesReglages(auNiveau("legere", REGLAGES.moyenne), REGLAGES.legere)).toBe(true);
  });

  it("n'envoie les réglages que s'ils ne sont pas ceux du niveau", () => {
    expect(reglagesAvances("moyenne", REGLAGES.moyenne)).toBeNull();
    const choisis = { ...REGLAGES.moyenne, qualite: 40 };
    expect(reglagesAvances("moyenne", choisis)).toEqual(choisis);
    expect(reglagesAvances("forte", REGLAGES.moyenne)).toEqual(REGLAGES.moyenne);
  });

  it("dit la part de chaque sorte", () => {
    expect(enPourcent(424, 1000)).toBe("42 %");
    expect(enPourcent(3, 1000)).toBe("< 1 %");
    expect(enPourcent(0, 1000)).toBe("0 %");
    expect(enPourcent(5, 0)).toBe("0 %");
  });

  it("compare avant et après, de la sorte la plus allégée à la moins allégée", () => {
    const avant = poids([
      ["images", 800_000],
      ["polices", 100_000],
      ["piecesJointes", 5_000],
      ["pages", 90_000],
      ["structure", 5_000],
    ]);
    const apres = poids([
      ["images", 200_000],
      ["polices", 100_000],
      ["pages", 30_000],
      ["structure", 4_500],
    ]);
    // La structure change de moins de 1 % du fichier : laissée de côté ; la pièce jointe, retirée, est gardée.
    expect(comparaison(avant, apres)).toEqual([
      { sorte: "images", avant: 800_000, apres: 200_000 },
      { sorte: "pages", avant: 90_000, apres: 30_000 },
      { sorte: "piecesJointes", avant: 5_000, apres: 0 },
    ]);
    expect(comparaison(avant, avant)).toEqual([]);
  });
});
