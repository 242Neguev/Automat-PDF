import { describe, expect, it } from "vitest";
import { intercaler } from "../intercaler/ordre";
import { A4, COTE_APERCU, coteApercu, deplacer, designation, formatAffiche, insererBlanche, pivoter, plage, remplacer, type PageTravail } from "./pages";

const doc = (n: number): PageTravail[] => Array.from({ length: n }, (_, i) => ({ id: `p${i + 1}`, source: 0, page: i, rotation: 0, format: A4 }));
const ids = (pages: PageTravail[]) => pages.map((page) => page.id).join(" ");

describe("organisation des pages", () => {
  it("déplace une page à la place d'une autre", () => {
    expect(ids(deplacer(doc(5), ["p1"], "p1", "p4"))).toBe("p2 p3 p4 p1 p5");
    expect(ids(deplacer(doc(5), ["p5"], "p5", "p2"))).toBe("p1 p5 p2 p3 p4");
  });

  it("déplace un groupe de pages sélectionnées, dans leur ordre", () => {
    expect(ids(deplacer(doc(6), ["p2", "p5"], "p5", "p1"))).toBe("p2 p5 p1 p3 p4 p6");
    expect(ids(deplacer(doc(6), ["p1", "p2"], "p1", "p6"))).toBe("p3 p4 p5 p6 p1 p2");
  });

  it("tourne d'un quart de tour, dans les deux sens", () => {
    const tournees = pivoter(pivoter(doc(2), new Set(["p2"]), -1), new Set(["p1", "p2"]), 1);
    expect(tournees.map((page) => page.rotation)).toEqual([90, 0]);
    expect(pivoter(doc(1), new Set(["p1"]), -1)[0].rotation).toBe(270);
  });

  it("ajoute une page blanche après la sélection, à la taille de la page qu'elle suit", () => {
    const paysage = { largeur: 842, hauteur: 595 };
    const pages = doc(4).map((page) => (page.id === "p2" ? { ...page, format: paysage } : page.id === "p3" ? { ...page, rotation: 90 } : page));
    // Après la dernière page choisie, même éparse.
    const apresP2 = insererBlanche(pages, new Set(["p2", "p1"]), "b");
    expect(ids(apresP2)).toBe("p1 p2 b p3 p4");
    expect(apresP2[2]).toMatchObject({ blanche: true, source: -1, rotation: 0, format: paysage });
    // Une page tournée d'un quart de tour donne sa taille telle qu'elle s'affiche.
    expect(insererBlanche(pages, new Set(["p3"]), "b")[3].format).toEqual({ largeur: A4.hauteur, hauteur: A4.largeur });
    // Sans sélection : à la fin.
    expect(ids(insererBlanche(pages, new Set(), "b"))).toBe("p1 p2 p3 p4 b");
    // Rien avant elle : la taille A4.
    expect(insererBlanche([], new Set(), "b")[0].format).toEqual(A4);
    expect(formatAffiche({ ...pages[1], rotation: 270 })).toEqual({ largeur: 595, hauteur: 842 });
  });

  it("remplace les pages choisies une pour une, ou d'un bloc à la place de la première", () => {
    const nouvelles = (n: number) => Array.from({ length: n }, (_, i): PageTravail => ({ id: `n${i + 1}`, source: 1, page: i, rotation: 0, format: A4 }));
    // Autant de pages : une pour une, même éparses.
    expect(ids(remplacer(doc(5), new Set(["p4", "p2"]), nouvelles(2)))).toBe("p1 n1 p3 n2 p5");
    // Plus de pages que de pages choisies : à la place de la première.
    expect(ids(remplacer(doc(5), new Set(["p2"]), nouvelles(3)))).toBe("p1 n1 n2 n3 p3 p4 p5");
    // Moins : les autres pages choisies sont retirées.
    expect(ids(remplacer(doc(5), new Set(["p2", "p3", "p4"]), nouvelles(2)))).toBe("p1 n1 n2 p5");
    expect(ids(remplacer(doc(5), new Set(["p4", "p2"]), nouvelles(1)))).toBe("p1 n1 p3 p5");
    // Rien de choisi : rien ne change.
    const pages = doc(3);
    expect(remplacer(pages, new Set(), nouvelles(1))).toBe(pages);
  });

  it("dit les pages choisies dans une phrase", () => {
    expect(designation([4])).toBe("la page 4");
    expect(designation([5, 3, 4])).toBe("les pages 3 à 5");
    expect(designation([2, 7])).toBe("les pages 2 et 7");
    expect(designation([3, 2])).toBe("les pages 2 et 3");
    expect(designation([2, 5, 7, 9])).toBe("les pages 2, 5, 7 et 9");
    expect(designation([1, 3, 5, 7, 9])).toBe("les 5 pages sélectionnées");
  });

  it("sélectionne une plage dans les deux sens", () => {
    expect(plage(doc(5), "p4", "p2")).toEqual(["p2", "p3", "p4"]);
    expect(plage(doc(5), "inconnue", "p2")).toEqual(["p2"]);
  });

  it("réduit l'aperçu en grand pour qu'il tienne dans la fenêtre", () => {
    // Grand écran : la taille pleine.
    expect(coteApercu(1920, 1009)).toBe(COTE_APERCU);
    // Portable 1920 × 1080 à 150 %, fenêtre agrandie : 1280 × 649 pixels.
    expect(coteApercu(1280, 649)).toBe(464);
    // Plus petite fenêtre permise (900 × 460) : la hauteur décide.
    expect(coteApercu(900, 460)).toBe(294);
    // Fenêtre étroite : la largeur décide.
    expect(coteApercu(700, 1000)).toBe(490);
    expect(coteApercu(300, 200)).toBe(200);
  });
});

describe("rectos et versos intercalés", () => {
  const texte = (pages: ReturnType<typeof intercaler>) => pages.map((p) => `${p.cote[0]}${p.page + 1}`).join(" ");

  it("remet les versos scannés à l'envers dans l'ordre", () => {
    expect(texte(intercaler(3, 3, true))).toBe("r1 v3 r2 v2 r3 v1");
    expect(texte(intercaler(3, 3, false))).toBe("r1 v1 r2 v2 r3 v3");
  });

  it("ajoute à la fin les pages en trop", () => {
    expect(texte(intercaler(3, 1, false))).toBe("r1 v1 r2 r3");
    expect(texte(intercaler(1, 2, false))).toBe("r1 v1 v2");
  });
});
