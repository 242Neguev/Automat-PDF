// Rechercher dans des PDF : où chercher (un dossier, ou des PDF reçus), les PDF lus quelques-uns à
// la fois, le bilan, et le dossier gardé d'une fois sur l'autre.
import type { TrouvesPdf } from "../coeur";

/** Où chercher : un dossier (et ses sous-dossiers, au choix), ou des PDF choisis. */
export type Source = { sorte: "dossier"; chemin: string } | { sorte: "fichiers"; fichiers: string[] };

/**
 * Le sous-dossier où se trouve un PDF, depuis le dossier cherché (vide s'il est dans ce dossier
 * même) ; pour un PDF hors du dossier, son dossier complet.
 */
export function sousDossier(dossier: string | null, chemin: string): string {
  const separateur = chemin.includes("\\") ? "\\" : "/";
  const parties = chemin.split(/[\\/]/);
  parties.pop();
  const sien = parties.join(separateur);
  if (dossier === null) return sien;
  const base = dossier.replace(/[\\/]+$/, "");
  if (sien === base) return "";
  return sien.startsWith(base + separateur) ? sien.slice(base.length + 1) : sien;
}

/** Les PDF où il y a des passages, et les passages en tout. */
export function bilan(trouves: ReadonlyMap<string, TrouvesPdf>): { pdf: number; passages: number } {
  let passages = 0;
  for (const trouve of trouves.values()) passages += trouve.nombre;
  return { pdf: trouves.size, passages };
}

/**
 * Fait `travail` sur chaque élément, `enMemeTemps` à la fois au plus, dans l'ordre ; `arrete`, lu
 * avant chaque élément, arrête la suite (ceux déjà commencés finissent).
 */
export async function parcourir<T>(elements: readonly T[], travail: (element: T) => Promise<void>, enMemeTemps: number, arrete: () => boolean): Promise<void> {
  let suivant = 0;
  const ouvrier = async () => {
    while (!arrete() && suivant < elements.length) await travail(elements[suivant++]);
  };
  await Promise.all(Array.from({ length: Math.max(1, Math.min(enMemeTemps, elements.length)) }, ouvrier));
}

/** Les PDF reçus, sans doublon, dans l'ordre. */
export const sansDoublon = (fichiers: readonly string[]) => [...new Set(fichiers)];

const CLE = "automat-pdf.recherche-dossier";

/** Le stockage de cet ordinateur (localStorage), s'il y en a un. */
function stockageParDefaut(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** Le dernier dossier où l'on a cherché, et si ses sous-dossiers l'étaient (gardés sur cet ordinateur). */
export function dossierGarde(stockage: Pick<Storage, "getItem"> | null = stockageParDefaut()): { chemin: string; sousDossiers: boolean } | null {
  try {
    const lu: unknown = JSON.parse(stockage?.getItem(CLE) ?? "null");
    if (lu && typeof lu === "object" && "chemin" in lu && typeof lu.chemin === "string") {
      return { chemin: lu.chemin, sousDossiers: !("sousDossiers" in lu) || lu.sousDossiers !== false };
    }
  } catch {
    // Rien de gardé, ou illisible : on repart de zéro.
  }
  return null;
}

/** Garde le dossier où l'on cherche, pour la prochaine fois. */
export function garderDossier(chemin: string, sousDossiers: boolean, stockage: Pick<Storage, "setItem"> | null = stockageParDefaut()) {
  try {
    stockage?.setItem(CLE, JSON.stringify({ chemin, sousDossiers }));
  } catch {
    // Pas de place, ou stockage refusé : le dossier sera seulement redemandé.
  }
}
