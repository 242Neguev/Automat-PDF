// Créer un formulaire (1.0.0) : les champs à créer, posés dans le lecteur en mode « Formulaire » ;
// leurs noms (libres, et celui d'un groupe de boutons radio), leurs places sur la page, les champs
// proposés par le cœur, et ce qui empêche d'enregistrer (un nom pris, une liste sans option).
import type { ChampPropose, FormatPage } from "../coeur";
import { nouvelId, type ChampNeuf, type GenreChamp, type Point, type ReglagesChamp, type Zone } from "./annotations";

/** Taille d'un champ posé d'un clic, en points. */
export const TAILLES: Record<GenreChamp, { largeur: number; hauteur: number }> = {
  texte: { largeur: 180, hauteur: 20 },
  case: { largeur: 12, hauteur: 12 },
  radio: { largeur: 12, hauteur: 12 },
  liste: { largeur: 150, hauteur: 20 },
  signature: { largeur: 180, hauteur: 50 },
};

/** Côté d'un champ, au moins, en points. */
export const COTE_MIN: Record<GenreChamp, number> = { texte: 10, case: 6, radio: 6, liste: 10, signature: 16 };

/** Le début du nom d'un nouveau champ de chaque sorte (« Texte 1 », « Groupe 1 »…). */
const BASES: Record<GenreChamp, string> = { texte: "Texte", case: "Case", radio: "Groupe", liste: "Liste", signature: "Signature" };

const borne = (valeur: number, min: number, max: number) => Math.min(Math.max(valeur, min), Math.max(min, max));

/** Les réglages d'un champ neuf : encadré (posé à la main, rien sur la page ne le montre). */
export function reglages(genre: GenreChamp, nom: string, valeur = ""): ReglagesChamp {
  return { genre, nom, multiligne: false, obligatoire: false, taille: 0, alignement: 0, longueurMax: null, peigne: false, options: [], saisieLibre: false, valeur, bordure: true };
}

/**
 * Un nom libre : `base` lui-même s'il l'est (sauf `numeroter`), sinon « base 2 », « base 3 »… ;
 * avec `numeroter`, « base 1 », « base 2 »…
 */
export function nomLibre(base: string, pris: Iterable<string>, numeroter = false): string {
  const noms = new Set(pris);
  if (!numeroter && !noms.has(base)) return base;
  for (let n = numeroter ? 1 : 2; ; n++) if (!noms.has(`${base} ${n}`)) return `${base} ${n}`;
}

/** Les noms déjà pris : ceux des champs du PDF, et ceux des champs à créer (sauf celui d'identifiant `sauf`). */
export function nomsPris(champs: readonly ChampNeuf[], existants: readonly string[], sauf?: string): string[] {
  return [...existants, ...champs.filter((champ) => champ.id !== sauf).map((champ) => champ.champ.nom)];
}

/** La part de la plus petite des deux zones que l'autre recouvre. */
export function partCommune(a: Zone, b: Zone): number {
  const largeur = Math.min(a.x + a.largeur, b.x + b.largeur) - Math.max(a.x, b.x);
  const hauteur = Math.min(a.y + a.hauteur, b.y + b.hauteur) - Math.max(a.y, b.y);
  if (largeur <= 0 || hauteur <= 0) return 0;
  return (largeur * hauteur) / Math.max(1e-6, Math.min(a.largeur * a.hauteur, b.largeur * b.hauteur));
}

/**
 * La zone d'un champ posé : celle tracée de `debut` à `fin` ; ou, d'un simple clic (moins de 4
 * points), sa taille ordinaire, à droite du point et centrée sur lui en hauteur. Une case et un
 * bouton radio sont carrés ; tout champ garde sa taille minimale et reste sur la page.
 */
export function zonePosee(genre: GenreChamp, debut: Point, fin: Point, format: FormatPage): Zone {
  const min = COTE_MIN[genre];
  let largeur: number;
  let hauteur: number;
  let x: number;
  let y: number;
  if (Math.abs(fin.x - debut.x) < 4 && Math.abs(fin.y - debut.y) < 4) {
    ({ largeur, hauteur } = TAILLES[genre]);
    x = debut.x;
    y = debut.y - hauteur / 2;
  } else {
    largeur = Math.max(min, Math.abs(fin.x - debut.x));
    hauteur = Math.max(min, Math.abs(fin.y - debut.y));
    if (genre === "case" || genre === "radio") largeur = hauteur = Math.max(min, Math.min(largeur, hauteur));
    x = Math.min(debut.x, fin.x);
    y = Math.min(debut.y, fin.y);
  }
  largeur = Math.min(largeur, format.largeur);
  hauteur = Math.min(hauteur, format.hauteur);
  return { x: borne(x, 0, format.largeur - largeur), y: borne(y, 0, format.hauteur - hauteur), largeur, hauteur };
}

/** Un nouveau champ de cette sorte, à cette place, sous le premier nom libre (« Texte 3 ») ; un bouton radio y fait son propre groupe. */
export function nouveauChamp(genre: GenreChamp, page: number, zone: Zone, champs: readonly ChampNeuf[], existants: readonly string[]): ChampNeuf {
  const nom = nomLibre(BASES[genre], nomsPris(champs, existants), true);
  return { id: nouvelId(), sorte: "nouveauChamp", page, zone, champ: reglages(genre, nom, genre === "radio" ? "Option 1" : "") };
}

/** Les boutons du groupe d'un bouton radio (lui compris). */
export const groupeDe = (radio: ChampNeuf, champs: readonly ChampNeuf[]) => champs.filter((champ) => champ.champ.genre === "radio" && champ.champ.nom === radio.champ.nom);

