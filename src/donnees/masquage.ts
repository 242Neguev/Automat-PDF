// Rechercher et masquer (outil « Masquer des passages ») : les passages d'un PDF à noircir d'un coup,
// un mot, un nom, une expression, ou des numéros reconnus à leur forme (adresses e-mail, téléphones,
// IBAN et RIB, numéros de sécurité sociale), et les cadres qui les couvrent, en fractions de la page.
import type { FormatPage, Mot, Zone } from "../coeur";
import { normaliser } from "./recherche-texte";

/** Ce que l'on reconnaît à sa forme. */
export type Motif = "email" | "telephone" | "iban" | "secu";
export const MOTIFS: readonly Motif[] = ["email", "telephone", "iban", "secu"];

/** Ce qu'il faut d'un mot de la page : son texte, sa place, sa ligne. */
export type MotPlace = Pick<Mot, "texte" | "x" | "y" | "longueur" | "taille" | "sens" | "debutLigne">;

/** Un passage d'une page : les mots qu'il couvre (rangs dans la page), et leur texte. */
export interface Passage {
  rangs: number[];
  texte: string;
}

/** Ce que l'on cherche : des mots ou expressions, des numéros reconnus à leur forme. */
export interface Recherche {
  termes: string[];
  motifs: readonly Motif[];
  /** Un terme ne se trouve pas au milieu d'un mot (« Paul » ne trouve pas « Paulette »). */
  entiers: boolean;
}

/** Un passage trouvé dans le document, prêt à masquer. */
export interface Trouve {
  /**
   * Clé stable du passage : sa page et ses mots. Deux recherches qui trouvent les mêmes mots (un nom
   * dans une adresse e-mail) donnent la même clé : un seul cadre, laissé visible d'un seul clic.
   */
  cle: string;
  page: number;
  /** Ce qui l'a trouvé : `source(terme)` ou `source(motif)`. */
  source: string;
  texte: string;
  /** Les cadres à noircir : un par ligne. */
  zones: Zone[];
}

const LETTRE_OU_CHIFFRE = /[\p{L}\p{N}]/u;
const CHIFFRE = /\d/;

/** D'où vient un passage : un terme (comparé sans majuscules ni accents) ou un motif. */
export const sourceTerme = (terme: string) => `terme:${normaliser(terme)}`;
export const sourceMotif = (motif: Motif) => `motif:${motif}`;

/**
 * Le texte des mots mis bout à bout, et la place de chaque mot dedans. `ligne` sépare deux lignes :
 * une espace pour un terme (une expression peut passer à la ligne), un saut de ligne pour un numéro.
 */
function assembler(mots: MotPlace[], forme: (mot: MotPlace) => string, ligne: string) {
  let texte = "";
  const debuts: number[] = [];
  const fins: number[] = [];
  mots.forEach((mot, i) => {
    if (i > 0) texte += mot.debutLigne ? ligne : " ";
    debuts.push(texte.length);
    texte += forme(mot);
    fins.push(texte.length);
  });
  return { texte, debuts, fins };
}

/** Les mots que touche le morceau [debut, fin[ du texte assemblé : un morceau de mot couvre le mot entier. */
function passage(mots: MotPlace[], debuts: number[], fins: number[], debut: number, fin: number): Passage {
  const rangs = debuts.flatMap((d, j) => (d < fin && fins[j] > debut ? [j] : []));
  return { rangs, texte: rangs.map((j) => mots[j].texte).join(" ") };
}

/**
 * Les termes d'une saisie : plusieurs à la fois, séparés par des points-virgules (les noms d'une
 * liste). La virgule reste dans le terme : elle est dans les montants (« 2 345,67 »).
 */
export function termesSaisis(saisie: string): string[] {
  return saisie
    .split(/[;\n]/)
    .map((terme) => terme.trim())
    .filter((terme) => normaliser(terme));
}

