// Fichiers reçus du système (clic droit dans l'Explorateur ou le Finder, glisser-déposer) : chaque outil dit ce qu'il en fait.
import { useEffect, useRef } from "react";

export type SorteFichier = "pdf" | "image" | "office" | "liste";

const EXTENSIONS: Record<SorteFichier, string[]> = {
  pdf: ["pdf"],
  image: ["jpg", "jpeg", "png", "webp", "tif", "tiff", "bmp", "gif"],
  office: ["doc", "docx", "docm", "dot", "dotx", "rtf", "odt", "xls", "xlsx", "xlsm", "xlsb", "ods", "ppt", "pptx", "pptm", "pps", "ppsx", "odp"],
  liste: ["xlsx", "xlsm", "xls", "ods", "csv", "tsv", "txt"],
};

/** Toutes les extensions qu'un outil au moins accepte. */
export const TOUTES_EXTENSIONS = [...new Set(Object.values(EXTENSIONS).flat())];

/** Ce qu'est un fichier, d'après son extension ; un classeur Excel est à la fois document Office et liste. */
export function sortesDe(chemin: string): SorteFichier[] {
  const extension = chemin.split(".").pop()?.toLowerCase() ?? "";
  return (Object.keys(EXTENSIONS) as SorteFichier[]).filter((sorte) => EXTENSIONS[sorte].includes(extension));
}

/** Les fichiers d'une sorte, parmi ceux reçus. */
export const dela = (fichiers: string[], sorte: SorteFichier) => fichiers.filter((fichier) => sortesDe(fichier).includes(sorte));

const gestionnaires = new Map<string, (fichiers: string[]) => void>();
/** Pages confiées par le lecteur avec leur PDF (voir `confierPage`). */
const pagesConfiees = new Map<string, number>();

/** L'outil `outil` reçoit les fichiers qui lui sont confiés (déjà triés : il les accepte). */
export function useFichiersRecus(outil: string, gestionnaire: (fichiers: string[]) => void) {
  const actuel = useRef(gestionnaire);
  actuel.current = gestionnaire;
  useEffect(() => {
    const appel = (fichiers: string[]) => actuel.current(fichiers);
    gestionnaires.set(outil, appel);
    return () => {
      if (gestionnaires.get(outil) === appel) gestionnaires.delete(outil);
    };
  }, [outil]);
}

/** Confie des fichiers à un outil ; `false` s'il ne sait pas les recevoir. */
export function transmettre(outil: string, fichiers: string[]): boolean {
  const gestionnaire = gestionnaires.get(outil);
  try {
    gestionnaire?.(fichiers);
  } finally {
    // Une page confiée ne vaut que pour cette remise.
    pagesConfiees.clear();
  }
  return gestionnaire !== undefined;
}

/**
 * La page (à partir de 0) que le lecteur montrait de ce PDF quand il l'a confié à un outil : un
 * outil qui choisit des pages peut partir de celle-là. Elle ne vaut que pour la remise qui suit.
 */
export function confierPage(chemin: string, page: number) {
  pagesConfiees.set(chemin, page);
}

/** La page confiée avec ce PDF (à lire dès sa réception, avant tout `await`). */
export const pageConfiee = (chemin: string): number | undefined => pagesConfiees.get(chemin);

/** Événement : un outil en fait ouvrir un autre, avec des fichiers (l'application le reçoit). */
export const OUTIL_DEMANDE = "automat-pdf:outil-demande";

export interface DemandeOutil {
  outil: string;
  fichiers: string[];
}

/** Ouvre l'outil `outil` avec ces fichiers, comme le fait le lecteur. */
export function demanderOutil(outil: string, fichiers: string[]) {
  window.dispatchEvent(new CustomEvent<DemandeOutil>(OUTIL_DEMANDE, { detail: { outil, fichiers } }));
}

/** Événement : un outil (Rechercher dans des PDF) fait ouvrir un PDF dans le lecteur, à un passage trouvé. */
export const LECTURE_DEMANDEE = "automat-pdf:lecture-demandee";

/**
 * Ce qu'un outil demande au lecteur : un PDF à un passage (Rechercher dans des PDF : ce qu'il faut y
 * chercher, et l'occurrence à montrer, sa page à partir de 0 et son rang dans la page, comme le
 * lecteur les compte) ; ou un PDF à ouvrir en mode « Formulaire » (Créer un formulaire).
 */
export type DemandeLecture =
  | { sorte: "passage"; chemin: string; recherche: string; page: number; rang: number }
  | { sorte: "formulaire"; chemin: string }
  /** Lire à voix haute (1.2.0, depuis la recherche de l'accueil) : le panneau de la voix s'ouvre. */
  | { sorte: "voix"; chemin: string }
  /** Modifier les signets (1.5.0, depuis la recherche de l'accueil) : le mode Annoter, sur les signets. */
  | { sorte: "signets"; chemin: string }
  /** Ajouter un lien (1.5.0, depuis la recherche de l'accueil) : le mode Annoter, l'outil Lien. */
  | { sorte: "liens"; chemin: string };

/** Fait ouvrir un PDF dans le lecteur, la recherche faite, à l'occurrence donnée. */
export function demanderLecture(demande: DemandeLecture) {
  window.dispatchEvent(new CustomEvent<DemandeLecture>(LECTURE_DEMANDEE, { detail: demande }));
}
