import { describe, expect, it } from "vitest";
import type { CoteDifference, DifferenceComparaison, RangeeComparaison, SorteDifference } from "../coeur";
import { annotationsDesDifferences, compter, court, marquesDeLaPage, nomAnnote, peuEnCommun, placer, rangeeDe, SORTES } from "./comparaison";

const cote = (texte: string, page: number, x = 72, largeur = texte ? 40 : 0): CoteDifference => ({
  texte,
  page,
  cadres: [{ page, x, y: 100, largeur, hauteur: 12 }],
});
const difference = (sorte: SorteDifference, avant: CoteDifference, apres: CoteDifference): DifferenceComparaison => ({
  sorte,
  avant,
  apres,
  contexteAvant: "",
  contexteApres: "",
});

describe("comparer deux PDF", () => {
  it("place les PDF reçus : deux d'un coup, ou un dans la place libre", () => {
    const vide = { avant: null, apres: null };
    expect(placer(["a.pdf", "b.pdf"], vide)).toEqual({ avant: "a.pdf", apres: "b.pdf" });
    expect(placer(["a.pdf"], vide)).toEqual({ avant: "a.pdf", apres: null });
    expect(placer(["b.pdf"], { avant: "a.pdf", apres: null })).toEqual({ avant: "a.pdf", apres: "b.pdf" });
    // Les deux choisies : un nouveau PDF remplace la nouvelle version.
    expect(placer(["c.pdf"], { avant: "a.pdf", apres: "b.pdf" })).toEqual({ avant: "a.pdf", apres: "c.pdf" });
    // Le même PDF une deuxième fois ne prend pas l'autre place.
    expect(placer(["a.pdf"], { avant: "a.pdf", apres: null })).toEqual({ avant: "a.pdf", apres: null });
    expect(placer([], { avant: "a.pdf", apres: "b.pdf" })).toEqual({ avant: "a.pdf", apres: "b.pdf" });
  });

  it("compte les différences de chaque sorte", () => {
    const differences = [
      difference("ajout", cote("", 0), cote("et durée", 0)),
      difference("ajout", cote("", 1), cote("bis", 1)),
      difference("modification", cote("1 200", 0), cote("1 500", 0)),
    ];
    expect(compter(differences)).toEqual({ modification: 1, ajout: 2, suppression: 0, deplacement: 0 });
    expect(SORTES).toHaveLength(4);
  });

  it("trouve les pages en regard où voir une différence", () => {
    const rangees: RangeeComparaison[] = [
      { avant: 0, apres: 0 },
      { avant: 1, apres: 1 },
      { avant: null, apres: 2 },
      { avant: 2, apres: 3 },
    ];
    // Ses deux côtés en regard.
    expect(rangeeDe({ rangees }, difference("modification", cote("800", 1), cote("850", 1)))).toBe(1);
    // Un ajout sur une page ajoutée : la page où il a son texte.
    expect(rangeeDe({ rangees }, difference("ajout", cote("", 1), cote("Article 2 bis", 2)))).toBe(2);
    // Une suppression : la page de l'ancienne version.
    expect(rangeeDe({ rangees }, difference("suppression", cote("Article 3", 2), cote("", 2)))).toBe(3);
  });

  it("pose sur chaque page les marques des sortes montrées", () => {
    const differences = [
      difference("modification", cote("800", 0), cote("850", 0)),
      difference("ajout", cote("", 0, 150), cote("et durée", 1)),
      difference("suppression", cote("chaque mois", 1), cote("", 1)),
    ];
    const toutes = new Set(SORTES);
    expect(marquesDeLaPage(differences, "avant", 0, toutes).map((marque) => [marque.rang, marque.repere, marque.texte])).toEqual([
      [0, false, "800"],
      // L'ajout, vu dans l'ancienne version : un repère, avec le texte ajouté pour l'expliquer.
      [1, true, "et durée"],
    ]);
    expect(marquesDeLaPage(differences, "apres", 1, toutes).map((marque) => [marque.rang, marque.sorte, marque.repere])).toEqual([
      [1, "ajout", false],
      [2, "suppression", true],
    ]);
    // Les ajouts cachés : leurs marques aussi.
    const sansAjouts = new Set(SORTES.filter((sorte) => sorte !== "ajout"));
    expect(marquesDeLaPage(differences, "apres", 1, sansAjouts).map((marque) => marque.rang)).toEqual([2]);
  });

  it("ne marque rien sur une version qui n'a aucun texte (un scan)", () => {
    // Tout le texte de l'ancienne version manque dans la nouvelle, numérisée : son repère n'a pas de hauteur.
    const toutRetire = difference("suppression", cote("Contrat de location", 0), { texte: "", page: 0, cadres: [{ page: 0, x: 0, y: 0, largeur: 0, hauteur: 0 }] });
    expect(marquesDeLaPage([toutRetire], "apres", 0, new Set(SORTES))).toEqual([]);
    expect(marquesDeLaPage([toutRetire], "avant", 0, new Set(SORTES))).toHaveLength(1);
  });

  it("signale chaque différence par un commentaire dans la nouvelle version", () => {
    const modifiee = difference("modification", cote("1 200", 0), {
      texte: "1 500 euros",
      page: 0,
      cadres: [
        { page: 0, x: 300, y: 100, largeur: 40, hauteur: 12 },
        { page: 1, x: 72, y: 60, largeur: 30, hauteur: 12 },
      ],
    });
    const annotations = annotationsDesDifferences([
      modifiee,
      difference("ajout", cote("", 0), cote("et durée", 0)),
      difference("suppression", cote("chaque mois", 1), cote("", 1, 200)),
      difference("deplacement", cote("Les charges", 2), cote("Les charges", 1)),
    ]);
    expect(annotations.map((annotation) => [annotation.sorte, annotation.page])).toEqual([
      // Une modification sur deux pages : un surlignage par page.
      ["surlignage", 0],
      ["surlignage", 1],
      ["surlignage", 0],
      ["note", 1],
      ["surlignage", 1],
    ]);
    const [premier, , ajout, note, deplacement] = annotations;
    expect(premier).toMatchObject({ teinte: "jaune", zones: [{ x: 300, y: 100, largeur: 40, hauteur: 12 }], extrait: "Modifié : « 1 200 » est devenu « 1 500 euros »" });
    expect(ajout).toMatchObject({ teinte: "vert", extrait: "Ajouté : « et durée »" });
    // La note, juste au-dessus de l'endroit où le texte a été supprimé.
    expect(note).toMatchObject({ x: 190, y: 80, texte: "Supprimé : « chaque mois »" });
    expect(deplacement).toMatchObject({ teinte: "bleu", extrait: "Déplacé : ce texte était à la page 3 de l'ancienne version." });
  });

  it("coupe les longs textes et nomme la version annotée", () => {
    expect(court("abc", 5)).toBe("abc");
    expect(court("un long passage", 8)).toBe("un long…");
    expect(nomAnnote("Contrat v2.PDF")).toBe("Contrat v2 - différences.pdf");
  });

  it("devine deux PDF qui ne sont pas deux versions du même document", () => {
    expect(peuEnCommun({ motsAvant: 400, motsApres: 380, motsCommuns: 350 })).toBe(false);
    expect(peuEnCommun({ motsAvant: 400, motsApres: 380, motsCommuns: 40 })).toBe(true);
    // Trop peu de mots pour en juger.
    expect(peuEnCommun({ motsAvant: 10, motsApres: 12, motsCommuns: 0 })).toBe(false);
  });
});
