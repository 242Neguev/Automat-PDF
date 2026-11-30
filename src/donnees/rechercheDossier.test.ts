import { describe, expect, it } from "vitest";
import type { TrouvesPdf } from "../coeur";
import { bilan, dossierGarde, garderDossier, parcourir, sansDoublon, sousDossier } from "./rechercheDossier";

/** Un stockage en mémoire, comme localStorage. */
function stockage() {
  const valeurs = new Map<string, string>();
  return { getItem: (cle: string) => valeurs.get(cle) ?? null, setItem: (cle: string, valeur: string) => void valeurs.set(cle, valeur) };
}

const trouves = (nombre: number): TrouvesPdf => ({ pages: 3, sansTexte: false, nombre, passages: [] });

describe("rechercher dans des PDF", () => {
  it("dit dans quel sous-dossier se trouve chaque PDF", () => {
    expect(sousDossier("C:\\Contrats", "C:\\Contrats\\bail.pdf")).toBe("");
    expect(sousDossier("C:\\Contrats\\", "C:\\Contrats\\2026\\Janvier\\bail.pdf")).toBe("2026\\Janvier");
    expect(sousDossier("/Users/eau/Contrats", "/Users/eau/Contrats/2026/bail.pdf")).toBe("2026");
    // Un dossier au nom voisin n'est pas un sous-dossier.
    expect(sousDossier("/Users/eau/Contrats", "/Users/eau/Contrats-anciens/bail.pdf")).toBe("/Users/eau/Contrats-anciens");
    // Des PDF choisis un à un : leur dossier.
    expect(sousDossier(null, "C:\\Documents\\devis.pdf")).toBe("C:\\Documents");
  });

  it("fait le bilan des PDF où il y a des passages", () => {
    expect(bilan(new Map())).toEqual({ pdf: 0, passages: 0 });
    expect(bilan(new Map([["a.pdf", trouves(3)], ["b.pdf", trouves(12)]]))).toEqual({ pdf: 2, passages: 15 });
  });

  it("lit les PDF quelques-uns à la fois, et s'arrête à la demande", async () => {
    let enCours = 0;
    let auPlus = 0;
    const faits: number[] = [];
    const travail = async (n: number) => {
      enCours++;
      auPlus = Math.max(auPlus, enCours);
      await new Promise((fin) => setTimeout(fin, n % 3));
      faits.push(n);
      enCours--;
    };
    await parcourir([1, 2, 3, 4, 5, 6, 7], travail, 3, () => false);
    expect([...faits].sort()).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(auPlus).toBe(3);
    // Arrêté après le deuxième : ceux déjà commencés finissent, aucun autre ne commence.
    const arretes: number[] = [];
    await parcourir([1, 2, 3, 4, 5], async (n) => void arretes.push(n), 1, () => arretes.length >= 2);
    expect(arretes).toEqual([1, 2]);
    await parcourir([], travail, 3, () => false);
  });

  it("garde le dernier dossier d'une fois sur l'autre", () => {
    const memoire = stockage();
    expect(dossierGarde(memoire)).toBeNull();
    garderDossier("C:\\Contrats", false, memoire);
    expect(dossierGarde(memoire)).toEqual({ chemin: "C:\\Contrats", sousDossiers: false });
    garderDossier("C:\\Factures", true, memoire);
    expect(dossierGarde(memoire)).toEqual({ chemin: "C:\\Factures", sousDossiers: true });
    // Rien de lisible, ou pas de stockage : rien de gardé.
    expect(dossierGarde({ getItem: () => "{pas du json" })).toBeNull();
    expect(dossierGarde(null)).toBeNull();
    expect(sansDoublon(["a.pdf", "b.pdf", "a.pdf"])).toEqual(["a.pdf", "b.pdf"]);
  });
});
