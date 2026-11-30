import { describe, expect, it } from "vitest";
import { ajouter, dernierFait, erreurDePlages, regleDePages, suiteApresLot } from "./lot";

describe("traitement par lot", () => {
  it("ajoute des PDF à la liste sans doublon, dans l'ordre", () => {
    expect(ajouter([], ["C:\\a.pdf", "C:\\b.pdf"])).toEqual(["C:\\a.pdf", "C:\\b.pdf"]);
    expect(ajouter(["C:\\a.pdf"], ["C:\\A.PDF", "C:\\c.pdf", "C:\\c.pdf"])).toEqual(["C:\\a.pdf", "C:\\c.pdf"]);
  });

  it("vérifie les pages écrites sans connaître le nombre de pages de chaque PDF", () => {
    expect(erreurDePlages("1-3, 5; 8-")).toBeNull();
    expect(erreurDePlages("-2")).toBeNull();
    expect(erreurDePlages("")).toContain("au moins une page");
    expect(erreurDePlages("2-a")).toContain("« 2-a »");
    expect(erreurDePlages("-")).toContain("« - »");
    expect(erreurDePlages("5-2")).toContain("« 5-2 »");
    expect(erreurDePlages("0")).toContain("« 0 »");
  });

  it("donne la règle des pages à marquer dans chaque PDF", () => {
    expect(regleDePages("toutes", "")).toEqual({ regle: { sorte: "toutes" } });
    expect(regleDePages("sauf-premiere", "")).toEqual({ regle: { sorte: "sauf-premiere" } });
    expect(regleDePages("certaines", "2-")).toEqual({ regle: { sorte: "plages", texte: "2-" } });
    expect(regleDePages("certaines", "deux")).toHaveProperty("erreur");
  });

  it("trouve le dernier PDF traité, sans ceux en échec", () => {
    expect(dernierFait(["a.pdf", "b.pdf", "c.pdf"], [{ rang: 2 }])).toBe("b.pdf");
    expect(dernierFait(["a.pdf", "b.pdf"], [])).toBe("b.pdf");
    expect(dernierFait(["a.pdf"], [{ rang: 0 }])).toBeNull();
  });

  it("garde la suite des numéros Bates après un lot", () => {
    const bates = { prefixe: "DOSSIER-", chiffres: 6, suffixe: "", premier: 41 };
    expect(suiteApresLot(bates, [41, 45], "Pièce 2.pdf")).toEqual({ prefixe: "DOSSIER-", chiffres: 6, suffixe: "", suivant: 46, fichier: "Pièce 2.pdf", dernier: "DOSSIER-000045" });
  });
});
