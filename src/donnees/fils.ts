// Fils de discussion des commentaires d'un PDF (1.2.0) : chaque commentaire avec ses réponses, celles
// déjà dans le PDF puis celles écrites ici, et son statut (le dernier donné). Le nom de l'auteur des
// réponses est gardé sur l'ordinateur ; les dates s'écrivent comme dans un PDF.
import type { CommentairePdf, EtatRevue } from "../coeur";
import type { Annotation } from "./annotations";

export type ReponseIci = Annotation & { sorte: "reponse" };

/** Les statuts proposés, dans l'ordre du menu ; « None » retire le statut. */
export const ETATS: EtatRevue[] = ["Accepted", "Rejected", "Completed", "Cancelled", "None"];

/** Le statut d'un fil : celui donné ici (`ici`), sinon le dernier lu dans le PDF. */
export interface StatutFil {
  etat: EtatRevue;
  auteur: string;
  date: string | null;
  ici: boolean;
}

/** Une réponse d'un fil : déjà dans le PDF, ou écrite ici. */
export type ReponseFil = { genre: "pdf"; commentaire: CommentairePdf } | { genre: "ici"; reponse: ReponseIci };

/** Un fil : le commentaire qui l'ouvre, ses réponses, son statut (null : aucun). */
export interface Fil {
  racine: CommentairePdf;
  reponses: ReponseFil[];
  statut: StatutFil | null;
}

const estEtat = (etat: string): etat is EtatRevue => (ETATS as string[]).includes(etat);

/**
 * Les fils des commentaires du PDF encore là (`retires` : supprimés ici), dans leur ordre. Une
 * réponse rejoint le fil du commentaire auquel elle répond, en remontant jusqu'au premier : une
 * réponse à une réponse reste dans le même fil. Une réponse écrite ici à un commentaire supprimé
 * disparaît avec lui ; le dernier statut donné ici l'emporte sur celui du PDF.
 */
export function fils(existants: CommentairePdf[], annotations: Annotation[], retires: ReadonlySet<string>): Fil[] {
  const presents = existants.filter((commentaire) => !retires.has(commentaire.id));
  const parId = new Map(presents.map((commentaire) => [commentaire.id, commentaire]));
  /** Le premier commentaire du fil (sans boucler sur un PDF mal fait). */
  const racineDe = (depart: CommentairePdf): CommentairePdf => {
    let commentaire = depart;
    const vus = new Set<string>();
    while (commentaire.reponse && commentaire.parent && parId.has(commentaire.parent) && !vus.has(commentaire.id)) {
      vus.add(commentaire.id);
      commentaire = parId.get(commentaire.parent)!;
    }
    return commentaire;
  };
  const parRacine = new Map<string, Fil>();
  const liste: Fil[] = [];
  for (const commentaire of presents) {
    if (racineDe(commentaire) !== commentaire) continue;
    const statut = commentaire.statut && estEtat(commentaire.statut.etat) && commentaire.statut.etat !== "None" ? { ...commentaire.statut, etat: commentaire.statut.etat, ici: false } : null;
    const fil: Fil = { racine: commentaire, reponses: [], statut };
    parRacine.set(commentaire.id, fil);
    liste.push(fil);
  }
  for (const commentaire of presents) {
    const racine = racineDe(commentaire);
    if (racine !== commentaire) parRacine.get(racine.id)?.reponses.push({ genre: "pdf", commentaire });
  }
  for (const annotation of annotations) {
    const cible = annotation.sorte === "reponse" || annotation.sorte === "statut" ? parId.get(annotation.cible) : undefined;
    if (!cible) continue;
    const fil = parRacine.get(racineDe(cible).id);
    if (!fil) continue;
    if (annotation.sorte === "reponse") fil.reponses.push({ genre: "ici", reponse: annotation });
    else if (annotation.sorte === "statut" && fil.racine === cible) {
      fil.statut = annotation.etat === "None" ? null : { etat: annotation.etat, auteur: annotation.auteur, date: dateLisible(annotation.date), ici: true };
    }
  }
  return liste;
}

/** Une date PDF, à l'heure de l'ordinateur : « D:20261201121500+01'00' ». */
export function datePdf(date: Date): string {
  const deux = (n: number) => String(n).padStart(2, "0");
  const decalage = -date.getTimezoneOffset();
  const fuseau = `${decalage >= 0 ? "+" : "-"}${deux(Math.floor(Math.abs(decalage) / 60))}'${deux(Math.abs(decalage) % 60)}'`;
  return `D:${date.getFullYear()}${deux(date.getMonth() + 1)}${deux(date.getDate())}${deux(date.getHours())}${deux(date.getMinutes())}${deux(date.getSeconds())}${fuseau}`;
}

/** Une date PDF écrite pour l'utilisateur, comme le cœur l'écrit : « 01/12/2026 12:15 ». */
export function dateLisible(date: string): string | null {
  const morceaux = /^D:(\d{4})(\d{2})(\d{2})(?:(\d{2})(\d{2}))?/.exec(date.trim());
  if (!morceaux) return null;
  const [, annee, mois, jour, heure, minute] = morceaux;
  return heure ? `${jour}/${mois}/${annee} ${heure}:${minute}` : `${jour}/${mois}/${annee}`;
}

const CLE_AUTEUR = "automat-pdf.auteur-commentaires";

function stockageParDefaut(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

/** Le nom montré avec vos réponses et vos statuts, gardé sur l'ordinateur (vide : pas encore donné). */
export function lireAuteur(stockage: Pick<Storage, "getItem"> | null = stockageParDefaut()): string {
  try {
    return stockage?.getItem(CLE_AUTEUR)?.trim() ?? "";
  } catch {
    return "";
  }
}

export function garderAuteur(nom: string, stockage: Pick<Storage, "setItem"> | null = stockageParDefaut()) {
  try {
    stockage?.setItem(CLE_AUTEUR, nom.trim());
  } catch {
    // Sans stockage : le nom vaut pour cette fois.
  }
}
