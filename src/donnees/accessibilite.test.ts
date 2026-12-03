import { describe, expect, it } from "vitest";
import type { RegleAccessibilite, VerificationAccessibilite } from "../coeur";
import { textes } from "../textes";
import {
  CATEGORIES,
  descriptionsEnvoyees,
  details,
  detailsDuBilan,
  exempleLisible,
  langueDeDepart,
  langues,
  nomAccessible,
  nonDecrites,
  parCategorie,
  plages,
  resume,
} from "./accessibilite";

const t = textes.accessibilite;

/** Les 30 règles du cœur (accessibilite.rs), dans son ordre. */
const CLES = [
  "autorisation",
  "pagesEnImage",
  "balise",
  "balisesConnues",
  "ordreLecture",
  "langue",
  "titre",
  "metadonnees",
  "signets",
  "contraste",
  "contenuBalise",
  "annotationsBalisees",
  "annotationsDecrites",
  "ordreTabulation",
  "codage",
  "polices",
  "medias",
  "champsBalises",
  "descriptionsChamps",
  "figures",
  "altImbriques",
  "altSansContenu",
  "formules",
  "lignes",
  "cellules",
  "entetes",
  "regularite",
  "elementsListe",
  "etiquettesListe",
  "niveauxTitres",
];

const regle = (cle: string, categorie: RegleAccessibilite["categorie"], etat: RegleAccessibilite["etat"], plus: Partial<RegleAccessibilite> = {}): RegleAccessibilite => ({
  cle,
  categorie,
  etat,
  nombre: etat === "echec" ? 1 : 0,
  pages: [],
  exemples: [],
  ...plus,
});

const verification: VerificationAccessibilite = {
  pages: 3,
  balise: true,
  regles: [
    regle("autorisation", "document", "sansObjet"),
    regle("balise", "document", "reussi"),
    regle("ordreLecture", "document", "manuel"),
    regle("langue", "document", "echec"),
    regle("figures", "textesDeRemplacement", "echec", { nombre: 3, pages: [1, 2, 3], exemples: [] }),
    regle("formules", "textesDeRemplacement", "sansObjet"),
    regle("niveauxTitres", "titres", "echec", { pages: [2], exemples: ["H1 puis H3"] }),
    regle("lignes", "tableaux", "sansObjet"),
  ],
};

