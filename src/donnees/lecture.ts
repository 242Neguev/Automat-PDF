// Lire à voix haute (1.2.0) : le texte d'une page, mot par mot dans l'ordre de lecture, découpé
// en phrases à dire l'une après l'autre ; chaque phrase garde la place de ses mots, pour surligner
// celui que la voix prononce. Les voix sont celles de l'ordinateur, et seulement celles qui ne
// passent pas par Internet.

/** Ce qu'il faut d'un mot de la page pour le lire ; sa taille et sa graisse séparent un titre du texte. */
export interface MotALire {
  texte: string;
  debutLigne: boolean;
  taille?: number;
  gras?: boolean;
}

/** Une phrase à dire : son texte, et, pour chaque mot de la page qu'elle lit, où il commence dans ce texte. */
export interface Phrase {
  texte: string;
  reperes: { mot: number; debut: number }[];
}

/** Une phrase s'arrête après un mot qui finit par ., !, ?, … (guillemet ou parenthèse fermante compris). */
const FIN_DE_PHRASE = /[.!?…]["»”’)\]]*$/;
/** Une abréviation suivie d'un point (« M. Paul », « Dr. », « art. ») : la phrase continue. */
const ABREVIATION = /^(?:\p{Lu}|MM|Mme|Mlle|Dr|Pr|Me|St|Ste|art|av|bd|cf|chap|env|ex|fig|p|pp|réf|tél|vol)\.$/u;
/** Un mot fait seulement de ce qui ferme une phrase (le « » » français, séparé par une espace). */
const FERMANT = /^["»”’)\]]+$/;
/**
 * Un mot qui finit la ligne par un trait d'union : « docu- » puis « ment » se lisent « document » ;
 * « Jean- » puis « Pierre », « Jean-Pierre » (une majuscule : un vrai trait d'union, gardé).
 */
const COUPE = /[-\u00ad]$/;
/** Un nombre de caractères au-delà duquel une phrase est dite en deux fois (les voix supportent mal les très longues). */
export const LONGUEUR_MAX = 220;

/**
 * Découpe les mots d'une page en phrases. Les lignes se suivent comme un texte continu ; un mot coupé
 * en fin de ligne est recollé à la suite. Une ligne suivie d'une autre d'une autre taille ou d'une autre
 * graisse (un titre, puis le texte) finit sa phrase. Une phrase trop longue est dite en plusieurs fois,
 * entre deux mots.
 */
export function decouper(mots: MotALire[], max = LONGUEUR_MAX): Phrase[] {
  const phrases: Phrase[] = [];
  let courante: Phrase = { texte: "", reperes: [] };
  const fermer = () => {
    if (courante.texte.trim() !== "") phrases.push({ ...courante, texte: courante.texte.trim() });
    courante = { texte: "", reperes: [] };
  };
  let recoller = false;
  let finEnAttente = false;
  mots.forEach((mot, rang) => {
    const texte = mot.texte.trim();
    if (texte === "") return;
    const suivant = mots[rang + 1]?.texte.trim() ?? "";
    // Fin de ligne sur un trait d'union, la suite à la ligne : les deux morceaux font un seul mot.
    const coupe = COUPE.test(texte) && texte.length > 1 && suivant !== "" && mots[rang + 1].debutLigne;
    const sansTrait = coupe && /^\p{Ll}/u.test(suivant);
    if (courante.texte !== "" && !recoller) courante.texte += " ";
    courante.reperes.push({ mot: rang, debut: courante.texte.length });
    courante.texte += sansTrait ? texte.slice(0, -1) : texte;
    recoller = coupe;
    if (coupe) return;
    // La phrase finit ici, ou après le guillemet ou la parenthèse qui la ferme ; un titre aussi.
    const apres = mots[rang + 1];
    const changeDeStyle = apres !== undefined && apres.debutLigne && (Math.abs((mot.taille ?? 0) - (apres.taille ?? 0)) > 0.5 || (mot.gras ?? false) !== (apres.gras ?? false));
    const fin = (FIN_DE_PHRASE.test(texte) && !ABREVIATION.test(texte)) || (finEnAttente && FERMANT.test(texte)) || changeDeStyle;
    finEnAttente = fin && FERMANT.test(suivant);
    if ((fin && !finEnAttente) || courante.texte.length >= max) fermer();
  });
  fermer();
  return phrases;
}

/** Le mot de la page qui commence au caractère `indice` de la phrase, ou juste avant. */
export function motAuCaractere(phrase: Phrase, indice: number): number | null {
  let trouve: number | null = null;
  for (const repere of phrase.reperes) {
    if (repere.debut > indice) break;
    trouve = repere.mot;
  }
  return trouve ?? phrase.reperes[0]?.mot ?? null;
}

/** Ce qu'il faut d'une voix du système (SpeechSynthesisVoice). */
export interface Voix {
  name: string;
  lang: string;
  localService: boolean;
  default: boolean;
}

/**
 * Les voix proposées : seulement celles de l'ordinateur (une voix « en ligne » enverrait le texte sur
 * Internet), les françaises d'abord (France, puis les autres), puis les autres langues.
 */
export function voixProposees<V extends Voix>(voix: V[]): V[] {
  const rang = (v: V) => (langueDe(v).startsWith("fr-fr") ? 0 : langueDe(v).startsWith("fr") ? 1 : 2);
  return voix.filter((v) => v.localService).sort((a, b) => rang(a) - rang(b) || a.lang.localeCompare(b.lang) || a.name.localeCompare(b.name));
}

/** La voix à prendre : celle choisie la dernière fois, sinon la première française, sinon celle du système. */
export function voixParDefaut<V extends Voix>(proposees: V[], gardee: string | null): V | null {
  return proposees.find((v) => v.name === gardee) ?? proposees.find((v) => langueDe(v).startsWith("fr")) ?? proposees.find((v) => v.default) ?? proposees[0] ?? null;
}

/** La langue d'une voix, en minuscules (« fr-fr ») ; certains systèmes l'écrivent « fr_FR ». */
const langueDe = (voix: Voix) => voix.lang.toLowerCase().replace("_", "-");

/** Le nom d'une langue (« fr-CA ») dans une autre (« fr ») : « français (Canada) ». */
function nomDeLangue(dans: string, code: string): string | null {
  try {
    return new Intl.DisplayNames([dans], { type: "language", languageDisplay: "standard" }).of(code) ?? null;
  } catch {
    // Une langue que le système ne sait pas nommer.
    return null;
  }
}

/**
 * « Hortense — français (France) ». Le nom perd ce qui répète la langue : « Microsoft Hortense -
 * French (France) » (Windows) donne Hortense, « Eddy (français (France)) » (macOS) Eddy.
 */
export function libelleVoix(voix: Voix): string {
  const code = voix.lang.replace("_", "-");
  const langue = nomDeLangue("fr", code) ?? voix.lang;
  // La langue seule, en français ou en anglais (« français », « French ») : entre parenthèses, elle se répète.
  const base = code.split("-")[0];
  const repetee = [nomDeLangue("fr", base), nomDeLangue("en", base)].flatMap((nom) => (nom ? [nom.toLowerCase()] : []));
  let nom = voix.name.replace(/^Microsoft\s+/, "").replace(/\s+-\s+[^-]+$/, "");
  const entre = /^(.+?)\s*\((.+)\)$/.exec(nom);
  if (entre && repetee.some((r) => entre[2].toLowerCase().startsWith(r))) nom = entre[1];
  return `${nom.trim() || voix.name} — ${langue}`;
}
