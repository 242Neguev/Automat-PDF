import { describe, expect, it } from "vitest";
import type { ChampNeuf } from "./annotations";
import { boutonSuivant, deplacer, depuisPropositions, erreurDuChamp, nomLibre, nouveauChamp, premiereErreur, redimensionner, reglages, zonePosee } from "./champsNeufs";

const A4 = { largeur: 595, hauteur: 842 };
const zone = (x: number, y: number, largeur: number, hauteur: number) => ({ x, y, largeur, hauteur });
const champ = (id: string, nom: string, genre: ChampNeuf["champ"]["genre"] = "texte", reste: Partial<ChampNeuf["champ"]> = {}): ChampNeuf => ({
  id,
  sorte: "nouveauChamp",
  page: 0,
  zone: zone(100, 100, 150, 20),
  champ: { ...reglages(genre, nom), ...reste },
});

describe("champs à créer", () => {
  it("donne des noms libres", () => {
    expect(nomLibre("Nom", [])).toBe("Nom");
    expect(nomLibre("Nom", ["Nom", "Nom 2"])).toBe("Nom 3");
    expect(nomLibre("Texte", ["Texte 1"], true)).toBe("Texte 2");
    const premier = nouveauChamp("texte", 0, zone(0, 0, 10, 10), [], ["Texte 1"]);
    expect(premier.champ.nom).toBe("Texte 2");
    expect(premier.champ.bordure).toBe(true);
    const radio = nouveauChamp("radio", 0, zone(0, 0, 12, 12), [premier], []);
    expect([radio.champ.nom, radio.champ.valeur]).toEqual(["Groupe 1", "Option 1"]);
  });

  it("pose un champ d'un clic ou en le traçant, sur la page", () => {
    // Un clic : la taille ordinaire, centrée en hauteur sur le point.
    expect(zonePosee("texte", { x: 100, y: 200 }, { x: 101, y: 201 }, A4)).toEqual(zone(100, 190, 180, 20));
    // Au bord de la page, le champ y reste.
    expect(zonePosee("texte", { x: 580, y: 838 }, { x: 580, y: 838 }, A4)).toEqual(zone(415, 822, 180, 20));
    // Tracé de droite à gauche ; une case est carrée.
    expect(zonePosee("texte", { x: 300, y: 120 }, { x: 100, y: 100 }, A4)).toEqual(zone(100, 100, 200, 20));
    expect(zonePosee("case", { x: 100, y: 100 }, { x: 120, y: 114 }, A4)).toEqual(zone(100, 100, 14, 14));
    // Trop petit : la taille minimale.
    expect(zonePosee("signature", { x: 100, y: 100 }, { x: 110, y: 105 }, A4)).toEqual(zone(100, 100, 16, 16));
  });

  it("déplace et agrandit un champ sans qu'il sorte de la page", () => {
    expect(deplacer(zone(500, 100, 150, 20), 100, -200, A4)).toEqual(zone(445, 0, 150, 20));
    expect(redimensionner(zone(100, 100, 150, 20), "se", { x: 300, y: 150 }, 10, A4)).toEqual(zone(100, 100, 200, 50));
    expect(redimensionner(zone(100, 100, 150, 20), "no", { x: 90, y: 130 }, 10, A4)).toEqual(zone(90, 110, 160, 10));
    expect(redimensionner(zone(100, 100, 150, 20), "e", { x: -50, y: 0 }, 10, A4)).toEqual(zone(100, 100, 10, 20));
  });

  it("ajoute un bouton au groupe d'un bouton radio", () => {
    const premier = champ("a", "Civilité", "radio", { valeur: "Madame" });
    const second = boutonSuivant(premier, [premier], A4);
    expect([second.champ.nom, second.champ.valeur]).toEqual(["Civilité", "Option 1"]);
    expect(second.zone).toEqual(zone(310, 100, 150, 20));
    const troisieme = boutonSuivant(premier, [premier, second], A4);
    expect(troisieme.champ.valeur).toBe("Option 2");
    // Plus de place à droite : dessous.
    expect(troisieme.zone).toEqual(zone(100, 130, 150, 20));
  });

  it("reprend les champs proposés, sans cadre, sans doublon", () => {
    const deja = champ("a", "Nom");
    const propositions = [
      { page: 0, x: 102, y: 101, largeur: 148, hauteur: 18, sorte: "texte" as const, nom: "Nom", multiligne: false },
      { page: 0, x: 100, y: 300, largeur: 300, hauteur: 80, sorte: "texte" as const, nom: "Nom", multiligne: true },
      { page: 1, x: 72, y: 600, largeur: 10, hauteur: 10, sorte: "case" as const, nom: "Oui", multiligne: false },
    ];
    const ajoutes = depuisPropositions(propositions, [deja], ["Oui"]);
    expect(ajoutes.map((c) => [c.page, c.champ.nom, c.champ.genre, c.champ.multiligne, c.champ.bordure])).toEqual([
      [0, "Nom 2", "texte", true, false],
      [1, "Oui 2", "case", false, false],
    ]);
  });

  it("dit ce qui empêche d'enregistrer", () => {
    const nom = champ("a", "Nom");
    const homonyme = champ("b", " Nom ");
    expect(erreurDuChamp(champ("c", "  "), [], [])).toBe("nomVide");
    expect(erreurDuChamp(homonyme, [nom, homonyme], [])).toBe("nomPris");
    expect(erreurDuChamp(champ("c", "Salarie.Nom"), [], ["Salarie.Nom"])).toBe("nomPris");
    // Les boutons radio d'un groupe partagent leur nom, pas leur valeur.
    const madame = champ("m", "Civilité", "radio", { valeur: "Madame" });
    const monsieur = champ("n", "Civilité", "radio", { valeur: "Monsieur" });
    expect(erreurDuChamp(monsieur, [madame, monsieur], [])).toBeNull();
    expect(erreurDuChamp({ ...monsieur, champ: { ...monsieur.champ, valeur: "Madame" } }, [madame, monsieur], [])).toBe("valeurPrise");
    expect(erreurDuChamp(champ("v", "Ville", "liste", { options: [" ", ""] }), [], [])).toBe("sansOptions");
    expect(premiereErreur([nom, champ("v", "Ville", "liste")], [])).toEqual({ champ: champ("v", "Ville", "liste"), erreur: "sansOptions" });
    expect(premiereErreur([nom], [])).toBeNull();
  });
});
