import { describe, expect, it } from "vitest";
import type { InventaireInformations } from "../coeur";
import { aFaire, bilan, choixDeDepart, nombre, nomNettoye, presentes } from "./informations";

const VIDE: InventaireInformations = {
  informations: [],
  auteursCommentaires: [],
  metadonnees: 0,
  piecesJointes: [],
  scripts: 0,
  calquesMasques: [],
  donneesPrivees: 0,
  commentaires: 0,
  liensInternet: 0,
  signets: 0,
  versions: 1,
  signe: false,
};

const PLEIN: InventaireInformations = {
  ...VIDE,
  informations: [
    { champ: "Auteur", valeur: "Jean Dupont" },
    { champ: "Créé avec", valeur: "Microsoft Word" },
  ],
  auteursCommentaires: ["Marie Okemba"],
  metadonnees: 2,
  piecesJointes: [{ nom: "budget.xlsx", taille: 19 }],
  scripts: 3,
  calquesMasques: ["Notes internes"],
  donneesPrivees: 1,
  commentaires: 4,
  liensInternet: 2,
  signets: 12,
  versions: 3,
};

describe("informations cachées", () => {
  it("compte chaque sorte ; les informations du document avec les auteurs des commentaires et les métadonnées", () => {
    expect(nombre(PLEIN, "informations")).toBe(5);
    expect(nombre(PLEIN, "piecesJointes")).toBe(1);
    expect(nombre(PLEIN, "calquesMasques")).toBe(1);
    expect(nombre(PLEIN, "signets")).toBe(12);
    expect(presentes(VIDE)).toEqual([]);
    expect(presentes({ ...VIDE, metadonnees: 1, signets: 2 })).toEqual(["informations", "signets"]);
  });

  it("retire d'office ce qui ne se voit pas ; commentaires, liens et signets restent, sauf choix", () => {
    expect(choixDeDepart(PLEIN)).toEqual({
      informations: true,
      piecesJointes: true,
      scripts: true,
      calquesMasques: true,
      donneesPrivees: true,
      commentaires: false,
      liensInternet: false,
      signets: false,
    });
    expect(choixDeDepart({ ...VIDE, scripts: 1 })).toMatchObject({ informations: false, scripts: true });
  });

  it("n'a rien à faire sans rien de coché ni d'anciennes versions", () => {
    const rien = choixDeDepart(VIDE);
    expect(aFaire(VIDE, rien)).toBe(false);
    expect(aFaire({ ...VIDE, versions: 2 }, rien)).toBe(true);
    expect(aFaire({ ...VIDE, signets: 3 }, { ...rien, signets: true })).toBe(true);
    expect(aFaire({ ...VIDE, signets: 3 }, rien)).toBe(false);
  });

  it("dit ce qui est parti, ce qui reste d'une sorte choisie, et les anciennes versions effacées", () => {
    const choix = choixDeDepart(PLEIN);
    const apres = { ...PLEIN, informations: [], auteursCommentaires: [], metadonnees: 0, piecesJointes: [], scripts: 0, donneesPrivees: 0, versions: 1 };
    expect(bilan(PLEIN, apres, choix)).toEqual({
      retirees: [
        { sorte: "informations", nombre: 5 },
        { sorte: "piecesJointes", nombre: 1 },
        { sorte: "scripts", nombre: 3 },
        { sorte: "donneesPrivees", nombre: 1 },
      ],
      restantes: [{ sorte: "calquesMasques", nombre: 1 }],
      versions: 3,
    });
  });

  it("nomme le PDF nettoyé", () => {
    expect(nomNettoye("Rapport annuel.pdf")).toBe("Rapport annuel - nettoyé.pdf");
    expect(nomNettoye("Devis.PDF")).toBe("Devis - nettoyé.pdf");
  });
});
