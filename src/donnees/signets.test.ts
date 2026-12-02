import { describe, expect, it } from "vitest";
import {
  aDesSousSignets,
  ajouterSignet,
  descendreSignet,
  desindenterSignet,
  enRetraitSignet,
  memesSignets,
  menerSignet,
  modifiables,
  monterSignet,
  ouvertsAuDepart,
  renommerSignet,
  signetCourant,
  signetsDesTitres,
  signetsVisibles,
  supprimerSignet,
  versLeCoeur,
  type SignetLu,
  type SignetModifiable,
  type SignetPlace,
} from "./signets";

const s = (niveau: number, page: number | null, ouvert = false): SignetPlace => ({ niveau, ouvert, destination: page === null ? null : { page } });
// 0 Introduction (p. 1) ; 1 Contexte (p. 2) ; 2 Détail (p. 3) ; 1 Enjeux (p. 4) ; 0 Annexe (p. 9) ; 0 Site (pas de page)
const SOMMAIRE = [s(0, 0, true), s(1, 1), s(2, 2), s(1, 3), s(0, 8), s(0, null)];

describe("signets", () => {
  it("sait lesquels ont des sous-signets, et lesquels sont dépliés au départ", () => {
    expect(SOMMAIRE.map((_, rang) => aDesSousSignets(SOMMAIRE, rang))).toEqual([true, true, false, false, false, false]);
    expect([...ouvertsAuDepart(SOMMAIRE)]).toEqual([0]);
  });

  it("ne montre que les signets dont les parents sont dépliés", () => {
    expect(signetsVisibles(SOMMAIRE, new Set())).toEqual([0, 4, 5]);
    expect(signetsVisibles(SOMMAIRE, new Set([0]))).toEqual([0, 1, 3, 4, 5]);
    expect(signetsVisibles(SOMMAIRE, new Set([0, 1]))).toEqual([0, 1, 2, 3, 4, 5]);
    expect(signetsVisibles(SOMMAIRE, new Set([1])), "Parent replié : ses petits-enfants restent cachés.").toEqual([0, 4, 5]);
  });

  it("trouve le signet de la page lue", () => {
    expect(signetCourant(SOMMAIRE, 0)).toBe(0);
    expect(signetCourant(SOMMAIRE, 2)).toBe(2);
    expect(signetCourant(SOMMAIRE, 6)).toBe(3);
    expect(signetCourant(SOMMAIRE, 20)).toBe(4);
    expect(signetCourant([s(0, 5)], 1), "Avant le premier signet : aucun.").toBeNull();
  });
});


const lu = (titre: string, niveau: number, page: number, ouvert = false): SignetLu => ({ titre, niveau, destination: { page, y: null }, adresse: null, ouvert });
// Introduction ; · Contexte ; · · Détail ; · Enjeux ; Annexe ; Site
const LUS: SignetLu[] = [lu("Introduction", 0, 0, true), lu("Contexte", 1, 1), lu("Détail", 2, 2), lu("Enjeux", 1, 3), lu("Annexe", 0, 8), { titre: "Site", niveau: 0, destination: null, adresse: "https://exemple.com", ouvert: false }];
/** Les signets en résumé : « titre/niveau ». */
const resume = (signets: SignetModifiable[]) => signets.map((s) => `${s.titre}/${s.niveau}`);