describe("vérifier l'accessibilité", () => {
  it("a un titre, une aide et un conseil pour chaque règle du cœur", () => {
    expect(Object.keys(t.regles)).toEqual(CLES);
    for (const cle of CLES) {
      const textesRegle = t.regles[cle as keyof typeof t.regles];
      expect(textesRegle.titre, cle).toBeTruthy();
      expect(textesRegle.aide, cle).toBeTruthy();
      expect(textesRegle.corriger, cle).toBeTruthy();
    }
    for (const categorie of CATEGORIES) expect(t.categories[categorie]).toBeTruthy();
  });

  it("résume la vérification", () => {
    expect(resume(verification)).toEqual({ aCorriger: 3, manuels: 1, reussies: 1, sansObjet: 3 });
    expect(t.resume.aCorriger(3)).toBe("3 règles à corriger");
    expect(t.resume.aCorriger(1)).toBe("Une règle à corriger");
  });

  it("range les règles par catégorie, celles à corriger d'abord, sans celles sans objet d'office", () => {
    expect(parCategorie(verification, false).map(({ categorie, regles }) => [categorie, regles.map((r) => r.cle)])).toEqual([
      ["document", ["langue", "ordreLecture", "balise"]],
      ["textesDeRemplacement", ["figures"]],
      ["titres", ["niveauxTitres"]],
    ]);
    // Avec les règles sans objet : le tableau revient, la permission aussi (en dernier).
    expect(parCategorie(verification, true).map(({ categorie, regles }) => [categorie, regles.map((r) => r.cle)])).toEqual([
      ["document", ["langue", "ordreLecture", "balise", "autorisation"]],
      ["textesDeRemplacement", ["figures", "formules"]],
      ["tableaux", ["lignes"]],
      ["titres", ["niveauxTitres"]],
    ]);
  });

  it("écrit les pages court", () => {
    expect(plages([1])).toBe("1");
    expect(plages([1, 2])).toBe("1, 2");
    expect(plages([5, 1, 3, 4, 8, 9])).toBe("1, 3 à 5, 8, 9");
    expect(plages([2, 2, 3, 4])).toBe("2 à 4");
  });

  it("dit les exemples en mots de tous les jours", () => {
    expect(exempleLisible("H1 puis H3")).toBe("un titre de niveau 1 puis un de niveau 3");
    expect(exempleLisible("premier titre : H2")).toBe("le premier titre est de niveau 2");
    expect(exempleLisible("2, 1")).toBe("colonnes par ligne : 2, 1");
    expect(exempleLisible("DisplayDocTitle")).toBe("le titre n'est pas montré à la place du nom du fichier");
    expect(exempleLisible("Scope")).toContain("colonne ou leur ligne");
    // Une police, une balise inconnue, un champ : tels quels.
    expect(exempleLisible("PoliceSansTable")).toBe("PoliceSansTable");
    expect(details(verification.regles[6])).toEqual(["Page 2", "Par exemple : un titre de niveau 1 puis un de niveau 3"]);
    expect(details(verification.regles[4])).toEqual(["Pages : 1 à 3"]);
  });

  it("propose la langue du PDF, ou le français", () => {
    expect(langueDeDepart(null)).toBe("fr-FR");
    expect(langueDeDepart("FR-fr")).toBe("fr-FR");
    expect(langueDeDepart("français")).toBe("fr-FR");
    expect(langueDeDepart("es-MX")).toBe("es-MX");
    expect(langues("es-MX").slice(-1)[0]).toEqual({ value: "es-MX", label: "es-MX" });
    expect(langues("fr-FR").filter((langue) => langue.value === "fr-FR")).toHaveLength(1);
    expect(langues(null).map((langue) => langue.value)).toContain("ln");
  });

  it("envoie la description de chaque image, et dit celles qui n'en ont pas", () => {
    const image = (id: string, alt: string | null = null) => ({ id, page: 0, zone: { x: 0, y: 0, largeur: 0.2, hauteur: 0.1 }, alt });
    const images = [image("p1-1"), image("p1-2"), image("p2-1", "Ancienne"), image("p3-1")];
    const saisies = { "p1-1": { texte: "  Le logo  ", decorative: false }, "p1-2": { texte: "", decorative: true }, "p3-1": { texte: "", decorative: false } };
    const envoyees = descriptionsEnvoyees(images, saisies, false);
    expect(envoyees).toEqual([
      { id: "p1-1", texte: "Le logo", decorative: false },
      { id: "p1-2", texte: "", decorative: true },
      { id: "p2-1", texte: "Ancienne", decorative: false },
      { id: "p3-1", texte: "", decorative: false },
    ]);
    expect(nonDecrites(envoyees)).toBe(1);
    // Dans un PDF déjà balisé, une image ne devient pas une décoration.
    expect(descriptionsEnvoyees(images, saisies, true)[1].decorative).toBe(false);
    expect(nomAccessible("Rapport.PDF")).toBe("Rapport - accessible.pdf");
  });

  it("dit ce qu'a fait « Rendre accessible »", () => {
    const bilan = {
      balise: true,
      titres: 3,
      paragraphes: 12,
      listes: 1,
      tableaux: 1,
      colonnes: 2,
      imagesDecrites: 1,
      imagesDecoratives: 1,
      imagesSansDescription: 0,
      decorations: 6,
      liens: 1,
      champs: 0,
      commentaires: 0,
      policesIncorporees: ["Helvetica", "Helvetica-Bold"],
      medias: 0,
      pdfua: true,
    };
    const sansDefaut: VerificationAccessibilite = { pages: 3, balise: true, regles: [regle("balise", "document", "reussi")] };
    expect(detailsDuBilan(bilan, sansDefaut)).toEqual({
      details: [
        "Balisé d'après son contenu : 3 titres, 12 paragraphes.",
        "1 liste, 1 tableau.",
        "2 pages en colonnes, lues colonne par colonne.",
        "1 image décrite, 1 décorative.",
        "6 en-têtes, pieds de page ou fonds marqués comme décoration.",
        "1 lien décrit.",
        "Polices incorporées : Helvetica, Helvetica-Bold.",
        t.rendre.details.pdfua,
      ],
      attention: false,
    });
    const avecDefaut: VerificationAccessibilite = { pages: 3, balise: true, regles: [regle("figures", "textesDeRemplacement", "echec")] };
    const { details: lignes, attention } = detailsDuBilan({ ...bilan, pdfua: false, imagesDecoratives: 0 }, avecDefaut);
    expect(attention).toBe(true);
    expect(lignes[lignes.length - 1]).toBe("Il reste une règle à corriger : voyez son rapport.");
    expect(lignes).toContain("1 image décrite.");
    expect(detailsDuBilan({ ...bilan, colonnes: 1 }, sansDefaut).details).toContain("Une page en colonnes, lue colonne par colonne.");
    expect(detailsDuBilan({ ...bilan, colonnes: 0 }, sansDefaut).details.some((ligne) => ligne.includes("colonne"))).toBe(false);
  });
});
