import { describe, expect, it } from "vitest";
import type { CommentairePdf } from "../coeur";
import { retouchesDe, type Annotation } from "./annotations";
import { dateLisible, datePdf, fils, garderAuteur, lireAuteur } from "./fils";

/** Un commentaire du PDF : une note par défaut. */
const commentaire = (id: string, plus: Partial<CommentairePdf> = {}): CommentairePdf => ({
  id,
  page: 0,
  sorte: "Text",
  x: 500,
  y: 122,
  largeur: 20,
  hauteur: 20,
  texte: id,
  auteur: "",
  date: null,
  couleur: null,
  reponse: false,
  parent: null,
  statut: null,
  repondable: true,
  modifiable: true,
  ...plus,
});
const reponse = (id: string, parent: string, plus: Partial<CommentairePdf> = {}) => commentaire(id, { reponse: true, parent, ...plus });

describe("fils de discussion", () => {
  it("range chaque réponse dans le fil du commentaire qu'elle prolonge", () => {
    const existants = [
      commentaire("12 0", { statut: { etat: "Rejected", auteur: "Comptabilité", date: "24/11/2026" } }),
      reponse("14 0", "12 0", { auteur: "Direction" }),
      commentaire("20 0", { sorte: "Highlight" }),
      // Une réponse à la réponse : dans le même fil.
      reponse("15 0", "14 0"),
      // Une réponse dont le commentaire n'est pas un objet du PDF : un fil à elle seule.
      reponse("p0-5", "99 0"),
    ];
    const ici: Annotation[] = [
      { id: "a", sorte: "reponse", page: 0, cible: "12 0", texte: "Merci", auteur: "Jeanne Martin", date: "D:20261201121500+01'00'" },
      { id: "b", sorte: "reponse", page: 0, cible: "15 0", texte: "Vu", auteur: "Jeanne Martin", date: "D:20261201121600+01'00'" },
      { id: "c", sorte: "statut", page: 0, cible: "20 0", etat: "Accepted", auteur: "Jeanne Martin", date: "D:20261201121700+01'00'" },
    ];
    const liste = fils(existants, ici, new Set());
    expect(liste.map((fil) => [fil.racine.id, fil.reponses.map((r) => (r.genre === "pdf" ? r.commentaire.id : r.reponse.id))])).toEqual([
      ["12 0", ["14 0", "15 0", "a", "b"]],
      ["20 0", []],
      ["p0-5", []],
    ]);
    expect(liste[0].statut).toEqual({ etat: "Rejected", auteur: "Comptabilité", date: "24/11/2026", ici: false });
    expect(liste[1].statut).toEqual({ etat: "Accepted", auteur: "Jeanne Martin", date: "01/12/2026 12:17", ici: true });
  });

  it("le dernier statut donné ici l'emporte ; « Aucun » le retire", () => {
    const existants = [commentaire("12 0", { statut: { etat: "Accepted", auteur: "Direction", date: null } })];
    const statut = (id: string, etat: "Completed" | "None"): Annotation => ({ id, sorte: "statut", page: 0, cible: "12 0", etat, auteur: "Jeanne Martin", date: "D:20261201121500Z" });
    expect(fils(existants, [statut("a", "Completed")], new Set())[0].statut?.etat).toBe("Completed");
    expect(fils(existants, [statut("a", "Completed"), statut("b", "None")], new Set())[0].statut).toBeNull();
    // « None » lu dans le PDF : pas de statut.
    expect(fils([commentaire("12 0", { statut: { etat: "None", auteur: "Direction", date: null } })], [], new Set())[0].statut).toBeNull();
  });

  it("un commentaire supprimé emporte son fil, et les réponses écrites ici", () => {
    const existants = [commentaire("12 0"), reponse("14 0", "12 0"), commentaire("20 0")];
    const ici: Annotation[] = [{ id: "a", sorte: "reponse", page: 0, cible: "12 0", texte: "Merci", auteur: "J", date: "D:20261201121500Z" }];
    expect(fils(existants, ici, new Set(["12 0", "14 0"])).map((fil) => fil.racine.id)).toEqual(["20 0"]);
    // Une réponse du PDF supprimée seule : le fil reste.
    expect(fils(existants, ici, new Set(["14 0"]))[0].reponses).toHaveLength(1);
  });

  it("envoie au cœur les réponses dans leur ordre, et seulement les statuts qui changent", () => {
    const annotations: Annotation[] = [
      { id: "a", sorte: "reponse", page: 0, cible: "12 0", texte: "Merci", auteur: "J", date: "D:20261201121500Z" },
      { id: "b", sorte: "reponse", page: 0, cible: "12 0", texte: "   ", auteur: "J", date: "D:20261201121500Z" },
      { id: "c", sorte: "reponse", page: 1, cible: "30 0", texte: "Supprimé", auteur: "J", date: "D:20261201121500Z" },
      { id: "d", sorte: "statut", page: 0, cible: "12 0", etat: "Rejected", auteur: "J", date: "D:20261201121500Z" },
      { id: "e", sorte: "statut", page: 0, cible: "12 0", etat: "Accepted", auteur: "J", date: "D:20261201121600Z" },
      // Revenu au statut qu'il avait dans le PDF : rien à écrire.
      { id: "f", sorte: "statut", page: 0, cible: "20 0", etat: "Completed", auteur: "J", date: "D:20261201121500Z" },
      // Sans statut dans le PDF, « Aucun » : rien à écrire non plus.
      { id: "g", sorte: "statut", page: 0, cible: "21 0", etat: "None", auteur: "J", date: "D:20261201121500Z" },
      { id: "h", sorte: "suppression", page: 1, cible: "30 0" },
    ];
    const retouches = retouchesDe(annotations, {}, { "20 0": "Completed" });
    expect(retouches.reponses).toEqual([{ cible: "12 0", texte: "Merci", auteur: "J", date: "D:20261201121500Z" }]);
    expect(retouches.statuts).toEqual([{ cible: "12 0", etat: "Accepted", auteur: "J", date: "D:20261201121600Z" }]);
    expect(retouches.supprimes).toEqual(["30 0"]);
  });

  it("écrit les dates comme un PDF, et pour l'utilisateur", () => {
    const date = new Date(2026, 11, 1, 12, 15, 7);
    const ecrite = datePdf(date);
    expect(ecrite).toMatch(/^D:20261201121507[+-]\d{2}'\d{2}'$/);
    expect(dateLisible(ecrite)).toBe("01/12/2026 12:15");
    expect(dateLisible("D:20261124")).toBe("24/11/2026");
    expect(dateLisible("hier")).toBeNull();
  });
});

describe("le nom de l'auteur des réponses", () => {
  it("est gardé sur l'ordinateur, sans espaces autour", () => {
    const valeurs = new Map<string, string>();
    const stockage = { getItem: (cle: string) => valeurs.get(cle) ?? null, setItem: (cle: string, valeur: string) => void valeurs.set(cle, valeur) };
    expect(lireAuteur(stockage)).toBe("");
    garderAuteur("  Jeanne Martin ", stockage);
    expect(lireAuteur(stockage)).toBe("Jeanne Martin");
    // Sans stockage (essais, navigation privée) : rien de gardé, rien de cassé.
    expect(lireAuteur(null)).toBe("");
    expect(() => garderAuteur("X", null)).not.toThrow();
  });
});
