import { describe, expect, it } from "vitest";
import {
  batesDeDepart,
  contientChamp,
  continueLaSuite,
  dateDuJour,
  enTeteEnvoye,
  garderSuiteBates,
  lireSuiteBates,
  numeroBates,
  suiteApres,
  utiliseBates,
  ZONES_DE_DEPART,
} from "./marques";

const BATES = { prefixe: "DOSSIER-", chiffres: 6, suffixe: "", premier: 1 };

/** Un stockage en mémoire, comme localStorage. */
function stockage() {
  const valeurs = new Map<string, string>();
  return { getItem: (cle: string) => valeurs.get(cle) ?? null, setItem: (cle: string, valeur: string) => void valeurs.set(cle, valeur) };
}

describe("en-tête, pied de page et numéros Bates", () => {
  it("reconnaît un champ, en majuscules ou en minuscules", () => {
    expect(contientChamp("Pièce {{ bates }}", "Bates")).toBe(true);
    expect(contientChamp("{Bates}", "Bates")).toBe(false);
    expect(utiliseBates(ZONES_DE_DEPART)).toBe(false);
    expect(utiliseBates({ ...ZONES_DE_DEPART, "bas-droite": "{{BATES}}" })).toBe(true);
  });

  it("écrit les numéros Bates comme le cœur", () => {
    expect(numeroBates(BATES, 41)).toBe("DOSSIER-000041");
    expect(numeroBates({ ...BATES, chiffres: 3, suffixe: "-A" }, 1234)).toBe("DOSSIER-1234-A");
    expect(numeroBates({ ...BATES, chiffres: 40 }, 7)).toBe("DOSSIER-000000000007");
  });

  it("date du jour à la française", () => {
    expect(dateDuJour(new Date(2026, 10, 28))).toBe("28/11/2026");
    expect(dateDuJour(new Date(2027, 0, 5))).toBe("05/01/2027");
  });

  it("n'envoie que les zones écrites, et Bates s'il sert", () => {
    const reglages = { taille: 10, premier: 1, margeMm: 10 };
    const sansBates = enTeteEnvoye({ ...ZONES_DE_DEPART, "haut-gauche": "  " }, reglages, BATES, "28/11/2026");
    expect(sansBates.zones).toEqual([{ position: "bas-centre", texte: "Page {{Page}} sur {{Total}}" }]);
    expect(sansBates.bates).toBeNull();
    const avecBates = enTeteEnvoye({ ...ZONES_DE_DEPART, "bas-droite": "{{Bates}}" }, reglages, BATES, "28/11/2026");
    expect(avecBates.zones.map((zone) => zone.position)).toEqual(["bas-centre", "bas-droite"]);
    expect(avecBates.bates).toEqual(BATES);
  });

  it("garde la suite des numéros d'un PDF à l'autre", () => {
    const memoire = stockage();
    expect(lireSuiteBates(memoire)).toBeNull();
    expect(batesDeDepart(null)).toEqual({ prefixe: "", chiffres: 6, suffixe: "", premier: 1 });
    const suite = suiteApres({ ...BATES, premier: 41 }, 12, "Contrat.pdf");
    expect(suite).toMatchObject({ suivant: 53, dernier: "DOSSIER-000052", fichier: "Contrat.pdf" });
    garderSuiteBates(suite, memoire);
    const relue = lireSuiteBates(memoire);
    expect(relue).toEqual(suite);
    const depart = batesDeDepart(relue);
    expect(depart).toEqual({ prefixe: "DOSSIER-", chiffres: 6, suffixe: "", premier: 53 });
    expect(continueLaSuite(depart, relue)).toBe(true);
    expect(continueLaSuite({ ...depart, prefixe: "PIECE-" }, relue)).toBe(false);
    // Un stockage illisible ne gêne pas.
    expect(lireSuiteBates({ getItem: () => "{pas du json" })).toBeNull();
    expect(lireSuiteBates({ getItem: () => JSON.stringify({ suivant: "13" }) })).toBeNull();
  });
});
