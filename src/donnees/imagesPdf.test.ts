import { describe, expect, it } from "vitest";
import { nombreDeModifications, retouchesDe, type Annotation } from "./annotations";
import {
  ajusteDans,
  cadreActuel,
  deplace,
  estOrigine,
  etatsImages,
  etendue,
  glisse,
  memeCadre,
  ORIGINE,
  pivote,
  recadre,
  redimensionne,
  retourne,
  rogne,
  TAILLE_MIN,
  type EtatImage,
} from "./imagesPdf";

const image = (id: string, page: number, rang: number, plus: Partial<EtatImage> = {}): Annotation => ({
  id,
  sorte: "imagePdf",
  page,
  rang,
  ...ORIGINE,
  ...plus,
});

/** Un cadre arrondi au centième, pour comparer sans les erreurs d'arrondi. */
const arrondi = (zone: { x: number; y: number; largeur: number; hauteur: number }) =>
  Object.fromEntries(Object.entries(zone).map(([cle, valeur]) => [cle, Math.round(valeur * 100) / 100 + 0]));

describe("images du PDF", () => {
  it("garde le dernier état de chaque image, et n'envoie au cœur que celles qui changent", () => {
    const zone = { x: 10, y: 20, largeur: 100, hauteur: 50 };
    const annotations = [
      image("a", 0, 1, { zone }),
      image("b", 0, 1, { zone, supprimee: true }),
      image("c", 1, 0, { remplacement: "/logo.png" }),
      // Remise à l'origine : plus rien à retoucher pour elle.
      image("d", 0, 2, { zone }),
      image("e", 0, 2),
      // Pivotée, puis retournée : à retoucher.
      image("f", 1, 3, { rotation: 90 }),
      image("g", 1, 4, { miroir: true }),
    ];
    const etats = etatsImages(annotations);
    expect(etats.get("0:1")).toEqual({ ...ORIGINE, supprimee: true, zone });
    expect(estOrigine(etats.get("0:2")!)).toBe(true);
    expect(estOrigine(etats.get("1:3")!)).toBe(false);
    expect(retouchesDe(annotations).images).toEqual([
      { page: 0, rang: 1, ...ORIGINE, supprimee: true, zone },
      { page: 1, rang: 0, ...ORIGINE, remplacement: "/logo.png" },
      { page: 1, rang: 3, ...ORIGINE, rotation: 90 },
      { page: 1, rang: 4, ...ORIGINE, miroir: true },
    ]);
    // Cinq images touchées, comptées une fois chacune.
    expect(nombreDeModifications(annotations)).toBe(5);
  });

  it("donne le cadre actuel : celui de l'éditeur, sinon celui d'origine", () => {
    const origine = { rang: 0, x: 1, y: 2, largeur: 3, hauteur: 4, pixels: [10, 10] as [number, number] };
    expect(cadreActuel(origine, undefined)).toEqual({ x: 1, y: 2, largeur: 3, hauteur: 4 });
    expect(cadreActuel(origine, ORIGINE)).toEqual({ x: 1, y: 2, largeur: 3, hauteur: 4 });
    expect(cadreActuel(origine, { ...ORIGINE, zone: { x: 5, y: 6, largeur: 7, hauteur: 8 } })).toEqual({ x: 5, y: 6, largeur: 7, hauteur: 8 });
  });

  it("déplace, et redimensionne par un coin sans déformer, le coin opposé fixe", () => {
    const zone = { x: 100, y: 100, largeur: 200, hauteur: 100 };
    expect(deplace(zone, 10, -20)).toEqual({ x: 110, y: 80, largeur: 200, hauteur: 100 });
    // Le coin sud-est tiré vers (500, 250) : la largeur double (le plus grand agrandissement), la hauteur suit.
    expect(redimensionne(zone, "se", { x: 500, y: 250 })).toEqual({ x: 100, y: 100, largeur: 400, hauteur: 200 });
    // Le coin nord-ouest tiré vers l'intérieur : le coin sud-est reste en place.
    const reduit = redimensionne(zone, "no", { x: 200, y: 160 });
    expect(reduit).toEqual({ x: 200, y: 150, largeur: 100, hauteur: 50 });
    expect(reduit.x + reduit.largeur).toBe(300);
    expect(reduit.y + reduit.hauteur).toBe(200);
    // Jamais plus petite que la taille minimale.
    const minuscule = redimensionne(zone, "ne", { x: 100, y: 200 });
    expect(Math.min(minuscule.largeur, minuscule.hauteur)).toBeCloseTo(TAILLE_MIN);
    expect(minuscule.largeur / minuscule.hauteur).toBeCloseTo(2);
    expect(memeCadre(zone, { ...zone, x: 100.004 })).toBe(true);
    expect(memeCadre(zone, { ...zone, x: 101 })).toBe(false);
  });

  it("montre l'image entière autour de sa partie gardée, comme le cœur la dessine", () => {
    // Les cas des essais du cœur (images_edition.rs) : la moitié droite gardée, posée en (100, 200)…
    expect(arrondi(etendue({ x: 100, y: 200, largeur: 100, hauteur: 100 }, { ...ORIGINE, recadrage: { x: 0.5, y: 0, largeur: 0.5, hauteur: 1 } }))).toEqual({
      x: 0,
      y: 200,
      largeur: 200,
      hauteur: 100,
    });
    // … et la moitié gauche gardée puis pivotée d'un quart de tour à droite : elle devient le haut.
    expect(
      arrondi(etendue({ x: 300, y: 300, largeur: 100, hauteur: 100 }, { ...ORIGINE, rotation: 90, recadrage: { x: 0, y: 0, largeur: 0.5, hauteur: 1 } })),
    ).toEqual({ x: 300, y: 300, largeur: 100, hauteur: 200 });
    // Sans recadrage, l'image entière est son cadre.
    const cadre = { x: 10, y: 20, largeur: 30, hauteur: 40 };
    expect(etendue(cadre, { ...ORIGINE, rotation: 270, miroir: true })).toEqual(cadre);
  });

  it("recadre dans tous les sens : la partie gardée suit l'image pivotée ou retournée", () => {
    const entiere = { x: 100, y: 100, largeur: 200, hauteur: 100 };
    // À l'écran, on garde le quart haut gauche de l'image affichée.
    const gardee = { x: 100, y: 100, largeur: 100, hauteur: 50 };
    for (const rotation of [0, 90, 180, 270] as const)
      for (const miroir of [false, true]) {
        const etat = { ...ORIGINE, rotation, miroir };
        const nouveau = { ...etat, ...recadre(entiere, gardee, etat) };
        expect(nouveau.zone).toEqual(gardee);
        // Le même quart de l'image, où qu'il soit avant de pivoter ou de retourner l'image…
        expect(nouveau.recadrage!.largeur * nouveau.recadrage!.hauteur).toBeCloseTo(0.25);
        // … et l'image entière autour, à la même place.
        expect(arrondi(etendue(gardee, nouveau))).toEqual(entiere);
      }
    // Sans pivoter : le quart haut gauche, tel quel ; pivotée à droite, c'était son quart bas gauche.
    expect(recadre(entiere, gardee, ORIGINE).recadrage).toEqual({ x: 0, y: 0, largeur: 0.5, hauteur: 0.5 });
    expect(recadre(entiere, gardee, { ...ORIGINE, rotation: 90 }).recadrage).toEqual({ x: 0, y: 0.5, largeur: 0.5, hauteur: 0.5 });
    // Toute l'image gardée : plus de recadrage.
    expect(recadre(entiere, entiere, { ...ORIGINE, rotation: 90 }).recadrage).toBeNull();
  });

  it("tire les bords de la partie gardée et la déplace sans sortir de l'image", () => {
    const entiere = { x: 0, y: 0, largeur: 200, hauteur: 100 };
    const gardee = { x: 50, y: 25, largeur: 100, hauteur: 50 };
    // Le bord gauche tiré au-delà de l'image s'arrête à son bord ; le haut ne bouge pas.
    expect(rogne(gardee, "o", { x: -40, y: 0 }, entiere)).toEqual({ x: 0, y: 25, largeur: 150, hauteur: 50 });
    // Le coin sud-est tiré vers l'intérieur, au-delà du coin opposé : la taille minimale reste.
    expect(rogne(gardee, "se", { x: 10, y: 10 }, entiere)).toEqual({ x: 50, y: 25, largeur: TAILLE_MIN, hauteur: TAILLE_MIN });
    expect(rogne(gardee, "n", { x: 999, y: 40 }, entiere)).toEqual({ x: 50, y: 40, largeur: 100, hauteur: 35 });
    expect(glisse(gardee, 500, -500, entiere)).toEqual({ x: 100, y: 0, largeur: 100, hauteur: 50 });
  });

  it("pivote d'un quart de tour autour du centre, et retourne dans les deux sens", () => {
    const cadre = { x: 100, y: 100, largeur: 200, hauteur: 100 };
    const droite = pivote(cadre, ORIGINE, "droite");
    expect(droite).toEqual({ zone: { x: 150, y: 50, largeur: 100, hauteur: 200 }, rotation: 90 });
    expect(pivote(droite.zone!, { ...ORIGINE, ...droite }, "gauche")).toEqual({ zone: cadre, rotation: 0 });
    expect(pivote(cadre, ORIGINE, "gauche").rotation).toBe(270);
    // Retournée deux fois de gauche à droite : comme avant. De gauche à droite puis de haut en bas : un demi-tour.
    const une = { ...ORIGINE, ...retourne(ORIGINE, "horizontal") };
    expect(une).toMatchObject({ miroir: true, rotation: 0 });
    expect(retourne(une, "horizontal")).toEqual({ miroir: false, rotation: 0 });
    expect(retourne(une, "vertical")).toEqual({ miroir: false, rotation: 180 });
    // Pivotée à droite puis retournée de gauche à droite : le miroir, puis un quart de tour à gauche.
    expect(retourne({ ...ORIGINE, rotation: 90 }, "horizontal")).toEqual({ miroir: true, rotation: 270 });
  });

  it("centre une image de remplacement dans le cadre, sans la déformer", () => {
    const cadre = { x: 0, y: 0, largeur: 60, hauteur: 60 };
    expect(ajusteDans(cadre, 3)).toEqual({ x: 0, y: 20, largeur: 60, hauteur: 20 });
    expect(ajusteDans(cadre, 0.5)).toEqual({ x: 15, y: 0, largeur: 30, hauteur: 60 });
  });
});
