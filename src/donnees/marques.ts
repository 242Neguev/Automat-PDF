// En-tête, pied de page, tampon et filigrane (outil « Numéros, en-tête, filigrane ») : les champs
// des zones, les modèles de numéros, les numéros Bates et leur suite d'un PDF à l'autre.
import type { Emplacement, OptionsBates, OptionsEnTete, OptionsTampon, Position } from "../coeur";

/** Les champs qu'une zone peut contenir, tels qu'on les écrit entre doubles accolades : {{Page}}… */
export const CHAMPS = ["Page", "Total", "Date", "Fichier", "Bates"] as const;

/** Les zones, dans l'ordre de la page : l'en-tête, puis le pied de page. */
export const POSITIONS: Position[] = ["haut-gauche", "haut-centre", "haut-droite", "bas-gauche", "bas-centre", "bas-droite"];

/** Les emplacements d'un tampon ou d'un filigrane, rangée par rangée. */
export const EMPLACEMENTS: Emplacement[][] = [
  ["haut-gauche", "haut-centre", "haut-droite"],
  ["milieu-gauche", "centre", "milieu-droite"],
  ["bas-gauche", "bas-centre", "bas-droite"],
];

/** Les modèles de numéros de page, et ce qu'ils donnent à la page 3 d'un PDF de 12 pages. */
export const MODELES: { modele: string; exemple: string }[] = [
  { modele: "{{Page}}", exemple: "3" },
  { modele: "Page {{Page}}", exemple: "Page 3" },
  { modele: "Page {{Page}} sur {{Total}}", exemple: "Page 3 sur 12" },
  { modele: "{{Page}} / {{Total}}", exemple: "3 / 12" },
];

/** Le texte de chaque zone ; une zone vide n'écrit rien. */
export type Zones = Record<Position, string>;

/** Au départ : le numéro de page en bas au centre, « Page 3 sur 12 ». */
export const ZONES_DE_DEPART: Zones = {
  "haut-gauche": "",
  "haut-centre": "",
  "haut-droite": "",
  "bas-gauche": "",
  "bas-centre": "Page {{Page}} sur {{Total}}",
  "bas-droite": "",
};

/** Une zone contient-elle ce champ (en majuscules ou en minuscules, espaces permis) ? */
export function contientChamp(texte: string, champ: string): boolean {
  return new RegExp(`\\{\\{\\s*${champ}\\s*\\}\\}`, "i").test(texte);
}

/** Les zones écrites. */
export const zonesRemplies = (zones: Zones) => POSITIONS.filter((position) => zones[position].trim() !== "");

/** Une des zones a-t-elle un numéro Bates ? */
export const utiliseBates = (zones: Zones) => POSITIONS.some((position) => contientChamp(zones[position], "Bates"));

/** Un numéro Bates, tel que le cœur l'écrit : « DOSSIER-000123 ». */
export function numeroBates(bates: OptionsBates, numero: number): string {
  const chiffres = Math.min(12, Math.max(1, Math.round(bates.chiffres) || 1));
  return `${bates.prefixe}${String(numero).padStart(chiffres, "0")}${bates.suffixe}`;
}

/** La date du jour, telle que {{Date}} l'écrit : « 28/11/2026 ». */
export function dateDuJour(date = new Date()): string {
  const deux = (n: number) => String(n).padStart(2, "0");
  return `${deux(date.getDate())}/${deux(date.getMonth() + 1)}/${date.getFullYear()}`;
}

/** Les réglages de l'en-tête envoyés au cœur : les zones écrites, la date du jour, Bates s'il sert. */
export function enTeteEnvoye(zones: Zones, reglages: { taille: number; premier: number; margeMm: number }, bates: OptionsBates, date: string): OptionsEnTete {
  return {
    zones: zonesRemplies(zones).map((position) => ({ position, texte: zones[position] })),
    ...reglages,
    date,
    bates: utiliseBates(zones) ? bates : null,
  };
}

/** Ce qu'un tampon, un filigrane de texte ou d'image prennent d'office : place, inclinaison, taille, intensité. */
export const DEPART: Record<"filigrane" | "tampon" | "image", Pick<OptionsTampon, "emplacement" | "angle" | "taille" | "opacite">> = {
  filigrane: { emplacement: "centre", angle: null, taille: 0.75, opacite: 0.25 },
  tampon: { emplacement: "haut-droite", angle: 8, taille: 0.75, opacite: 0.9 },
  image: { emplacement: "centre", angle: 0, taille: 0.5, opacite: 0.3 },
};

/** La suite des numéros Bates, gardée sur cet ordinateur d'un PDF à l'autre. */
export interface SuiteBates {
  prefixe: string;
  chiffres: number;
  suffixe: string;
  /** Le numéro du prochain PDF. */
  suivant: number;
  /** Le PDF numéroté en dernier, et son dernier numéro (« DOSSIER-000012 »). */
  fichier: string;
  dernier: string;
}

const CLE_SUITE = "automat-pdf.bates-suite";

function stockageParDefaut(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** La suite gardée, ou null (rien de gardé, ou illisible). */
export function lireSuiteBates(stockage: Pick<Storage, "getItem"> | null = stockageParDefaut()): SuiteBates | null {
  try {
    const lue = JSON.parse(stockage?.getItem(CLE_SUITE) ?? "null") as Partial<SuiteBates> | null;
    if (!lue || typeof lue.suivant !== "number" || typeof lue.chiffres !== "number") return null;
    return {
      prefixe: String(lue.prefixe ?? ""),
      chiffres: lue.chiffres,
      suffixe: String(lue.suffixe ?? ""),
      suivant: lue.suivant,
      fichier: String(lue.fichier ?? ""),
      dernier: String(lue.dernier ?? ""),
    };
  } catch {
    return null;
  }
}

export function garderSuiteBates(suite: SuiteBates, stockage: Pick<Storage, "setItem"> | null = stockageParDefaut()) {
  try {
    stockage?.setItem(CLE_SUITE, JSON.stringify(suite));
  } catch {
    // Rien de gardé : le prochain PDF repartira du numéro tapé.
  }
}

/** La suite après un PDF dont `pages` pages ont été numérotées à partir de `bates.premier`. */
export function suiteApres(bates: OptionsBates, pages: number, fichier: string): SuiteBates {
  const dernier = bates.premier + Math.max(1, pages) - 1;
  return { prefixe: bates.prefixe, chiffres: bates.chiffres, suffixe: bates.suffixe, suivant: dernier + 1, fichier, dernier: numeroBates(bates, dernier) };
}

/** Les réglages Bates de départ : la suite du dernier PDF numéroté, sinon un numéro sur six chiffres à partir de 1. */
export function batesDeDepart(suite: SuiteBates | null): OptionsBates {
  return suite ? { prefixe: suite.prefixe, chiffres: suite.chiffres, suffixe: suite.suffixe, premier: suite.suivant } : { prefixe: "", chiffres: 6, suffixe: "", premier: 1 };
}

/** Les réglages Bates continuent-ils la suite gardée ? */
export const continueLaSuite = (bates: OptionsBates, suite: SuiteBates | null) =>
  !!suite && bates.premier === suite.suivant && bates.prefixe === suite.prefixe && bates.suffixe === suite.suffixe && bates.chiffres === suite.chiffres;
