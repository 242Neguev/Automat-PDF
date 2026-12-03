// Vérifier l'accessibilité (1.6.0) : le résumé d'une vérification, ses règles rangées par
// catégorie, et ce que l'on dit d'une règle en défaut (ses pages, ses exemples en mots de tous les
// jours).
import type { BilanAccessibilite, CategorieRegle, DescriptionImage, ImageADecrire, RegleAccessibilite, VerificationAccessibilite } from "../coeur";
import { textes } from "../textes";

const t = textes.accessibilite;

/** Les catégories, dans l'ordre montré (le même que le cœur, accessibilite.rs). */
export const CATEGORIES: readonly CategorieRegle[] = ["document", "pages", "formulaires", "textesDeRemplacement", "tableaux", "listes", "titres"];

/** Combien de règles à corriger, à vérifier soi-même, respectées, sans objet. */
export function resume(verification: VerificationAccessibilite) {
  const compter = (etat: RegleAccessibilite["etat"]) => verification.regles.filter((regle) => regle.etat === etat).length;
  return { aCorriger: compter("echec"), manuels: compter("manuel"), reussies: compter("reussi"), sansObjet: compter("sansObjet") };
}

/**
 * Les règles de chaque catégorie, dans leur ordre : celles à corriger d'abord, puis celles à
 * vérifier soi-même, puis les respectées ; les règles sans objet seulement si demandé. Une
 * catégorie qui n'en a plus est retirée.
 */
export function parCategorie(verification: VerificationAccessibilite, avecSansObjet: boolean): { categorie: CategorieRegle; regles: RegleAccessibilite[] }[] {
  const rang = { echec: 0, manuel: 1, reussi: 2, sansObjet: 3 } as const;
  return CATEGORIES.map((categorie) => ({
    categorie,
    regles: verification.regles
      .filter((regle) => regle.categorie === categorie && (avecSansObjet || regle.etat !== "sansObjet"))
      .sort((a, b) => rang[a.etat] - rang[b.etat]),
  })).filter((groupe) => groupe.regles.length > 0);
}

/** Des pages écrites court : « 1, 3 à 5, 8, 9 » (trois pages ou plus qui se suivent : « 3 à 5 »). */
export function plages(pages: readonly number[]): string {
  const triees = [...new Set(pages)].sort((a, b) => a - b);
  const morceaux: string[] = [];
  for (let debut = 0; debut < triees.length; ) {
    let fin = debut;
    while (fin + 1 < triees.length && triees[fin + 1] === triees[fin] + 1) fin += 1;
    if (fin - debut >= 2) morceaux.push(`${triees[debut]}${t.a}${triees[fin]}`);
    else for (let i = debut; i <= fin; i++) morceaux.push(String(triees[i]));
    debut = fin + 1;
  }
  return morceaux.join(", ");
}

/** Un exemple du cœur, en mots de tous les jours quand on sait le dire. */
export function exempleLisible(exemple: string): string {
  const connu = t.exemplesLisibles[exemple];
  if (connu) return connu;
  const premier = /^premier titre : H(\d)$/.exec(exemple);
  if (premier) return t.premierTitre(premier[1]);
  const saut = /^H(\d) puis H(\d)$/.exec(exemple);
  if (saut) return t.titresQuiSautent(saut[1], saut[2]);
  if (/^\d+(, \d+)+$/.test(exemple)) return t.colonnesParLigne(exemple);
  return exemple;
}

/** Ce que l'on dit d'une règle en défaut : ses pages, puis ses exemples. */
export function details(regle: RegleAccessibilite): string[] {
  const lignes: string[] = [];
  if (regle.pages.length === 1) lignes.push(t.pageConcernee(String(regle.pages[0])));
  else if (regle.pages.length > 1) lignes.push(t.pagesConcernees(plages(regle.pages)));
  if (regle.exemples.length > 0) lignes.push(t.exemples(regle.exemples.map(exempleLisible).join(" ; ")));
  return lignes;
}

// ------------------------------------------------------------------ Rendre accessible

