// Vidéos et sons d'un PDF (1.4.0) : ce que fait le clic sur chacun, dit dans son libellé.
import type { MediaPdf } from "../coeur";
import { textes } from "../textes";

const t = textes.lecteur.medias;

/**
 * Le libellé d'un média : le lire (vidéo) ou l'écouter (son) ; l'enregistrer quand le lecteur ne
 * joue pas son format ; l'ouvrir sur Internet ; ou dire qu'il n'est pas dans le PDF.
 */
export function titreDe(media: Pick<MediaPdf, "nom" | "sorte" | "source">): string {
  switch (media.source) {
    case "lisible":
      return media.sorte === "son" ? t.ecouter(media.nom) : t.lire(media.nom);
    case "format":
      return t.enregistrer(media.nom);
    case "internet":
      return t.internet(media.nom);
    case "absent":
      return t.absent(media.nom);
  }
}