/** Les passages où se trouve `terme`, sans tenir compte des majuscules, des accents ni des espaces en trop. */
export function passagesDuTerme(mots: MotPlace[], terme: string, entiers: boolean): Passage[] {
  const cherche = normaliser(terme);
  if (!cherche) return [];
  const { texte, debuts, fins } = assembler(mots, (mot) => normaliser(mot.texte), " ");
  const passages: Passage[] = [];
  let i = texte.indexOf(cherche);
  while (i >= 0) {
    const fin = i + cherche.length;
    const colle = entiers && (LETTRE_OU_CHIFFRE.test(texte[i - 1] ?? "") || LETTRE_OU_CHIFFRE.test(texte[fin] ?? ""));
    if (colle) {
      i = texte.indexOf(cherche, i + 1);
    } else {
      passages.push(passage(mots, debuts, fins, i, fin));
      i = texte.indexOf(cherche, fin);
    }
  }
  return passages;
}

/**
 * Les morceaux de `texte` qui répondent à `motif` et que `garder` accepte : il rend leur fin (il peut
 * les raccourcir), ou null.
 */
function chercher(texte: string, motif: RegExp, garder: (debut: number, fin: number) => number | null): [number, number][] {
  const trouves: [number, number][] = [];
  const expression = new RegExp(motif.source, motif.flags.includes("g") ? motif.flags : `${motif.flags}g`);
  for (let m = expression.exec(texte); m; m = expression.exec(texte)) {
    const fin = garder(m.index, m.index + m[0].length);
    if (fin !== null && fin > m.index) {
      trouves.push([m.index, fin]);
      expression.lastIndex = fin;
    } else {
      expression.lastIndex = m.index + 1;
    }
  }
  return trouves;
}

/**
 * Le numéro [debut, fin[ est entier : il ne continue ni avant ni après (un chiffre ou une lettre collés,
 * ou un chiffre après une espace, un point, un tiret, une virgule : une date, un montant, un autre numéro).
 */
function isole(texte: string, debut: number, fin: number): boolean {
  const [avant, avant2, apres, apres2] = [texte[debut - 1] ?? "", texte[debut - 2] ?? "", texte[fin] ?? "", texte[fin + 1] ?? ""];
  if (LETTRE_OU_CHIFFRE.test(avant) || avant === "+" || LETTRE_OU_CHIFFRE.test(apres)) return false;
  if (/[ .,-]/.test(avant) && CHIFFRE.test(avant2)) return false;
  return !(/[ .,-]/.test(apres) && CHIFFRE.test(apres2));
}

const EMAIL = /[\p{L}\p{N}._%+-]+@[\p{L}\p{N}-]+(?:\.[\p{L}\p{N}-]+)*\.\p{L}{2,}/gu;

/**
 * Téléphones : international (+33, 00 242…), national (0 suivi de 8 à 10 chiffres, comme en France ou
 * au Congo), ou en groupes sans 0 au début (77 123 45 67).
 */
const TELEPHONE = /(?:\+|00)\d{1,3}(?:[ .-]?\(0\))?(?:[ .-]?\d{1,4}){2,7}|\(?0\d\)?(?:[ .-]?\d{2,4}){2,4}|[1-9]\d{0,2}(?:[ .-]\d{2,3}){3,4}/g;