/**
 * Un bouton de plus dans le groupe du bouton radio : à droite du dernier de sa page (ou dessous, au
 * bord de la page), avec la valeur suivante (« Option 2 »).
 */
export function boutonSuivant(radio: ChampNeuf, champs: readonly ChampNeuf[], format: FormatPage): ChampNeuf {
  const groupe = groupeDe(radio, champs);
  const valeur = nomLibre("Option", groupe.map((bouton) => bouton.champ.valeur), true);
  const voisins = groupe.filter((bouton) => bouton.page === radio.page);
  const dernier = voisins.reduce((a, b) => (b.zone.x + b.zone.largeur > a.zone.x + a.zone.largeur ? b : a), radio);
  let { x, y } = { x: dernier.zone.x + dernier.zone.largeur + 60, y: dernier.zone.y };
  if (x + radio.zone.largeur > format.largeur) {
    x = radio.zone.x;
    y = Math.max(...voisins.map((bouton) => bouton.zone.y + bouton.zone.hauteur)) + 10;
  }
  const zone = { ...radio.zone, x: borne(x, 0, format.largeur - radio.zone.largeur), y: borne(y, 0, format.hauteur - radio.zone.hauteur) };
  return { id: nouvelId(), sorte: "nouveauChamp", page: radio.page, zone, champ: { ...radio.champ, valeur } };
}

/**
 * Les champs proposés par le cœur, en champs à créer : sans cadre (la page montre déjà où écrire),
 * sauf ceux qui recouvrent un champ déjà posé (une deuxième détection n'ajoute que les nouveaux) ;
 * leurs noms rendus libres (« Nom 2 »).
 */
export function depuisPropositions(propositions: readonly ChampPropose[], champs: readonly ChampNeuf[], existants: readonly string[]): ChampNeuf[] {
  const ajoutes: ChampNeuf[] = [];
  for (const proposition of propositions) {
    const zone = { x: proposition.x, y: proposition.y, largeur: proposition.largeur, hauteur: proposition.hauteur };
    const tous = [...champs, ...ajoutes];
    if (tous.some((champ) => champ.page === proposition.page && partCommune(champ.zone, zone) > 0.3)) continue;
    const nom = nomLibre(proposition.nom, nomsPris(tous, existants));
    ajoutes.push({
      id: nouvelId(),
      sorte: "nouveauChamp",
      page: proposition.page,
      zone,
      champ: { ...reglages(proposition.sorte, nom), multiligne: proposition.multiligne, bordure: false },
    });
  }
  return ajoutes;
}

/** La zone déplacée de (dx, dy) points, gardée sur la page. */
export function deplacer(zone: Zone, dx: number, dy: number, format: FormatPage): Zone {
  return { ...zone, x: borne(zone.x + dx, 0, format.largeur - zone.largeur), y: borne(zone.y + dy, 0, format.hauteur - zone.hauteur) };
}

/** Les poignées d'un champ choisi : ses coins et le milieu de ses bords (nord, est, sud, ouest). */
export type Poignee = "no" | "n" | "ne" | "e" | "se" | "s" | "so" | "o";
export const POIGNEES: Poignee[] = ["no", "n", "ne", "e", "se", "s", "so", "o"];

/** La zone dont on tire une poignée jusqu'au point, sans devenir plus petite que `min` ni sortir de la page. */
export function redimensionner(zone: Zone, poignee: Poignee, point: Point, min: number, format: FormatPage): Zone {
  const px = borne(point.x, 0, format.largeur);
  const py = borne(point.y, 0, format.hauteur);
  let gauche = zone.x;
  let haut = zone.y;
  let droite = zone.x + zone.largeur;
  let bas = zone.y + zone.hauteur;
  if (poignee.endsWith("o")) gauche = Math.min(px, droite - min);
  if (poignee.endsWith("e")) droite = Math.max(px, gauche + min);
  if (poignee.startsWith("n")) haut = Math.min(py, bas - min);
  if (poignee.startsWith("s")) bas = Math.max(py, haut + min);
  return { x: gauche, y: haut, largeur: droite - gauche, hauteur: bas - haut };
}

/** Ce qui empêche d'enregistrer un champ. */
export type ErreurChamp = "nomVide" | "nomPris" | "valeurPrise" | "sansOptions";

/**
 * Ce qui empêche d'enregistrer ce champ : un nom vide, ou pris par un champ du PDF ou par un autre
 * champ à créer (les boutons radio d'un même groupe partagent le leur, chacun avec sa valeur) ; une
 * liste sans option.
 */
export function erreurDuChamp(champ: ChampNeuf, champs: readonly ChampNeuf[], existants: readonly string[]): ErreurChamp | null {
  const nom = champ.champ.nom.trim();
  if (nom === "") return "nomVide";
  const radio = champ.champ.genre === "radio";
  const homonymes = champs.filter((autre) => autre.id !== champ.id && autre.champ.nom.trim() === nom);
  if (existants.includes(nom) || homonymes.some((autre) => !radio || autre.champ.genre !== "radio")) return "nomPris";
  if (radio && homonymes.some((autre) => autre.champ.valeur.trim() === champ.champ.valeur.trim())) return "valeurPrise";
  if (champ.champ.genre === "liste" && champ.champ.options.every((option) => option.trim() === "")) return "sansOptions";
  return null;
}

/** Le premier champ (dans l'ordre donné) qui empêche d'enregistrer, et pourquoi. */
export function premiereErreur(champs: readonly ChampNeuf[], existants: readonly string[]): { champ: ChampNeuf; erreur: ErreurChamp } | null {
  for (const champ of champs) {
    const erreur = erreurDuChamp(champ, champs, existants);
    if (erreur) return { champ, erreur };
  }
  return null;
}
