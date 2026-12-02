import { describe, expect, it } from "vitest";
import type { LienPdf } from "../coeur";
import { nombreDeModifications, pourLeCoeur, retouchesDe, retouchesVides, type Annotation } from "./annotations";
import { adresseEmail, adresseWeb, cibleDe, cibleProposee, liensAffiches, liensCrees, memeCible, memeSaisie, redirigerLienPdf, saisieDe, zoneDuMot } from "./liens";

const lien = (id: string, page: number | null, adresse: string | null = null): LienPdf => ({
  id,
  x: 72,
  y: 100,
  largeur: 150,
  hauteur: 20,
  destination: page === null ? null : { page, y: 40 },
  adresse,
});
const VERS_LA_PAGE_3 = lien("12 0", 2);
const VERS_LE_SITE = lien("p0-2", null, "https://exemple.com");

describe("liens", () => {
  it("prend une page web avec ou sans https://, et rien d'autre", () => {
    expect(adresseWeb(" https://www.sitech-global.com/fr?a=1&b=2 ")).toBe("https://www.sitech-global.com/fr?a=1&b=2");
    expect(adresseWeb("http://exemple.com")).toBe("http://exemple.com");
    expect(adresseWeb("exemple.com/tarifs")).toBe("https://exemple.com/tarifs");
    expect(adresseWeb("www.exemple.fr")).toBe("https://www.exemple.fr");
    expect(adresseWeb("café.fr:8080/menu")).toBe("https://café.fr:8080/menu");
    for (const refusee of ["", "exemple", "javascript:alert(1)", "file:///C:/Windows", "mailto:nom@exemple.com", "https://", "exemple.com/a b", 'exemple.com/"x'])
      expect(adresseWeb(refusee), refusee).toBeNull();
  });

  it("prend une adresse e-mail, avec ou sans mailto:", () => {
    expect(adresseEmail(" nom.prenom@exemple.com ")).toBe("mailto:nom.prenom@exemple.com");
    expect(adresseEmail("mailto:contact@sitech-global.com")).toBe("mailto:contact@sitech-global.com");
    for (const refusee of ["", "nom", "nom@exemple", "nom@@exemple.com", "nom @exemple.com", "@exemple.com"]) expect(adresseEmail(refusee), refusee).toBeNull();
  });

  it("fait une cible de la saisie, si elle est complète", () => {
    const saisie = saisieDe(null, 2);
    expect(saisie).toEqual({ genre: "page", page: 2, site: "", email: "" });
    expect(cibleDe(saisie, 5)).toEqual({ destination: { page: 1, y: null }, adresse: null });
    expect(cibleDe({ ...saisie, page: 6 }, 5)).toBeNull();
    expect(cibleDe({ ...saisie, page: 0 }, 5)).toBeNull();
    expect(cibleDe({ ...saisie, genre: "site", site: "exemple.com" }, 5)).toEqual({ destination: null, adresse: "https://exemple.com" });
    expect(cibleDe({ ...saisie, genre: "site", site: "exemple" }, 5)).toBeNull();
    expect(cibleDe({ ...saisie, genre: "email", email: "nom@exemple.com" }, 5)).toEqual({ destination: null, adresse: "mailto:nom@exemple.com" });
  });

  it("reprend la cible d'un lien existant, et voit quand rien ne change", () => {
    expect(saisieDe(VERS_LA_PAGE_3, 1)).toEqual({ genre: "page", page: 3, site: "", email: "" });
    expect(saisieDe(VERS_LE_SITE, 1)).toEqual({ genre: "site", page: 1, site: "https://exemple.com", email: "" });
    expect(saisieDe({ destination: null, adresse: "mailto:nom@exemple.com" }, 1)).toMatchObject({ genre: "email", email: "nom@exemple.com" });
    const depart = saisieDe(VERS_LA_PAGE_3, 1);
    // Le site tapé puis la page reprise : rien ne change (la hauteur visée du lien reste).
    expect(memeSaisie({ ...depart, site: "exemple.com" }, depart)).toBe(true);
    expect(memeSaisie({ ...depart, page: 4 }, depart)).toBe(false);
    expect(memeSaisie({ ...depart, genre: "site" }, depart)).toBe(false);
    expect(memeCible(VERS_LA_PAGE_3, { destination: { page: 2, y: 40 }, adresse: null })).toBe(true);
    expect(memeCible(VERS_LA_PAGE_3, { destination: { page: 2, y: null }, adresse: null })).toBe(false);
  });

  it("garde une seule étape par lien du PDF, retirée quand il revient à sa cible", () => {
    const versLeSite = { destination: null, adresse: "https://www.sitech-global.com" };
    const une = redirigerLienPdf([], VERS_LA_PAGE_3, 0, versLeSite);
    expect(une).toEqual([{ id: expect.any(String), sorte: "lienPdf", page: 0, cible: "12 0", ...versLeSite }]);
    const deux = redirigerLienPdf(une, VERS_LA_PAGE_3, 0, { destination: { page: 4, y: null }, adresse: null });
    expect(deux.filter((a) => a.sorte === "lienPdf")).toHaveLength(1);
    expect(retouchesDe(deux).liens).toEqual([{ cible: "12 0", destination: { page: 4, y: null }, adresse: null }]);
    expect(redirigerLienPdf(deux, VERS_LA_PAGE_3, 0, { destination: { page: 2, y: 40 }, adresse: null })).toEqual([]);
  });

  it("montre les liens du PDF tels que l'historique les laisse, et ceux créés", () => {
    const historique: Annotation[] = [
      { id: "a", sorte: "lienPdf", page: 0, cible: "12 0", destination: null, adresse: "mailto:nom@exemple.com" },
      { id: "b", sorte: "suppression", page: 0, cible: "p0-2" },
      { id: "c", sorte: "lien", page: 0, zone: { x: 10, y: 20, largeur: 30, hauteur: 12 }, destination: { page: 1, y: null }, adresse: null },
      { id: "d", sorte: "lien", page: 1, zone: { x: 1, y: 2, largeur: 3, hauteur: 4 }, destination: null, adresse: "https://exemple.com" },
    ];
    expect(liensAffiches([VERS_LA_PAGE_3, VERS_LE_SITE], historique)).toEqual([{ ...VERS_LA_PAGE_3, destination: null, adresse: "mailto:nom@exemple.com" }]);
    expect(liensCrees(historique, 0)).toEqual([{ id: "c", x: 10, y: 20, largeur: 30, hauteur: 12, destination: { page: 1, y: null }, adresse: null }]);
    // Un lien redirigé puis supprimé : une modification, et rien à rediriger.
    const retouches = retouchesDe([...historique, { id: "e", sorte: "suppression", page: 0, cible: "12 0" }]);
    expect(retouches.liens).toEqual([]);
    expect(retouches.supprimes).toEqual(["12 0", "p0-2"]);
    expect(nombreDeModifications([...historique, { id: "e", sorte: "suppression", page: 0, cible: "12 0" }])).toBe(4);
    expect(retouchesVides(retouchesDe(historique.slice(0, 1)))).toBe(false);
  });

  it("envoie au cœur les liens créés, et seulement ceux qui mènent quelque part", () => {
    const zone = { x: 10, y: 20, largeur: 30, hauteur: 12 };
    const annotations: Annotation[] = [
      { id: "a", sorte: "lien", page: 0, zone, destination: { page: 1, y: null }, adresse: null },
      { id: "b", sorte: "lien", page: 0, zone, destination: null, adresse: null },
      { id: "c", sorte: "lien", page: 0, zone: { ...zone, largeur: 0 }, destination: null, adresse: "https://exemple.com" },
      { id: "d", sorte: "lienPdf", page: 0, cible: "12 0", destination: null, adresse: "https://exemple.com" },
    ];
    expect(pourLeCoeur(annotations)).toEqual([{ sorte: "lien", page: 0, zone, destination: { page: 1, y: null }, adresse: null }]);
  });

  it("propose l'adresse écrite dans le texte du lien", () => {
    expect(cibleProposee("rh@eau-seche.cg")).toEqual({ destination: null, adresse: "mailto:rh@eau-seche.cg" });
    expect(cibleProposee("(jb.nkoulou@eau-seche.cg).")).toEqual({ destination: null, adresse: "mailto:jb.nkoulou@eau-seche.cg" });
    expect(cibleProposee("www.exemple.cg,")).toEqual({ destination: null, adresse: "https://www.exemple.cg" });
    expect(cibleProposee("https://exemple.cg/comptes?suivi=1")).toEqual({ destination: null, adresse: "https://exemple.cg/comptes?suivi=1" });
    for (const mot of ["Brazzaville.", "M.", "1.700.000", "fichier.pdf", "12 %", "@"]) expect(cibleProposee(mot), mot).toBeNull();
  });

  it("pose un lien sur le mot cliqué, un peu plus large", () => {
    expect(zoneDuMot({ x: 100, y: 50, longueur: 40, taille: 11 })).toEqual({ x: 99, y: 49, largeur: 42, hauteur: 13 });
  });
});
