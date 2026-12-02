// Enchaîner des outils (1.6.0) : une chaîne telle qu'on la règle (les outils choisis, les réglages
// de chacun), les étapes envoyées au cœur, les chaînes prêtes à l'emploi et celles enregistrées,
// et le compte rendu d'une chaîne faite.
import type { BilanReconnaissance, ChoixInformations, EtapeChaine, ExamenPdfa, FaitChaine, LotChaine, OptionsBates, OptionsPdfa, OptionsTampon, OutilChaine, ReglagesCompression } from "../coeur";
import { textes } from "../textes";
import { REGLAGES, type Niveau } from "./compression";
import { estObjet, reprendre } from "./enchainements";
import { regleDePages } from "./lot";
import { DEPART, enTeteEnvoye, ZONES_DE_DEPART, type SuiteBates, type Zones } from "./marques";
import type { ChoixPages } from "./plages";
import { formaterTaille } from "./tailles";

const t = textes.chaines;

/** Les outils d'une chaîne, dans l'ordre où ils sont faits (le même que le cœur, chaines.rs). */
export const ORDRE: readonly OutilChaine[] = ["ocr", "marques", "informationsCachees", "compresser", "pdfa", "horodater", "motDePasse"];

/** Numéros, en-tête et filigrane d'une chaîne : les réglages de l'outil Numéros et filigrane. */
export interface ReglagesMarques {
  avecEnTete: boolean;
  zones: Zones;
  taille: number;
  premier: number;
  margeMm: number;
  bates: OptionsBates;
  avecTampon: boolean;
  tampon: OptionsTampon;
  enImage: boolean;
  /** Les pages à marquer dans chaque PDF. */
  pages: Extract<ChoixPages, "toutes" | "sauf-premiere" | "certaines">;
  plages: string;
}

/** Une chaîne : les outils choisis et les réglages de chacun. Le mot de passe n'en fait jamais partie. */
export interface Chaine {
  outils: OutilChaine[];
  marques: ReglagesMarques;
  informations: ChoixInformations;
  niveau: Niveau;
  compression: ReglagesCompression;
  pdfa: OptionsPdfa;
  /** Horodater avec la validation à long terme. */
  valider: boolean;
  droits: { impression: boolean; copie: boolean; modification: boolean };
  /** Ajouté au nom de chaque PDF écrit (« Contrat - traité.pdf »). */
  suffixe: string;
}

export interface ChaineEnregistree extends Chaine {
  nom: string;
}

/** Une chaîne vide : chaque outil avec les réglages qu'il prend d'office. */
export const CHAINE_DE_DEPART: Chaine = {
  outils: [],
  marques: {
    avecEnTete: true,
    zones: ZONES_DE_DEPART,
    taille: 10,
    premier: 1,
    margeMm: 10,
    bates: { prefixe: "", chiffres: 6, suffixe: "", premier: 1 },
    avecTampon: false,
    tampon: { texte: "COPIE", image: null, style: "filigrane", couleur: "gris", ...DEPART.filigrane, dessous: false },
    enImage: false,
    pages: "toutes",
    plages: "2-",
  },
  // Ce que l'outil Informations cachées retire d'office : ce qui ne se voit pas.
  informations: { informations: true, piecesJointes: true, scripts: true, calquesMasques: true, donneesPrivees: true, commentaires: false, liensInternet: false, signets: false },
  niveau: "moyenne",
  compression: REGLAGES.moyenne,
  pdfa: { garderPiecesJointes: false },
  valider: false,
  droits: { impression: true, copie: false, modification: false },
  suffixe: " - traité",
};

/** Les outils, rangés dans l'ordre de la chaîne, sans doublon. */
export const enOrdre = (outils: readonly unknown[]): OutilChaine[] => ORDRE.filter((outil) => outils.includes(outil));