describe("signets modifiés (1.5.0)", () => {
  it("reprend les signets du PDF, et sait s'ils ont changé", () => {
    const signets = modifiables(LUS);
    expect(signets.map((s) => [s.cle, s.origine])).toEqual([["o0", 0], ["o1", 1], ["o2", 2], ["o3", 3], ["o4", 4], ["o5", 5]]);
    expect(memesSignets(signets, LUS)).toBe(true);
    expect(memesSignets(renommerSignet(signets, 1, "Le contexte"), LUS)).toBe(false);
    expect(versLeCoeur(signets)[0]).toEqual({ titre: "Introduction", niveau: 0, destination: { page: 0, y: null }, adresse: null, ouvert: true, origine: 0 });
  });

  it("ajoute un signet après un autre et ses sous-signets, à son niveau", () => {
    const signets = modifiables(LUS);
    const nouveau = { cle: "n1", titre: "Nouveau", destination: { page: 4, y: 120 }, adresse: null, ouvert: true, origine: null };
    const apres = ajouterSignet(signets, 0, nouveau);
    expect(apres.rang).toBe(4);
    expect(resume(apres.signets)).toEqual(["Introduction/0", "Contexte/1", "Détail/2", "Enjeux/1", "Nouveau/0", "Annexe/0", "Site/0"]);
    const sousSignet = ajouterSignet(signets, 1, nouveau);
    expect(resume(sousSignet.signets).slice(0, 4)).toEqual(["Introduction/0", "Contexte/1", "Détail/2", "Nouveau/1"]);
    expect(resume(ajouterSignet([], null, nouveau).signets)).toEqual(["Nouveau/0"]);
  });

  it("monte et descend un signet avec ses sous-signets, parmi ses frères", () => {
    const signets = modifiables(LUS);
    const descendu = descendreSignet(signets, 1)!;
    expect(resume(descendu.signets)).toEqual(["Introduction/0", "Enjeux/1", "Contexte/1", "Détail/2", "Annexe/0", "Site/0"]);
    expect(descendu.rang).toBe(2);
    const monte = monterSignet(signets, 4)!;
    expect(resume(monte.signets)).toEqual(["Annexe/0", "Introduction/0", "Contexte/1", "Détail/2", "Enjeux/1", "Site/0"]);
    expect(monte.rang).toBe(0);
    expect(monterSignet(signets, 1), "Le premier de ses frères ne monte pas.").toBeNull();
    expect(descendreSignet(signets, 3), "Le dernier de ses frères ne descend pas.").toBeNull();
  });

  it("met un signet en retrait sous son frère d'avant, et l'en sort", () => {
    const signets = modifiables(LUS);
    const retrait = enRetraitSignet(signets, 3)!;
    expect(resume(retrait.signets)).toEqual(["Introduction/0", "Contexte/1", "Détail/2", "Enjeux/2", "Annexe/0", "Site/0"]);
    expect(retrait.parent).toBe(1);
    expect(retrait.signets[1].ouvert, "Le nouveau parent se déplie.").toBe(true);
    expect(enRetraitSignet(signets, 0), "Le premier signet n'a pas de frère d'avant.").toBeNull();
    // Contexte sort d'Introduction avec Détail : il passe après Enjeux, au premier niveau.
    const sorti = desindenterSignet(signets, 1)!;
    expect(resume(sorti.signets)).toEqual(["Introduction/0", "Enjeux/1", "Contexte/0", "Détail/1", "Annexe/0", "Site/0"]);
    expect(sorti.rang).toBe(2);
    expect(desindenterSignet(signets, 4)).toBeNull();
  });

  it("supprime un signet avec ses sous-signets, et le mène ailleurs", () => {
    const signets = modifiables(LUS);
    expect(resume(supprimerSignet(signets, 0))).toEqual(["Annexe/0", "Site/0"]);
    const mene = menerSignet(signets, 5, { page: 2, y: 300 });
    expect(mene[5]).toMatchObject({ destination: { page: 2, y: 300 }, adresse: null });
  });

  it("fait des signets des titres du document", () => {
    const signets = signetsDesTitres([
      { titre: "Article 1", niveau: 0, page: 0, y: 240 },
      { titre: "Alinéa", niveau: 1, page: 1, y: 58 },
    ]);
    expect(signets.map((s) => [s.titre, s.niveau, s.destination, s.origine, s.ouvert])).toEqual([
      ["Article 1", 0, { page: 0, y: 240 }, null, true],
      ["Alinéa", 1, { page: 1, y: 58 }, null, true],
    ]);
    expect(new Set(signets.map((s) => s.cle)).size).toBe(2);
  });
});
