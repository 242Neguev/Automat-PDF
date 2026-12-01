// Images du PDF (1.3.0) : celles que chaque page dessine elle-même, déplacées, redimensionnées,
// remplacées ou supprimées dans l'éditeur. Chaque geste ajoute à l'historique le nouvel état de
// l'image (désignée par sa page et son rang dans le PDF d'origine) ; le dernier compte.
import type { ImageModifiable } from "../coeur";
import type { Annotation, Point, Zone } from "./annotations";

/** L'état d'une image du PDF : supprimée, dans un autre cadre, ou remplacée par un fichier. */
export interface EtatImage {
  supprimee: boolean;
  zone: Zone | null;
  remplacement: string | null;
}

export const ORIGINE: EtatImage = { supprimee: false, zone: null, remplacement: null };

/** La clé d'une image : sa page et son rang. */
export const cleImage = (page: number, rang: number) => `${page}:${rang}`;

/** Une image revenue à son état d'origine : rien à retoucher. */
export const estOrigine = (etat: EtatImage) => !etat.supprimee && etat.zone === null && etat.remplacement === null;

/** Le dernier état de chaque image modifiée, d'après l'historique. */
export function etatsImages(annotations: Annotation[]): Map<string, EtatImage> {
  const etats = new Map<string, EtatImage>();
  for (const annotation of annotations) {
    if (annotation.sorte !== "imagePdf") continue;
    etats.set(cleImage(annotation.page, annotation.rang), { supprimee: annotation.supprimee, zone: annotation.zone, remplacement: annotation.remplacement });
  }
  return etats;
}

/** Le cadre actuel d'une image : celui que lui a donné l'éditeur, sinon celui d'origine. */
export const cadreActuel = (image: ImageModifiable, etat: EtatImage | undefined): Zone =>
  etat?.zone ?? { x: image.x, y: image.y, largeur: image.largeur, hauteur: image.hauteur };

/** Un coin du cadre, que l'on tire pour redimensionner : nord-ouest, nord-est, sud-ouest, sud-est. */
export type Coin = "no" | "ne" | "so" | "se";
export const COINS: Coin[] = ["no", "ne", "so", "se"];

/** Le cadre déplacé de (dx, dy). */
export const deplace = (zone: Zone, dx: number, dy: number): Zone => ({ ...zone, x: zone.x + dx, y: zone.y + dy });

/** Taille la plus petite d'une image, en points : assez pour la reprendre à la souris. */
export const TAILLE_MIN = 8;

/**
 * Le cadre redimensionné en tirant le coin `coin` jusqu'au point `vers`, le coin opposé fixe et les
 * proportions gardées (l'image n'est pas déformée) : le plus grand des deux agrandissements l'emporte.
 */
export function redimensionne(zone: Zone, coin: Coin, vers: Point): Zone {
  const fixe = {
    x: coin === "no" || coin === "so" ? zone.x + zone.largeur : zone.x,
    y: coin === "no" || coin === "ne" ? zone.y + zone.hauteur : zone.y,
  };
  const proportion = zone.largeur / Math.max(zone.hauteur, 1e-6);
  // Le plus grand des deux agrandissements, mais jamais plus petite que la taille minimale.
  const echelle = Math.max(
    Math.abs(vers.x - fixe.x) / Math.max(zone.largeur, 1e-6),
    Math.abs(vers.y - fixe.y) / Math.max(zone.hauteur, 1e-6),
    TAILLE_MIN / Math.max(Math.min(zone.largeur, zone.hauteur), 1e-6),
  );
  const largeur = zone.largeur * echelle;
  const hauteur = largeur / proportion;
  return {
    x: coin === "no" || coin === "so" ? fixe.x - largeur : fixe.x,
    y: coin === "no" || coin === "ne" ? fixe.y - hauteur : fixe.y,
    largeur,
    hauteur,
  };
}

/** Deux cadres pareils, au centième de point près. */
export const memeCadre = (a: Zone, b: Zone) =>
  Math.abs(a.x - b.x) < 0.01 && Math.abs(a.y - b.y) < 0.01 && Math.abs(a.largeur - b.largeur) < 0.01 && Math.abs(a.hauteur - b.hauteur) < 0.01;