/** Les chaînes prêtes à l'emploi : à reprendre telles quelles, ou à régler. */
export const MODELES: { cle: keyof typeof t.modeles; chaine: Chaine }[] = [
  { cle: "archiver", chaine: { ...CHAINE_DE_DEPART, outils: ["ocr", "compresser", "pdfa"], suffixe: " - archivé" } },
  {
    cle: "envoyer",
    chaine: { ...CHAINE_DE_DEPART, outils: ["informationsCachees", "compresser"], niveau: "forte", compression: REGLAGES.forte, suffixe: " - à envoyer" },
  },
  {
    cle: "copie",
    chaine: {
      ...CHAINE_DE_DEPART,
      outils: ["marques", "informationsCachees", "motDePasse"],
      marques: { ...CHAINE_DE_DEPART.marques, avecEnTete: false, avecTampon: true },
      suffixe: " - copie",
    },
  },
  {
    cle: "pieces",
    chaine: {
      ...CHAINE_DE_DEPART,
      outils: ["marques", "horodater"],
      marques: {
        ...CHAINE_DE_DEPART.marques,
        zones: { ...ZONES_DE_DEPART, "bas-centre": "", "bas-droite": "{{Bates}}" },
        bates: { prefixe: "PIECE-", chiffres: 4, suffixe: "", premier: 1 },
      },
      suffixe: " - numéroté",
    },
  },
];

/** Pourquoi un outil ne va pas avec ceux de la chaîne : le PDF/A ou l'horodatage, avec un mot de passe ; null : il va. */
export function empechement(outils: readonly OutilChaine[], outil: OutilChaine): "pdfa" | "horodater" | null {
  if (outil === "motDePasse") return outils.includes("pdfa") ? "pdfa" : outils.includes("horodater") ? "horodater" : null;
  if ((outil === "pdfa" || outil === "horodater") && outils.includes("motDePasse")) return outil;
  return null;
}

/** La chaîne avec cet outil ajouté ou retiré (sauf s'il ne va pas avec les autres). */
export function avecOutil(chaine: Chaine, outil: OutilChaine, actif: boolean): Chaine {
  if (actif && empechement(chaine.outils, outil)) return chaine;
  const autres = chaine.outils.filter((existant) => existant !== outil);
  return { ...chaine, outils: enOrdre(actif ? [...autres, outil] : autres) };
}

/** Les numéros Bates d'une chaîne reprise : à la suite du dernier PDF numéroté, s'il l'a été de la même façon. */
export function batesRepris(bates: OptionsBates, suite: SuiteBates | null): OptionsBates {
  const memeFacon = !!suite && suite.prefixe === bates.prefixe && suite.suffixe === bates.suffixe && suite.chiffres === bates.chiffres;
  return memeFacon ? { ...bates, premier: suite.suivant } : bates;
}

/** Ce qui empêche de lancer la chaîne, à dire tout de suite. */
export type Raison = keyof typeof t.raisons;

/**
 * Les étapes à envoyer au cœur, dans l'ordre, ou ce qui manque pour lancer la chaîne (avec le
 * message d'une plage de pages mal écrite). `date` : ce que devient {{Date}}.
 */
export function etapesDe(chaine: Chaine, motDePasse: string, date: string): { etapes: EtapeChaine[] } | { raison: Raison; message?: string } {
  const etapes: EtapeChaine[] = [];
  for (const outil of enOrdre(chaine.outils)) {
    switch (outil) {
      case "ocr":
        etapes.push({ outil });
        break;
      case "marques": {
        const m = chaine.marques;
        const enTete = m.avecEnTete ? enTeteEnvoye(m.zones, { taille: m.taille, premier: m.premier, margeMm: m.margeMm }, m.bates, date) : null;
        if (m.avecTampon && m.enImage && !m.tampon.image) return { raison: "image" };
        const tampon = !m.avecTampon ? null : m.enImage ? m.tampon : { ...m.tampon, image: null };
        const avecTexte = enTete !== null && enTete.zones.length > 0;
        if (!avecTexte && !tampon) return { raison: "marques" };
        const regle = regleDePages(m.pages, m.plages);
        if ("erreur" in regle) return { raison: "pages", message: regle.erreur };
        etapes.push({ outil, options: { enTete: avecTexte ? enTete : null, tampon, pages: [] }, regle: regle.regle });
        break;
      }
      case "informationsCachees":
        if (!Object.values(chaine.informations).some(Boolean)) return { raison: "informations" };
        etapes.push({ outil, choix: chaine.informations });
        break;
      case "compresser":
        etapes.push({ outil, reglages: chaine.compression });
        break;
      case "pdfa":
        etapes.push({ outil, options: chaine.pdfa });
        break;
      case "horodater":
        etapes.push({ outil, valider: chaine.valider });
        break;
      case "motDePasse":
        if (!motDePasse) return { raison: "motDePasse" };
        etapes.push({ outil, options: { motDePasse, proprietaire: "", ...chaine.droits } });
        break;
    }
  }
  return etapes.length > 0 ? { etapes } : { raison: "outils" };
}

