// Traitement par lot (1.0.0) : la liste des PDF (sans doublon), la règle des pages à marquer dans
// chacun, et la suite des numéros Bates après un lot.
import type { OptionsBates, ReglePages } from "../coeur";
import type { ChoixPages } from "./plages";
import { suiteApres, type SuiteBates } from "./marques";

/** Les PDF de la liste, puis les nouveaux qui n'y sont pas déjà (sans tenir compte des majuscules), dans l'ordre. */
export function ajouter(actuels: readonly string[], nouveaux: readonly string[]): string[] {
  const vus = new Set(actuels.map((chemin) => chemin.toLowerCase()));
  const liste = [...actuels];
  for (const chemin of nouveaux) {
    const cle = chemin.toLowerCase();
    if (vus.has(cle)) continue;
    vus.add(cle);
    liste.push(chemin);
  }
  return liste;
}

/**
 * Les pages écrites « 1-3, 5, 8- » sont-elles bien écrites ? Le message de l'erreur, ou null. Le
 * nombre de pages n'est pas connu (chaque PDF du lot a le sien) : le cœur garde, pour chacun, les
 * pages qu'il a.
 */
export function erreurDePlages(texte: string): string | null {
  const morceaux = texte.split(/[,;\s]+/).filter(Boolean);
  if (morceaux.length === 0) return "Indiquez au moins une page, par exemple « 1-3, 5 ».";
  for (const morceau of morceaux) {
    const plage = /^(\d*)-(\d*)$/.exec(morceau);
    if ((!plage && !/^\d+$/.test(morceau)) || morceau === "-") return `« ${morceau} » n'est pas un numéro de page ni une plage (ex. 2-5).`;
    const debut = plage ? (plage[1] ? Number(plage[1]) : 1) : Number(morceau);
    const fin = plage && !plage[2] ? Infinity : plage ? Number(plage[2]) : Number(morceau);
    if (debut < 1 || debut > fin) return `« ${morceau} » ne va pas d'une page à une suivante (ex. 2-5).`;
  }
  return null;
}

/** La règle des pages à marquer dans chaque PDF d'un lot, ou l'erreur de saisie à dire tout de suite. */
export function regleDePages(choix: ChoixPages, plages: string): { regle: ReglePages } | { erreur: string } {
  switch (choix) {
    case "sauf-premiere":
      return { regle: { sorte: "sauf-premiere" } };
    case "certaines": {
      const erreur = erreurDePlages(plages);
      return erreur ? { erreur } : { regle: { sorte: "plages", texte: plages } };
    }
    default:
      return { regle: { sorte: "toutes" } };
  }
}

/** La suite des numéros Bates après un lot : du premier au dernier numéro posé, le dernier PDF numéroté. */
export function suiteApresLot(bates: OptionsBates, [premier, dernier]: [number, number], fichier: string): SuiteBates {
  return suiteApres({ ...bates, premier }, dernier - premier + 1, fichier);
}

/** Le dernier PDF de la liste que le lot a pu traiter (ceux en échec ont leur rang dans `echecs`), ou null. */
export function dernierFait(fichiers: readonly string[], echecs: readonly { rang: number }[]): string | null {
  const enEchec = new Set(echecs.map((echec) => echec.rang));
  for (let rang = fichiers.length - 1; rang >= 0; rang--) if (!enEchec.has(rang)) return fichiers[rang];
  return null;
}
