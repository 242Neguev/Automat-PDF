// Comparer deux versions d'un PDF : ce que l'écran en montre (les pages en regard, les marques
// posées sur chaque page, la liste) et les commentaires qui signalent chaque différence dans la
// nouvelle version annotée.
import type { CadreComparaison, Comparaison, DifferenceComparaison, SorteDifference } from "../coeur";
import { textes } from "../textes";
import { nouvelId, type Annotation, type Teinte, type Zone } from "./annotations";

/** Les sortes de différences, dans l'ordre où elles se présentent. */
export const SORTES: readonly SorteDifference[] = ["modification", "ajout", "suppression", "deplacement"];

/** Les deux versions comparées : l'ancienne (`avant`) et la nouvelle (`apres`). */
export type Version = "avant" | "apres";

export interface Fichiers {
  avant: string | null;
  apres: string | null;
}

/**
 * Les fichiers à comparer quand des PDF arrivent (clic droit, glisser-déposer, lecteur) : deux, ils
 * remplacent les deux versions, dans l'ordre ; un seul prend la place libre, l'ancienne d'abord ;
 * les deux étant choisies, il remplace la nouvelle.
 */
export function placer(recus: string[], { avant, apres }: Fichiers): Fichiers {
  if (recus.length >= 2) return { avant: recus[0], apres: recus[1] };
  const [recu] = recus;
  if (recu === undefined || recu === avant || recu === apres) return { avant, apres };
  if (avant === null) return { avant: recu, apres };
  return { avant, apres: recu };
}

/** Le nombre de différences de chaque sorte. */
export function compter(differences: DifferenceComparaison[]): Record<SorteDifference, number> {
  const comptes = { modification: 0, ajout: 0, suppression: 0, deplacement: 0 };
  for (const difference of differences) comptes[difference.sorte]++;
  return comptes;
}

/** La version où une différence a son texte : la nouvelle, sauf pour une suppression. */
export const versionDuTexte = (difference: DifferenceComparaison): Version => (difference.sorte === "suppression" ? "avant" : "apres");

/**
 * Les pages en regard (rang dans `rangees`) où voir une différence : celles de ses deux côtés s'ils
 * sont en regard, sinon la page où elle a son texte.
 */
export function rangeeDe(comparaison: Pick<Comparaison, "rangees">, difference: DifferenceComparaison): number {
  const { rangees } = comparaison;
  const ensemble = rangees.findIndex((rangee) => rangee.avant === difference.avant.page && rangee.apres === difference.apres.page);
  if (ensemble >= 0) return ensemble;
  const version = versionDuTexte(difference);
  const autre: Version = version === "avant" ? "apres" : "avant";
  const sienne = rangees.findIndex((rangee) => rangee[version] === difference[version].page);
  if (sienne >= 0) return sienne;
  return Math.max(0, rangees.findIndex((rangee) => rangee[autre] === difference[autre].page));
}

/** Une marque posée sur une page : un cadre d'une différence (son rang dans la liste). */
export interface Marque {
  rang: number;
  sorte: SorteDifference;
  cadre: CadreComparaison;
  /** L'endroit où manque le texte de l'autre version : un trait, pas un surlignage. */
  repere: boolean;
  texte: string;
}

/** Les marques de la page `page` d'une version, pour les sortes montrées. */
export function marquesDeLaPage(differences: DifferenceComparaison[], version: Version, page: number, montrees: ReadonlySet<SorteDifference>): Marque[] {
  return differences.flatMap((difference, rang) => {
    if (!montrees.has(difference.sorte)) return [];
    const cote = difference[version];
    return cote.cadres
      // Une version sans aucun texte n'a pas d'endroit où le texte manque : rien à y marquer.
      .filter((cadre) => cadre.page === page && (cote.texte !== "" || cadre.hauteur > 0))
      .map((cadre) => ({ rang, sorte: difference.sorte, cadre, repere: cote.texte === "", texte: cote.texte || difference[version === "avant" ? "apres" : "avant"].texte }));
  });
}

/** Un texte coupé à `max` caractères, avec des points de suspension. */
export function court(texte: string, max = 300): string {
  return texte.length > max ? `${texte.slice(0, max - 1).trimEnd()}…` : texte;
}

/** Nom proposé pour la nouvelle version annotée. */
export const nomAnnote = (nom: string) => textes.comparer.nomFichier(nom.replace(/\.pdf$/i, ""));

const TEINTES: Record<Exclude<SorteDifference, "suppression">, Teinte> = { ajout: "vert", modification: "jaune", deplacement: "bleu" };
/** Côté de l'icône d'une note, en points (annotations.rs). */
const COTE_NOTE = 20;

/**
 * Les commentaires qui signalent les différences dans la nouvelle version : le texte ajouté,
 * modifié ou déplacé est surligné (vert, jaune, bleu ; un surlignage par page), avec ce qui a
 * changé dans son commentaire ; une note marque l'endroit où du texte a été supprimé.
 */
export function annotationsDesDifferences(differences: DifferenceComparaison[]): Annotation[] {
  const t = textes.comparer.notes;
  const annotations: Annotation[] = [];
  for (const difference of differences) {
    const { avant, apres } = difference;
    if (difference.sorte === "suppression") {
      // L'icône de la note juste au-dessus de l'endroit, sans couvrir la ligne.
      const [repere] = apres.cadres;
      annotations.push({ id: nouvelId(), sorte: "note", page: repere.page, x: Math.max(0, repere.x - COTE_NOTE / 2), y: Math.max(0, repere.y - COTE_NOTE), texte: t.suppression(court(avant.texte)) });
      continue;
    }
    const extrait =
      difference.sorte === "ajout" ? t.ajout(court(apres.texte)) : difference.sorte === "modification" ? t.modification(court(avant.texte), court(apres.texte)) : t.deplacement(avant.page + 1);
    for (const page of [...new Set(apres.cadres.map((cadre) => cadre.page))]) {
      const zones: Zone[] = apres.cadres.filter((cadre) => cadre.page === page).map(({ x, y, largeur, hauteur }) => ({ x, y, largeur, hauteur }));
      annotations.push({ id: nouvelId(), sorte: "surlignage", page, teinte: TEINTES[difference.sorte], zones, extrait });
    }
  }
  return annotations;
}

/**
 * Les deux versions n'ont presque rien en commun (moins d'un mot sur quatre de la plus courte) :
 * sont-elles bien deux versions du même document ?
 */
export const peuEnCommun = ({ motsAvant, motsApres, motsCommuns }: Pick<Comparaison, "motsAvant" | "motsApres" | "motsCommuns">) =>
  Math.min(motsAvant, motsApres) >= 30 && motsCommuns < Math.min(motsAvant, motsApres) / 4;
