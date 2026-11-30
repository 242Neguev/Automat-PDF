// Recherche d'une tâche avec les mots de tous les jours : « signer », « alléger », « réunir »…

/** Mots d'un texte, sans accents ni majuscules, coupés aux espaces et à la ponctuation. */
export function mots(texte: string): string[] {
  return texte
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    // « PDF/A », « pdf-a » : un seul mot, celui du format d'archivage.
    .replace(/\bpdf[\/-]a\b/g, "pdfa")
    .split(/[^a-z0-9]+/)
    .filter(Boolean);
}

/** Petits mots qui ne disent rien de la tâche cherchée (« je veux mettre un mot de passe »). */
const VIDES = new Set(["a", "au", "aux", "avec", "ce", "ces", "comment", "d", "dans", "de", "des", "du", "en", "et", "faire", "je", "j", "l", "la", "le", "les", "ma", "mes", "mon", "par", "pour", "sur", "un", "une", "vers", "veux", "voudrais"]);

/**
 * Ce que vaut un mot cherché face à un mot de l'outil : 2 s'il est le même, 1 s'il en est le début
 * (« sign » : « signer ») ou s'il en est un pluriel, 0 sinon.
 */
function valeur(cherche: string, mot: string): number {
  if (mot === cherche) return 2;
  return mot.startsWith(cherche) || (mot.length >= 4 && cherche.startsWith(mot)) ? 1 : 0;
}

/**
 * Combien de paires de mots cherchés, qui se suivent dans la recherche, se suivent aussi, dans le
 * même ordre, dans une des phrases du texte (séparées par « · » ou une virgule) ?
 */
function paires(cherches: string[], texte: string): number {
  const phrases = texte.split(/[·,;]/).map((phrase) => mots(phrase).filter((mot) => !VIDES.has(mot)));
  let trouvees = 0;
  for (let rang = 1; rang < cherches.length; rang++) {
    const [avant, apres] = [cherches[rang - 1], cherches[rang]];
    if (phrases.some((siens) => siens.some((mot, i) => i + 1 < siens.length && valeur(avant, mot) > 0 && valeur(apres, siens[i + 1]) > 0))) trouvees++;
  }
  return trouvees;
}

/**
 * Éléments qui correspondent le mieux à la recherche, dans leur ordre ; `null` quand il n'y a rien
 * à chercher. Chaque élément est décrit par son texte (titre, description, mots-clés), fait de
 * phrases séparées par « · » ou une virgule. Deux mots cherchés qui se suivent dans une phrase,
 * dans le même ordre, valent un point de plus : « pdf en excel » mène à « PDF en Excel », « excel
 * en pdf » à « Office en PDF ».
 */
export function chercher<T>(recherche: string, elements: T[], texte: (element: T) => string): T[] | null {
  const cherches = mots(recherche).filter((mot) => !VIDES.has(mot));
  if (cherches.length === 0) return null;
  const scores = elements.map((element) => {
    const description = texte(element);
    const siens = mots(description);
    const score = cherches.reduce((total, cherche) => total + Math.max(0, ...siens.map((mot) => valeur(cherche, mot))), 0);
    return score + paires(cherches, description);
  });
  const meilleur = Math.max(0, ...scores);
  return meilleur === 0 ? [] : elements.filter((_, i) => scores[i] === meilleur);
}
