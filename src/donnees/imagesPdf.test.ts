import { describe, expect, it } from "vitest";
import { nombreDeModifications, retouchesDe, type Annotation } from "./annotations";
import { cadreActuel, deplace, estOrigine, etatsImages, memeCadre, ORIGINE, redimensionne, TAILLE_MIN } from "./imagesPdf";

const image = (id: string, page: number, rang: number, plus: Partial<Annotation & { sorte: "imagePdf" }> = {}): Annotation => ({
  id,
  sorte: "imagePdf",
  page,
  rang,
  supprimee: false,
  zone: null,
  remplacement: null,
  ...plus,
});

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
    ];
    const etats = etatsImages(annotations);
    expect(etats.get("0:1")).toEqual({ supprimee: true, zone, remplacement: null });
    expect(estOrigine(etats.get("0:2")!)).toBe(true);
    expect(retouchesDe(annotations).images).toEqual([
      { page: 0, rang: 1, supprimee: true, zone, remplacement: null },
      { page: 1, rang: 0, supprimee: false, zone: null, remplacement: "/logo.png" },
    ]);
    // Trois images touchées, comptées une fois chacune.
    expect(nombreDeModifications(annotations)).toBe(3);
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
});