function telephones(texte: string): [number, number][] {
  return chercher(texte, TELEPHONE, (debut, fin) => {
    if (!isole(texte, debut, fin)) return null;
    const numero = texte.slice(debut, fin);
    const chiffres = numero.replace("(0)", "").replace(/\D/g, "");
    if (numero.startsWith("+") || numero.startsWith("00")) {
      const utiles = numero.startsWith("00") ? chiffres.slice(2) : chiffres;
      return utiles.length >= 8 && utiles.length <= 15 ? fin : null;
    }
    if (/^\(?0/.test(numero)) return chiffres.length >= 9 && chiffres.length <= 11 ? fin : null;
    // Sans 0 au début : des groupes séparés, pas tous de trois chiffres (ce serait un montant).
    const groupes = numero.split(/[ .-]/);
    return chiffres.length >= 9 && chiffres.length <= 10 && !groupes.slice(1).every((groupe) => groupe.length === 3) ? fin : null;
  });
}

/** Valeur d'un caractère d'IBAN : 0 à 9, puis A = 10 … Z = 35. */
const valeurIban = (c: string) => (c >= "A" ? c.charCodeAt(0) - 55 : Number(c));

/** Un IBAN (sans espaces, en majuscules) dont la clé est juste (modulo 97). */
export function ibanValide(iban: string): boolean {
  if (!/^[A-Z]{2}\d{2}[A-Z0-9]{11,30}$/.test(iban)) return false;
  let reste = 0;
  for (const c of iban.slice(4) + iban.slice(0, 4)) {
    const valeur = valeurIban(c);
    reste = (reste * (valeur >= 10 ? 100 : 10) + valeur) % 97;
  }
  return reste === 1;
}

const IBAN = /[A-Z]{2}\d{2}(?: ?[A-Z0-9]){11,30}/gi;

function ibans(texte: string): [number, number][] {
  return chercher(texte, IBAN, (debut, fin) => {
    if (LETTRE_OU_CHIFFRE.test(texte[debut - 1] ?? "")) return null;
    // Le plus long morceau dont la clé est juste : le numéro peut être suivi d'autres mots.
    for (let f = fin; f - debut >= 15; f--) {
      if (texte[f - 1] === " " || LETTRE_OU_CHIFFRE.test(texte[f] ?? "")) continue;
      if (ibanValide(texte.slice(debut, f).replace(/ /g, "").toUpperCase())) return f;
    }
    return null;
  });
}

/** Clé d'un RIB : 97 moins le reste de 89 × banque + 15 × guichet + 3 × compte (lettres du compte en chiffres). */
export function cleRib(banque: string, guichet: string, compte: string): number {
  const chiffres = compte.toUpperCase().replace(/[A-Z]/g, (lettre) => "12345678912345678923456789"[lettre.charCodeAt(0) - 65]);
  return 97 - ((89 * Number(banque) + 15 * Number(guichet) + 3 * Number(chiffres)) % 97);
}

/** RIB : code banque, code guichet, numéro de compte et clé (30006 00001 12345678901 89). */
const RIB = /\d{5} ?\d{5} ?[A-Z0-9]{11} ?\d{2}/gi;

function ribs(texte: string): [number, number][] {
  return chercher(texte, RIB, (debut, fin) => {
    if (!isole(texte, debut, fin)) return null;
    const rib = texte.slice(debut, fin).replace(/ /g, "");
    return cleRib(rib.slice(0, 5), rib.slice(5, 10), rib.slice(10, 21)) === Number(rib.slice(21)) ? fin : null;
  });
}

/** Numéro de sécurité sociale : sexe, année, mois, département (2A, 2B en Corse), commune, ordre, et la clé. */
const NIR = /[12] ?\d{2} ?\d{2} ?(?:\d{2}|2[AB]) ?\d{3} ?\d{3}(?: ?\d{2})?/gi;

function nirs(texte: string): [number, number][] {
  return chercher(texte, NIR, (debut, fin) => {
    if (!isole(texte, debut, fin)) return null;
    const nir = texte.slice(debut, fin).replace(/ /g, "").toUpperCase();
    const mois = Number(nir.slice(3, 5));
    if (mois === 0 || (mois > 12 && mois < 20)) return null;
    if (nir.length === 13) return fin;
    // La clé : 97 moins le reste du numéro (2A et 2B comptés 19 et 18).
    const numero = Number(nir.slice(0, 13).replace("2A", "19").replace("2B", "18"));
    return 97 - (numero % 97) === Number(nir.slice(13)) ? fin : null;
  });
}

const TROUVER: Record<Motif, (texte: string) => [number, number][]> = {
  email: (texte) => chercher(texte, EMAIL, (_, fin) => fin),
  telephone: telephones,
  iban: (texte) => [...ibans(texte), ...ribs(texte)],
  secu: nirs,
};

/** Les passages qui répondent à un motif : un numéro ne passe pas d'une ligne à l'autre. */
export function passagesDuMotif(mots: MotPlace[], motif: Motif): Passage[] {
  const { texte, debuts, fins } = assembler(mots, (mot) => mot.texte, "\n");
  return TROUVER[motif](texte).map(([debut, fin]) => passage(mots, debuts, fins, debut, fin));
}

/** Débord du cadre autour des lettres, en tailles de police : toute leur encre est couverte, scans compris. */
const DEBORD = 0.1;

/** Le cadre d'un mot sur la page affichée (x0, y0, x1, y1 en points), quel que soit son sens d'écriture. */
function cadreDuMot(mot: MotPlace): [number, number, number, number] {
  const { x, y, longueur: l, taille: t } = mot;
  switch (mot.sens % 4) {
    case 1:
      return [x - t, y, x, y + l];
    case 2:
      return [x - l, y - t, x, y];
    case 3:
      return [x, y - l, x + t, y];
    default:
      return [x, y, x + l, y + t];
  }
}

/** Les cadres à noircir pour un passage, en fractions de la page : un par ligne, ses mots réunis. */
export function cadresDuPassage(mots: MotPlace[], rangs: number[], format: FormatPage): Zone[] {
  const zones: Zone[] = [];
  let groupe: MotPlace[] = [];
  const fermer = () => {
    if (groupe.length === 0) return;
    const cadres = groupe.map(cadreDuMot);
    const debord = DEBORD * Math.max(...groupe.map((mot) => mot.taille));
    const x0 = Math.max(0, Math.min(...cadres.map((c) => c[0])) - debord);
    const y0 = Math.max(0, Math.min(...cadres.map((c) => c[1])) - debord);
    const x1 = Math.min(format.largeur, Math.max(...cadres.map((c) => c[2])) + debord);
    const y1 = Math.min(format.hauteur, Math.max(...cadres.map((c) => c[3])) + debord);
    if (x1 > x0 && y1 > y0) zones.push({ x: x0 / format.largeur, y: y0 / format.hauteur, largeur: (x1 - x0) / format.largeur, hauteur: (y1 - y0) / format.hauteur });
    groupe = [];
  };
  rangs.forEach((rang, i) => {
    const mot = mots[rang];
    const precedent = i > 0 ? mots[rangs[i - 1]] : null;
    if (precedent && (rang !== rangs[i - 1] + 1 || mot.debutLigne || mot.sens !== precedent.sens)) fermer();
    groupe.push(mot);
  });
  fermer();
  return zones;
}

/** Les passages trouvés dans les pages (leurs mots et leur format), page par page, dans l'ordre de la recherche. */
export function trouver(pages: { mots: MotPlace[]; format: FormatPage }[], recherche: Recherche): Trouve[] {
  const termes = [...new Map(recherche.termes.map((terme) => [normaliser(terme), terme])).values()].filter((terme) => normaliser(terme));
  return pages.flatMap(({ mots, format }, page) => {
    const sources: [string, Passage[]][] = [
      ...termes.map((terme): [string, Passage[]] => [sourceTerme(terme), passagesDuTerme(mots, terme, recherche.entiers)]),
      ...recherche.motifs.map((motif): [string, Passage[]] => [sourceMotif(motif), passagesDuMotif(mots, motif)]),
    ];
    return sources.flatMap(([source, passages]) =>
      passages.map(({ rangs, texte }) => ({ cle: `${page}|${rangs.join(",")}`, page, source, texte, zones: cadresDuPassage(mots, rangs, format) })),
    );
  });
}

/** Chaque passage une seule fois (le premier trouvé), même si plusieurs recherches l'ont trouvé. */
export function uniques(trouves: Trouve[]): Trouve[] {
  const vus = new Set<string>();
  return trouves.filter((trouve) => !vus.has(trouve.cle) && vus.add(trouve.cle));
}