/** « Contrat.pdf » et « - traité » : « Contrat - traité.pdf ». */
export const nomTraite = (nom: string, suffixe: string) => `${nom.replace(/\.pdf$/i, "")}${suffixe}.pdf`;

/** La part faite, de 0 à 1 : les PDF finis, plus les étapes faites du PDF en cours (et ses pages lues). */
export function partFaite({ fait, total, etape, page, pages }: { fait: number; total: number; etape: number; page: number; pages: number }, etapes: number): number {
  const enCours = fait < total ? (etape + (pages > 0 ? Math.min(1, page / pages) : 0)) / Math.max(1, etapes) : 0;
  return Math.min(1, (fait + enCours) / Math.max(1, total));
}

const CHOIX_PAGES: readonly ReglagesMarques["pages"][] = ["toutes", "sauf-premiere", "certaines"];
const NIVEAUX: readonly Niveau[] = ["legere", "moyenne", "forte"];

/** Une chaîne lue dans le fichier des réglages : ce qui manque ou est abîmé reprend sa valeur de départ. */
function chaineLue(lue: Record<string, unknown>): Chaine {
  const chaine = reprendre(CHAINE_DE_DEPART, lue);
  const marques = estObjet(lue.marques) ? lue.marques : {};
  const tampon = estObjet(marques.tampon) ? marques.tampon : {};
  const depart = CHAINE_DE_DEPART.marques.tampon;
  return {
    ...chaine,
    outils: Array.isArray(lue.outils) ? enOrdre(lue.outils) : [],
    niveau: NIVEAUX.includes(chaine.niveau) ? chaine.niveau : CHAINE_DE_DEPART.niveau,
    marques: {
      ...chaine.marques,
      pages: CHOIX_PAGES.includes(chaine.marques.pages) ? chaine.marques.pages : "toutes",
      // Ce qui peut manquer (null) : l'image du filigrane, son inclinaison.
      tampon: {
        ...chaine.marques.tampon,
        image: typeof tampon.image === "string" ? tampon.image : null,
        angle: typeof tampon.angle === "number" ? tampon.angle : tampon.angle === null ? null : depart.angle,
      },
    },
  };
}

/** Les chaînes lues dans le fichier des réglages ; ce qui est illisible est écarté. */
export function lireChainesEnregistrees(contenu: string): ChaineEnregistree[] {
  let lu: unknown;
  try {
    lu = JSON.parse(contenu || "[]");
  } catch {
    return [];
  }
  if (!Array.isArray(lu)) return [];
  return lu
    .filter((element): element is Record<string, unknown> => estObjet(element) && typeof element.nom === "string" && element.nom.trim() !== "")
    .map((element) => ({ ...chaineLue(element), nom: String(element.nom).trim() }));
}

const memeNom = (a: string, b: string) => a.trim().toLocaleLowerCase("fr") === b.trim().toLocaleLowerCase("fr");

/** Une chaîne de ce nom est-elle déjà enregistrée ? */
export const dejaEnregistree = (chaines: readonly ChaineEnregistree[], nom: string) => chaines.some((existante) => memeNom(existante.nom, nom));

/** Ajoute la chaîne, ou remplace celle du même nom (à sa place). */
export function avecChaine(chaines: readonly ChaineEnregistree[], nouvelle: ChaineEnregistree): ChaineEnregistree[] {
  const rang = chaines.findIndex((existante) => memeNom(existante.nom, nouvelle.nom));
  return rang < 0 ? [...chaines, nouvelle] : chaines.map((existante, i) => (i === rang ? nouvelle : existante));
}

export const sansChaine = (chaines: readonly ChaineEnregistree[], nom: string) => chaines.filter((existante) => !memeNom(existante.nom, nom));

