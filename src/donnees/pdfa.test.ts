import { describe, expect, it } from "vitest";
import type { ExamenPdfa } from "../coeur";
import { aSurveiller, changements, normeChoisie } from "./pdfa";

const SIMPLE: ExamenPdfa = {
  norme: "PDF/A-2b",
  declare: null,
  policesIncorporees: [],
  policesAbsentes: [],
  pagesEnImage: [],
  piecesJointes: [],
  piecesJointesGardees: false,
  actionsRetirees: 0,
  annotationsRetirees: 0,
  signe: false,
  restrictionsRetirees: false,
  couleursCmjn: false,
};

describe("archiver en PDF/A", () => {
  it("garde les pièces jointes en PDF/A-3b, et seulement s'il y en a", () => {
    expect(normeChoisie(SIMPLE, true)).toBe("PDF/A-2b");
    const avecPieces = { ...SIMPLE, piecesJointes: ["facture.xml"] };
    expect(normeChoisie(avecPieces, false)).toBe("PDF/A-2b");
    expect(normeChoisie(avecPieces, true)).toBe("PDF/A-3b");
  });

  it("dit ce qui change, ce qui demande de l'attention d'abord", () => {
    expect(changements(SIMPLE, false)).toEqual([]);
    const examen: ExamenPdfa = {
      ...SIMPLE,
      policesIncorporees: ["Arial", "Helvetica"],
      policesAbsentes: ["Calibri"],
      pagesEnImage: [2, 3],
      piecesJointes: ["facture.xml"],
      actionsRetirees: 2,
      annotationsRetirees: 1,
      restrictionsRetirees: true,
      couleursCmjn: true,
    };
    const liste = changements(examen, false);
    expect(liste.map((c) => c.sorte)).toEqual(["absentes", "piecesJointes", "polices", "actions", "annotations", "restrictions", "cmjn"]);
    expect(liste[0]).toEqual({ sorte: "absentes", polices: ["Calibri"], pages: [2, 3] });
    expect(liste.filter(aSurveiller).map((c) => c.sorte)).toEqual(["absentes", "piecesJointes"]);
    // Gardées, les pièces jointes ne sont plus à surveiller.
    expect(changements(examen, true).filter(aSurveiller).map((c) => c.sorte)).toEqual(["absentes"]);
  });
});
