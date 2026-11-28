// Pages du document en cours d'organisation : déplacements, rotations, sélection, pages blanches
// ajoutées et pages remplacées.
import type { FormatPage } from "../../coeur";

/**
 * Une page du document : la page `page` (à partir de 0) de la source `source`, tournée de
 * `rotation` degrés ; ou une page blanche ajoutée (`blanche`), qui n'a pas de source.
 */
export interface PageTravail {
  id: string;
  source: number;
  page: number;
  rotation: number;
  /** Taille de la page telle qu'elle s'affiche dans son PDF (points), sans la rotation ajoutée ici. */
  format: FormatPage;
  blanche?: boolean;
}

/** Format A4, en points : celui d'une page blanche qui n'a pas de voisine. */
export const A4: FormatPage = { largeur: 595.28, hauteur: 841.89 };

/** Taille de la page telle qu'elle s'affiche ici, rotation ajoutée comprise. */
export function formatAffiche(page: PageTravail): FormatPage {
  return page.rotation % 180 === 0 ? page.format : { largeur: page.format.hauteur, hauteur: page.format.largeur };
}

/**
 * Ajoute une page blanche (identifiant `id`) après la dernière page choisie, ou à la fin sans
 * choix ; elle a la taille de la page qu'elle suit, telle qu'elle s'affiche.
 */
export function insererBlanche(pages: PageTravail[], ids: Set<string>, id: string): PageTravail[] {
  let position = pages.length;
  for (let i = pages.length - 1; i >= 0; i--) {
    if (ids.has(pages[i].id)) {
      position = i + 1;
      break;
    }
  }
  const voisine = pages[position - 1] ?? pages[position];
  const blanche: PageTravail = { id, source: -1, page: 0, rotation: 0, format: voisine ? formatAffiche(voisine) : A4, blanche: true };
  return [...pages.slice(0, position), blanche, ...pages.slice(position)];
}

/**
 * Remplace les pages choisies par `nouvelles` : une pour une, dans l'ordre, quand il y en a
 * autant ; sinon, les nouvelles pages prennent la place de la première page choisie et les autres
 * pages choisies sont retirées.
 */
export function remplacer(pages: PageTravail[], ids: Set<string>, nouvelles: PageTravail[]): PageTravail[] {
  const premiere = pages.findIndex((page) => ids.has(page.id));
  if (premiere < 0) return pages;
  if (pages.filter((page) => ids.has(page.id)).length === nouvelles.length) {
    let suivante = 0;
    return pages.map((page) => (ids.has(page.id) ? nouvelles[suivante++] : page));
  }
  return pages.flatMap((page, i) => (i === premiere ? nouvelles : ids.has(page.id) ? [] : [page]));
}

/**
 * Les pages (positions à partir de 1) dites dans une phrase : « la page 3 », « les pages 3 et 4 »,
 * « les pages 3 à 5 », « les pages 2, 5 et 7 », au-delà de quatre pages éparses « les 9 pages
 * sélectionnées ».
 */
export function designation(positions: number[]): string {
  const numeros = [...new Set(positions)].sort((a, b) => a - b);
  const dernier = numeros[numeros.length - 1];
  if (numeros.length === 1) return `la page ${dernier}`;
  if (numeros.length > 2 && dernier - numeros[0] === numeros.length - 1) return `les pages ${numeros[0]} à ${dernier}`;
  if (numeros.length <= 4) return `les pages ${numeros.slice(0, -1).join(", ")} et ${dernier}`;
  return `les ${numeros.length} pages sélectionnées`;
}

/**
 * Déplace un groupe de pages (dans leur ordre actuel) à la place de `cible` : `actif` est la page
 * tirée à la souris ; les autres pages du groupe la suivent.
 */
export function deplacer<T extends { id: string }>(pages: T[], groupe: string[], actif: string, cible: string): T[] {
  if (actif === cible) return pages;
  const dansLeGroupe = new Set(groupe);
  const restantes = pages.filter((page) => !dansLeGroupe.has(page.id) || page.id === actif);
  const de = restantes.findIndex((page) => page.id === actif);
  const vers = restantes.findIndex((page) => page.id === cible);
  if (de < 0 || vers < 0) return pages;
  const deplacees = [...restantes];
  deplacees.splice(vers, 0, ...deplacees.splice(de, 1));
  const bloc = pages.filter((page) => dansLeGroupe.has(page.id));
  return deplacees.flatMap((page) => (page.id === actif ? bloc : [page]));
}

/** Tourne les pages choisies d'un quart de tour (1 : sens horaire, -1 : sens inverse). */
export function pivoter<T extends { id: string; rotation: number }>(pages: T[], ids: Set<string>, sens: 1 | -1): T[] {
  return pages.map((page) => (ids.has(page.id) ? { ...page, rotation: (page.rotation + 90 * sens + 360) % 360 } : page));
}

/** Côté le plus grand de l'aperçu en grand, en pixels. */
export const COTE_APERCU = 720;

/**
 * Côté du carré où s'inscrit l'aperçu en grand d'une fenêtre de `largeur` × `hauteur` pixels :
 * 720 au plus, moins sur un petit écran, pour que la fenêtre d'aperçu (titre, flèches, légende)
 * tienne entière, marges comprises (5 % de chaque côté).
 */
export function coteApercu(largeur: number, hauteur: number): number {
  return Math.max(200, Math.floor(Math.min(COTE_APERCU, hauteur * 0.9 - 120, largeur * 0.9 - 140)));
}

/** Pages comprises entre deux pages (incluses), dans l'ordre du document. */
export function plage(pages: PageTravail[], de: string, a: string): string[] {
  const debut = pages.findIndex((page) => page.id === de);
  const fin = pages.findIndex((page) => page.id === a);
  if (debut < 0 || fin < 0) return [a];
  return pages.slice(Math.min(debut, fin), Math.max(debut, fin) + 1).map((page) => page.id);
}