const somme = (nombres: number[]) => nombres.reduce((total, nombre) => total + nombre, 0);

/** Ce que les étapes de cet outil ont fait, PDF par PDF. */
function faitsDe<O extends OutilChaine>(lot: LotChaine, outil: O): Extract<FaitChaine, { outil: O }>[] {
  return lot.rapports.flatMap((rapport) => rapport.faits.filter((fait): fait is Extract<FaitChaine, { outil: O }> => fait.outil === outil));
}

/** Les PDF où regarder : « dans « A.pdf » », « dans « A.pdf » et « B.pdf » », « dans « A.pdf », « B.pdf » et 3 autres ». */
export function dansLesPdf(noms: readonly string[]): string {
  const cites = noms.slice(0, 2).map((nom) => `« ${nom} »`);
  const autres = noms.length - cites.length;
  return t.compteRendu.dans(autres > 0 ? `${cites.join(", ")} ${t.compteRendu.etAutres(autres)}` : cites.join(" et "));
}

/**
 * Ce qu'il faut savoir d'une chaîne faite, outil par outil (sans les numéros Bates, que l'outil dit
 * avec leurs réglages) ; `attention` : une page n'a pas pu être lue, un calque masqué est resté,
 * des pages sont passées en image (les PDF concernés sont nommés). `noms` : le nom de chaque PDF
 * de la liste, par rang.
 */
export function compteRendu(lot: LotChaine, noms: readonly string[]): { details: string[]; attention: boolean } {
  const details: string[] = [];
  let attention = false;
  const n = lot.rapports.length;
  if (n === 0) return { details, attention };
  /** Les PDF dont un fait de cet outil répond à `critere`, nommés. */
  const ou = <O extends OutilChaine>(outil: O, critere: (fait: Extract<FaitChaine, { outil: O }>) => boolean) =>
    dansLesPdf(lot.rapports.filter((rapport) => rapport.faits.some((fait) => fait.outil === outil && critere(fait as Extract<FaitChaine, { outil: O }>))).map((rapport) => noms[rapport.rang] ?? "?"));
  const ocr: BilanReconnaissance[] = faitsDe(lot, "ocr");
  if (ocr.length > 0) {
    const lus = ocr.filter((bilan) => bilan.pagesLues > 0);
    const reconnues = somme(lus.map((bilan) => bilan.pagesReconnues));
    if (reconnues > 0) details.push(t.compteRendu.texte(reconnues, somme(lus.map((bilan) => bilan.mots))));
    if (ocr.length > lus.length) details.push(t.compteRendu.dejaTexte(ocr.length - lus.length));
    const muettes = somme(lus.map((bilan) => bilan.pagesLues - bilan.pagesReconnues));
    if (muettes > 0) {
      details.push(t.compteRendu.sansTexte(muettes, ou("ocr", (bilan) => bilan.pagesReconnues < bilan.pagesLues)));
      attention = true;
    }
  }
  if (faitsDe(lot, "informationsCachees").some((fait) => fait.calquesRestants.length > 0)) {
    details.push(t.compteRendu.calques(ou("informationsCachees", (fait) => fait.calquesRestants.length > 0)));
    attention = true;
  }
  const examens: ExamenPdfa[] = faitsDe(lot, "pdfa");
  if (examens.length > 0) {
    details.push(t.compteRendu.pdfa([...new Set(examens.map((examen) => examen.norme))].join(", ")));
    const enImage = somme(examens.map((examen) => examen.pagesEnImage.length));
    if (enImage > 0) {
      details.push(t.compteRendu.pagesEnImage(enImage, ou("pdfa", (examen) => examen.pagesEnImage.length > 0)));
      attention = true;
    }
  }
  if (faitsDe(lot, "horodater").length > 0) details.push(t.compteRendu.horodates(n));
  if (faitsDe(lot, "motDePasse").length > 0) details.push(t.compteRendu.proteges(n));
  const avant = somme(lot.rapports.map((rapport) => rapport.avant));
  const apres = somme(lot.rapports.map((rapport) => rapport.apres));
  details.push(t.compteRendu.taille(formaterTaille(avant), formaterTaille(apres), Math.round((1 - apres / Math.max(1, avant)) * 100)));
  return { details, attention };
}
