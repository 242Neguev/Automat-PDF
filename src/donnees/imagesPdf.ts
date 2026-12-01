// Images du PDF (1.3.0) : celles que chaque page dessine elle-même, déplacées, redimensionnées,
// remplacées, supprimées, recadrées, pivotées ou retournées dans l'éditeur. Chaque geste ajoute à
// l'historique le nouvel état de l'image (désignée par sa page et son rang dans le PDF d'origine) ;
// le dernier compte.
import type { ImageModifiable, Quart, RetoucheImagePdf } from "../coeur";
import type { Annotation, Point, Zone } from "./annotations";

/**
 * L'état d'une image du PDF : supprimée, dans un autre cadre, remplacée par un fichier, recadrée,
 * pivotée ou retournée. Le cadre est celui de la partie que l'on voit : la partie gardée, retournée
 * puis pivotée, l'occupe tout entier.
 */
export type EtatImage = Omit<RetoucheImagePdf, "page" | "rang">;

export const ORIGINE: EtatImage = { supprimee: false, zone: null, remplacement: null, rotation: 0, miroir: false, recadrage: null };

/** La clé d'une image : sa page et son rang. */
export const cleImage = (page: number, rang: number) => `${page}:${rang}`;

/** Une image revenue à son état d'origine : rien à retoucher. */
export const estOrigine = (etat: EtatImage) =>
  !etat.supprimee && etat.zone === null && etat.remplacement === null && etat.rotation === 0 && !etat.miroir && etat.recadrage === null;

