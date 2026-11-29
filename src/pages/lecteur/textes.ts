// Textes des PDF ouverts dans le lecteur, demandés au cœur une seule fois : le texte de chaque page (la
// recherche), les mots placés d'une page (la sélection, la copie et les surlignages), et l'aperçu
// d'une correction (la police du document, le nouveau texte tel qu'il sera dessiné).
import { apercuCorrection, motsPage, placesImages, textesPdf, type ApercuCorrection, type Mot, type PlaceImage } from "../../coeur";
import { pourLeCoeur, type Annotation } from "../../donnees/annotations";

const textes = new Map<string, Promise<string[]>>();
const mots = new Map<string, Promise<Mot[]>>();
const images = new Map<string, Promise<PlaceImage[]>>();
const apercus = new Map<string, Promise<ApercuCorrection>>();

/** Le texte de chaque page du PDF. */
export function textesDe(chemin: string): Promise<string[]> {
  let demande = textes.get(chemin);
  if (!demande) {
    demande = textesPdf(chemin);
    textes.set(chemin, demande);
    demande.catch(() => textes.delete(chemin));
  }
  return demande;
}

/** Oublie le texte, les mots et les aperçus d'un PDF qui a changé en mémoire (texte reconnu) : ils seront redemandés. */
export function oublierTextes(chemin: string) {
  textes.delete(chemin);
  for (const cache of [mots, images, apercus]) {
    for (const cle of [...cache.keys()]) if (cle.startsWith(`${chemin}\u0000`)) cache.delete(cle);
  }
}

/** Les mots de la page `page` (à partir de 0), avec leur place. */
export function motsDe(chemin: string, page: number): Promise<Mot[]> {
  const cle = `${chemin}\u0000${page}`;
  let demande = mots.get(cle);
  if (!demande) {
    demande = motsPage(chemin, page);
    mots.set(cle, demande);
    demande.catch(() => mots.delete(cle));
  }
  return demande;
}

/** Les images de la page `page` (à partir de 0) et leur place : le clic droit sur une photo. */
export function imagesDe(chemin: string, page: number): Promise<PlaceImage[]> {
  const cle = `${chemin}\u0000${page}`;
  let demande = images.get(cle);
  if (!demande) {
    demande = placesImages(chemin, page);
    images.set(cle, demande);
    demande.catch(() => images.delete(cle));
  }
  return demande;
}

/** Ce qui décide de l'aperçu d'une correction : le mot remplacé et le nouveau texte. */
export function cleApercu(chemin: string, correction: Annotation & { sorte: "correction" }): string {
  const { page, x, fin, ligne, taille, texte, droite } = correction;
  return [chemin, page, x, fin, ligne, taille, droite, texte].join("\u0000");
}

/** Ce que deviendra une correction : écrite dans la police du document (et son tracé), ou dans une police proche. */
export function apercuDe(chemin: string, correction: Annotation & { sorte: "correction" }): Promise<ApercuCorrection> {
  const cle = cleApercu(chemin, correction);
  let demande = apercus.get(cle);
  if (!demande) {
    demande = apercuCorrection(chemin, pourLeCoeur([correction])[0]);
    apercus.set(cle, demande);
    demande.catch(() => apercus.delete(cle));
  }
  return demande;
}