/** Les langues proposées : leur code (BCP 47) et leur nom. */
export const LANGUES: readonly { code: string; nom: string }[] = [
  { code: "fr-FR", nom: "Français" },
  { code: "en-US", nom: "Anglais" },
  { code: "en-GB", nom: "Anglais britannique" },
  { code: "es-ES", nom: "Espagnol" },
  { code: "pt-PT", nom: "Portugais" },
  { code: "de-DE", nom: "Allemand" },
  { code: "it-IT", nom: "Italien" },
  { code: "nl-NL", nom: "Néerlandais" },
  { code: "ar", nom: "Arabe" },
  { code: "zh-CN", nom: "Chinois" },
  { code: "ln", nom: "Lingala" },
  { code: "kg", nom: "Kikongo" },
  { code: "sw", nom: "Swahili" },
];

/** Une langue écrite comme il faut (« fr », « fr-FR »…), comme le vérifie le cœur. */
export const langueValable = (langue: string) => /^[A-Za-z]{2,8}(-[A-Za-z0-9]{1,8})*$/.test(langue.trim());

/** Les langues à proposer : celles de la liste, et celle du PDF si elle n'y est pas. */
export function langues(duPdf: string | null): { value: string; label: string }[] {
  const liste = LANGUES.map((langue) => ({ value: langue.code, label: `${langue.nom} (${langue.code})` }));
  const sienne = duPdf?.trim();
  if (sienne && langueValable(sienne) && !LANGUES.some((langue) => langue.code.toLowerCase() === sienne.toLowerCase())) liste.push({ value: sienne, label: sienne });
  return liste;
}

/** La langue de départ : celle du PDF (écrite comme dans la liste), sinon le français. */
export function langueDeDepart(duPdf: string | null): string {
  const sienne = duPdf?.trim() ?? "";
  if (!langueValable(sienne)) return "fr-FR";
  return LANGUES.find((langue) => langue.code.toLowerCase() === sienne.toLowerCase())?.code ?? sienne;
}

/** Ce que l'on a écrit pour une image. */
export interface Saisie {
  texte: string;
  decorative: boolean;
}

/** Les descriptions envoyées au cœur : chaque image décrite ou décorative (une image d'un PDF déjà balisé ne peut pas être décorative). */
export function descriptionsEnvoyees(images: readonly ImageADecrire[], saisies: Record<string, Saisie>, balise: boolean): DescriptionImage[] {
  return images.map((image) => {
    const saisie = saisies[image.id];
    return { id: image.id, texte: saisie?.texte.trim() ?? image.alt ?? "", decorative: !balise && !!saisie?.decorative };
  });
}

/** Les images qui ne seront pas décrites. */
export const nonDecrites = (descriptions: readonly DescriptionImage[]) => descriptions.filter((description) => !description.decorative && !description.texte.trim()).length;

/** « Rapport.pdf » : « Rapport - accessible.pdf ». */
export const nomAccessible = (nom: string) => t.rendre.nomFichier(nom.replace(/\.pdf$/i, ""));

/** Ce que l'on dit de ce que « Rendre accessible » a fait ; `attention` s'il reste des règles à corriger. */
export function detailsDuBilan(bilan: BilanAccessibilite, verification: VerificationAccessibilite): { details: string[]; attention: boolean } {
  const d = t.rendre.details;
  const details: string[] = [];
  if (bilan.balise) {
    details.push(d.balise(bilan.titres, bilan.paragraphes));
    if (bilan.listes + bilan.tableaux > 0) details.push(d.listesTableaux(bilan.listes, bilan.tableaux));
    if (bilan.colonnes > 0) details.push(d.colonnes(bilan.colonnes));
  }
  if (bilan.imagesDecrites + bilan.imagesDecoratives > 0) details.push(d.images(bilan.imagesDecrites, bilan.imagesDecoratives));
  if (bilan.decorations > 0) details.push(d.decorations(bilan.decorations));
  if (bilan.liens + bilan.champs > 0) details.push(d.liensChamps(bilan.liens, bilan.champs));
  if (bilan.medias > 0) details.push(d.medias(bilan.medias));
  if (bilan.policesIncorporees.length > 0) details.push(d.polices(bilan.policesIncorporees));
  const reste = resume(verification).aCorriger;
  if (bilan.pdfua) details.push(d.pdfua);
  else if (reste > 0) details.push(d.reste(reste));
  return { details, attention: reste > 0 };
}
