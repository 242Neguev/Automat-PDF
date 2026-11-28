// Informations cachées d'un PDF (outil « Informations cachées ») : ce qu'il garde en plus de ses
// pages, rangé par sortes ; ce qu'il faut retirer d'office ; et le bilan, une fois le PDF nettoyé.
import type { ChoixInformations, InventaireInformations } from "../coeur";

export type Sorte = keyof ChoixInformations;

/** Les sortes, dans l'ordre montré : d'abord ce qui ne se voit pas, puis ce qui se voit sur les pages. */
export const SORTES: readonly Sorte[] = ["informations", "piecesJointes", "scripts", "calquesMasques", "donneesPrivees", "commentaires", "liensInternet", "signets"];

/** Retiré d'office : ce qui ne se voit pas, et qu'on oublie. Commentaires, liens et signets se voient : ils restent, sauf choix. */
const D_OFFICE: ReadonlySet<Sorte> = new Set<Sorte>(["informations", "piecesJointes", "scripts", "calquesMasques", "donneesPrivees"]);

/** Combien le PDF en garde ; les informations du document comptent leurs champs, les auteurs des commentaires et les métadonnées XMP. */
export function nombre(inventaire: InventaireInformations, sorte: Sorte): number {
  switch (sorte) {
    case "informations":
      return inventaire.informations.length + inventaire.auteursCommentaires.length + inventaire.metadonnees;
    case "piecesJointes":
      return inventaire.piecesJointes.length;
    case "calquesMasques":
      return inventaire.calquesMasques.length;
    default:
      return inventaire[sorte];
  }
}

/** Les sortes que le PDF garde. */
export const presentes = (inventaire: InventaireInformations) => SORTES.filter((sorte) => nombre(inventaire, sorte) > 0);

/** Le choix de départ : ce qui ne se voit pas, quand le PDF en a. */
export function choixDeDepart(inventaire: InventaireInformations): ChoixInformations {
  return Object.fromEntries(SORTES.map((sorte) => [sorte, D_OFFICE.has(sorte) && nombre(inventaire, sorte) > 0])) as ChoixInformations;
}

/** Y a-t-il quelque chose à faire : une sorte cochée que le PDF a, ou d'anciennes versions à effacer ? */
export function aFaire(inventaire: InventaireInformations, choix: ChoixInformations): boolean {
  return SORTES.some((sorte) => choix[sorte] && nombre(inventaire, sorte) > 0) || inventaire.versions > 1;
}

/** Ce qui est parti, sorte par sorte (parmi celles choisies), et ce qui reste d'une sorte choisie. */
export function bilan(avant: InventaireInformations, apres: InventaireInformations, choix: ChoixInformations) {
  const choisies = SORTES.filter((sorte) => choix[sorte]);
  return {
    retirees: choisies.map((sorte) => ({ sorte, nombre: nombre(avant, sorte) - nombre(apres, sorte) })).filter((r) => r.nombre > 0),
    restantes: choisies.map((sorte) => ({ sorte, nombre: nombre(apres, sorte) })).filter((r) => r.nombre > 0),
    versions: avant.versions > 1 && apres.versions === 1 ? avant.versions : 0,
  };
}

/** « Rapport - nettoyé.pdf » */
export const nomNettoye = (nom: string) => `${nom.replace(/\.pdf$/i, "")} - nettoyé.pdf`;
