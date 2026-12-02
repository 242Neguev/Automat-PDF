// Liens de l'éditeur (1.5.0) : ceux que l'on crée, et ceux du PDF que l'on fait mener ailleurs ou
// que l'on supprime. Un lien mène à une page du document, à une page web ou à une adresse e-mail ;
// le cœur n'écrit que ces adresses-là (navigation.rs, adresse_sure).
import type { DestinationPdf, LienPdf } from "../coeur";
import { nouvelId, type Annotation, type Zone } from "./annotations";

/** Où mène un lien : une page (et la hauteur visée, si le PDF la donne), ou une adresse. */
export interface CibleLien {
  destination: DestinationPdf | null;
  adresse: string | null;
}

export type GenreCible = "page" | "site" | "email";

/** Ce que l'on saisit pour la cible d'un lien ; `page` à partir de 1. */
export interface SaisieCible {
  genre: GenreCible;
  page: number;
  site: string;
  email: string;
}

/** Caractères qu'une adresse n'a jamais (le cœur les refuse aussi). */
const INTERDITS = /[\s"<>\\`]/u;

/**
 * Une page web saisie, prête pour le PDF : gardée telle quelle avec « https:// » ou « http:// » ;
 * « exemple.com/tarifs » devient « https://exemple.com/tarifs ». Null si ce n'en est pas une
 * (un autre protocole, des espaces, un mot seul).
 */
export function adresseWeb(saisie: string): string | null {
  const texte = saisie.trim();
  if (texte === "" || texte.length > 2000 || INTERDITS.test(texte)) return null;
  if (/^https?:\/\/[^/?#]+/iu.test(texte)) return texte;
  // Un nom de domaine (avec au moins un point), un port, puis un chemin.
  if (/^[\p{L}\p{N}-]+(\.[\p{L}\p{N}-]+)+(:\d{1,5})?([/?#].*)?$/u.test(texte)) return `https://${texte}`;
  return null;
}

/** Une adresse e-mail saisie (« mailto: » ou non), prête pour le PDF : « mailto:… » ; null si ce n'en est pas une. */
export function adresseEmail(saisie: string): string | null {
  const texte = saisie.trim().replace(/^mailto:/iu, "");
  if (texte.length > 300 || INTERDITS.test(texte)) return null;
  return /^[^@]+@[^@.]+(\.[^@.]+)+$/u.test(texte) ? `mailto:${texte}` : null;
}

/** La cible saisie, ou null si elle n'est pas complète : page hors du document, adresse incorrecte. */
export function cibleDe(saisie: SaisieCible, nombrePages: number): CibleLien | null {
  switch (saisie.genre) {
    case "page":
      return Number.isInteger(saisie.page) && saisie.page >= 1 && saisie.page <= nombrePages ? { destination: { page: saisie.page - 1, y: null }, adresse: null } : null;
    case "site": {
      const adresse = adresseWeb(saisie.site);
      return adresse ? { destination: null, adresse } : null;
    }
    case "email": {
      const adresse = adresseEmail(saisie.email);
      return adresse ? { destination: null, adresse } : null;
    }
  }
}

/** Ce que l'on saisit d'abord : la cible d'un lien existant, ou `page` pour un nouveau lien. */
export function saisieDe(cible: CibleLien | null, page: number): SaisieCible {
  const vide: SaisieCible = { genre: "page", page, site: "", email: "" };
  if (cible?.destination) return { ...vide, page: cible.destination.page + 1 };
  if (cible?.adresse && /^mailto:/iu.test(cible.adresse)) return { ...vide, genre: "email", email: cible.adresse.replace(/^mailto:/iu, "") };
  if (cible?.adresse) return { ...vide, genre: "site", site: cible.adresse };
  return vide;
}

/** La même saisie : ce qui compte pour son genre. */
export function memeSaisie(a: SaisieCible, b: SaisieCible): boolean {
  if (a.genre !== b.genre) return false;
  if (a.genre === "page") return a.page === b.page;
  return a.genre === "site" ? a.site.trim() === b.site.trim() : a.email.trim() === b.email.trim();
}

/** Deux cibles égales (page et hauteur, ou adresse). */
export function memeCible(a: CibleLien, b: CibleLien): boolean {
  return a.adresse === b.adresse && a.destination?.page === b.destination?.page && (a.destination?.y ?? null) === (b.destination?.y ?? null);
}

/** Les liens du PDF tels que l'historique les laisse : sans ceux supprimés, avec leur nouvelle cible. */
export function liensAffiches(liens: LienPdf[], annotations: Annotation[]): LienPdf[] {
  const supprimes = new Set<string>();
  const cibles = new Map<string, CibleLien>();
  for (const annotation of annotations) {
    if (annotation.sorte === "suppression") supprimes.add(annotation.cible);
    else if (annotation.sorte === "lienPdf") cibles.set(annotation.cible, { destination: annotation.destination, adresse: annotation.adresse });
  }
  return liens.filter((lien) => !supprimes.has(lien.id)).map((lien) => ({ ...lien, ...cibles.get(lien.id) }));
}

/** Les liens créés sur cette page, comme ceux du PDF : le lecteur les suit déjà. */
export function liensCrees(annotations: Annotation[], page: number): LienPdf[] {
  return annotations.flatMap((a) => (a.sorte === "lien" && a.page === page ? [{ id: a.id, ...a.zone, destination: a.destination, adresse: a.adresse }] : []));
}

/**
 * Le lien du PDF `origine` (tel qu'il a été reçu) mène à `cible` : une seule étape par lien dans
 * l'historique (la dernière cible), retirée quand il revient à sa cible d'origine.
 */
export function redirigerLienPdf(annotations: Annotation[], origine: LienPdf, page: number, cible: CibleLien): Annotation[] {
  const autres = annotations.filter((a) => !(a.sorte === "lienPdf" && a.cible === origine.id));
  return memeCible(origine, cible) ? autres : [...autres, { id: nouvelId(), sorte: "lienPdf", page, cible: origine.id, destination: cible.destination, adresse: cible.adresse }];
}

/**
 * La cible que propose le texte du lien : une adresse e-mail, ou une page web écrite avec
 * « www. » ou « https:// » (sans la ponctuation qui la suit dans la phrase) ; rien sinon.
 */
export function cibleProposee(texte: string): CibleLien | null {
  const mot = texte.trim().replace(/^[(«"']+|[)»"'.,;:!?]+$/gu, "");
  const email = mot.includes("@") ? adresseEmail(mot) : null;
  if (email) return { destination: null, adresse: email };
  const web = /^(https?:\/\/|www\.)/iu.test(mot) ? adresseWeb(mot) : null;
  return web ? { destination: null, adresse: web } : null;
}

/** La zone d'un mot cliqué, un peu plus large : un lien sur un seul mot se pose d'un clic. */
export function zoneDuMot(mot: { x: number; y: number; longueur: number; taille: number }): Zone {
  return { x: mot.x - 1, y: mot.y - 1, largeur: mot.longueur + 2, hauteur: mot.taille + 2 };
}