/** Le dernier état de chaque image modifiée, d'après l'historique. */
export function etatsImages(annotations: Annotation[]): Map<string, EtatImage> {
  const etats = new Map<string, EtatImage>();
  for (const annotation of annotations) {
    if (annotation.sorte !== "imagePdf") continue;
    const { supprimee, zone, remplacement, rotation, miroir, recadrage } = annotation;
    etats.set(cleImage(annotation.page, annotation.rang), { supprimee, zone, remplacement, rotation, miroir, recadrage });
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

// Recadrer, pivoter, retourner (1.3.0, étape 2). La partie gardée est notée en fractions de l'image
// entière, telle qu'elle est avant d'être retournée puis pivotée : elle suit l'image quand on la
// pivote. Le cœur fait le même calcul (images_edition.rs).

/** L'image entière, en fractions d'elle-même. */
const ENTIERE: Zone = { x: 0, y: 0, largeur: 1, hauteur: 1 };

/** Un point de l'image (fractions depuis son coin haut gauche), une fois retournée puis pivotée. */
function tourne(x: number, y: number, rotation: Quart, miroir: boolean): [number, number] {
  const m = miroir ? 1 - x : x;
  switch (rotation) {
    case 90:
      return [1 - y, m];
    case 180:
      return [1 - m, 1 - y];
    case 270:
      return [y, 1 - m];
    default:
      return [m, y];
  }
}

/** Le point d'avant : pivoté dans l'autre sens, puis retourné. */
function detourne(x: number, y: number, rotation: Quart, miroir: boolean): [number, number] {
  const [px, py] = tourne(x, y, ((360 - rotation) % 360) as Quart, false);
  return [miroir ? 1 - px : px, py];
}

/** Un rectangle de l'image (en fractions) une fois retournée puis pivotée ; `inverse` : ramené d'où il vient. */
function tourneZone(zone: Zone, rotation: Quart, miroir: boolean, inverse = false): Zone {
  const coin = inverse ? detourne : tourne;
  const [a, b] = [coin(zone.x, zone.y, rotation, miroir), coin(zone.x + zone.largeur, zone.y + zone.hauteur, rotation, miroir)];
  return { x: Math.min(a[0], b[0]), y: Math.min(a[1], b[1]), largeur: Math.abs(a[0] - b[0]), hauteur: Math.abs(a[1] - b[1]) };
}

/** Toute l'image, à quelques dix-millièmes près. */
const estEntiere = (zone: Zone) => zone.x < 1e-4 && zone.y < 1e-4 && zone.x + zone.largeur > 1 - 1e-4 && zone.y + zone.hauteur > 1 - 1e-4;

/**
 * L'image entière (retournée et pivotée) telle qu'elle s'étendrait sur la page, quand sa partie
 * gardée occupe le cadre `cadre` : ce que l'on montre pour la recadrer.
 */
export function etendue(cadre: Zone, etat: EtatImage): Zone {
  const gardee = tourneZone(etat.recadrage ?? ENTIERE, etat.rotation, etat.miroir);
  const largeur = cadre.largeur / gardee.largeur;
  const hauteur = cadre.hauteur / gardee.hauteur;
  return { x: cadre.x - gardee.x * largeur, y: cadre.y - gardee.y * hauteur, largeur, hauteur };
}

/** Le nouvel état d'une image recadrée : la partie `gardee` (sur la page) de l'image entière `entiere`. */
export function recadre(entiere: Zone, gardee: Zone, etat: EtatImage): Pick<EtatImage, "zone" | "recadrage"> {
  const affichee = {
    x: (gardee.x - entiere.x) / entiere.largeur,
    y: (gardee.y - entiere.y) / entiere.hauteur,
    largeur: gardee.largeur / entiere.largeur,
    hauteur: gardee.hauteur / entiere.hauteur,
  };
  const recadrage = tourneZone(affichee, etat.rotation, etat.miroir, true);
  return { zone: gardee, recadrage: estEntiere(recadrage) ? null : recadrage };
}

/** Un bord ou un coin de la partie gardée, que l'on tire pour recadrer. */
export type Bord = "n" | "s" | "e" | "o" | Coin;
export const BORDS: Bord[] = ["no", "n", "ne", "e", "se", "s", "so", "o"];

const borne = (valeur: number, min: number, max: number) => Math.min(Math.max(valeur, min), max);

/** La partie gardée, un bord ou un coin tiré jusqu'au point `vers`, sans sortir de l'image entière. */
export function rogne(gardee: Zone, bord: Bord, vers: Point, entiere: Zone): Zone {
  const [minL, minH] = [Math.min(TAILLE_MIN, entiere.largeur), Math.min(TAILLE_MIN, entiere.hauteur)];
  let [gauche, haut, droite, bas] = [gardee.x, gardee.y, gardee.x + gardee.largeur, gardee.y + gardee.hauteur];
  if (bord.includes("o")) gauche = borne(vers.x, entiere.x, droite - minL);
  if (bord.includes("e")) droite = borne(vers.x, gauche + minL, entiere.x + entiere.largeur);
  if (bord.includes("n")) haut = borne(vers.y, entiere.y, bas - minH);
  if (bord.includes("s")) bas = borne(vers.y, haut + minH, entiere.y + entiere.hauteur);
  return { x: gauche, y: haut, largeur: droite - gauche, hauteur: bas - haut };
}

/** La partie gardée déplacée de (dx, dy), sans sortir de l'image entière. */
export const glisse = (gardee: Zone, dx: number, dy: number, entiere: Zone): Zone => ({
  ...gardee,
  x: borne(gardee.x + dx, entiere.x, entiere.x + entiere.largeur - gardee.largeur),
  y: borne(gardee.y + dy, entiere.y, entiere.y + entiere.hauteur - gardee.hauteur),
});

/** Le nouvel état d'une image pivotée d'un quart de tour, autour du centre de son cadre. */
export function pivote(cadre: Zone, etat: EtatImage, sens: "gauche" | "droite"): Pick<EtatImage, "zone" | "rotation"> {
  const [cx, cy] = [cadre.x + cadre.largeur / 2, cadre.y + cadre.hauteur / 2];
  return {
    zone: { x: cx - cadre.hauteur / 2, y: cy - cadre.largeur / 2, largeur: cadre.hauteur, hauteur: cadre.largeur },
    rotation: ((etat.rotation + (sens === "droite" ? 90 : 270)) % 360) as Quart,
  };
}

/**
 * Le nouvel état d'une image retournée sur place, de gauche à droite ou de haut en bas : un miroir de
 * plus, et le quart de tour qu'il faut pour que l'image à l'écran soit bien retournée dans ce sens.
 */
export const retourne = (etat: EtatImage, sens: "horizontal" | "vertical"): Pick<EtatImage, "rotation" | "miroir"> => ({
  miroir: !etat.miroir,
  rotation: (((sens === "horizontal" ? 360 : 540) - etat.rotation) % 360) as Quart,
});

/** Le cadre d'une image d'une proportion donnée (largeur sur hauteur), centrée dans `cadre` sans être déformée. */
export function ajusteDans(cadre: Zone, proportion: number): Zone {
  const largeur = Math.min(cadre.largeur, cadre.hauteur * proportion);
  const hauteur = largeur / proportion;
  return { x: cadre.x + (cadre.largeur - largeur) / 2, y: cadre.y + (cadre.hauteur - hauteur) / 2, largeur, hauteur };
}
