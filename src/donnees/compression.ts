// Compresser (réglages avancés, 1.5.0) : les réglages de chaque niveau (les mêmes que le cœur,
// compression.rs), ceux que l'on choisit un à un, et ce qui pèse avant et après.
import type { PoidsPdf, ReglagesCompression, SortePoids } from "../coeur";

export type Niveau = "legere" | "moyenne" | "forte";

/** Bornes de la résolution (points par pouce) et de la qualité JPEG, comme le cœur. */
export const PPP_MIN = 50;
export const PPP_MAX = 600;
export const QUALITE_MIN = 10;
export const QUALITE_MAX = 95;
/** Les résolutions proposées. */
export const RESOLUTIONS = [72, 96, 150, 200, 300, 400, 600];

/** Ce que chaque niveau retire : les vignettes et les données privées ; le reste est gardé. */
const RETIRE_D_OFFICE = { vignettes: true, donneesPrivees: true, metadonnees: false, piecesJointes: false, balises: false };

export const REGLAGES: Record<Niveau, ReglagesCompression> = {
  legere: { images: true, ppp: 300, qualite: 85, ...RETIRE_D_OFFICE },
  moyenne: { images: true, ppp: 200, qualite: 72, ...RETIRE_D_OFFICE },
  forte: { images: true, ppp: 150, qualite: 60, ...RETIRE_D_OFFICE },
};

/** Un autre niveau choisi : ses images (résolution, qualité) ; ce que l'on a choisi de retirer reste. */
export function auNiveau(niveau: Niveau, actuels: ReglagesCompression): ReglagesCompression {
  const { ppp, qualite } = REGLAGES[niveau];
  return { ...actuels, images: true, ppp, qualite };
}

export function memesReglages(a: ReglagesCompression, b: ReglagesCompression): boolean {
  return (Object.keys(a) as (keyof ReglagesCompression)[]).every((cle) => a[cle] === b[cle]);
}

/** Les réglages à envoyer au cœur : rien quand ce sont ceux du niveau. */
export const reglagesAvances = (niveau: Niveau, reglages: ReglagesCompression): ReglagesCompression | null => (memesReglages(reglages, REGLAGES[niveau]) ? null : reglages);

/** La part d'une sorte dans le fichier : « 42 % », « < 1 % ». */
export function enPourcent(octets: number, total: number): string {
  if (total <= 0 || octets <= 0) return "0 %";
  const part = (octets / total) * 100;
  return part < 1 ? "< 1 %" : `${Math.round(part)} %`;
}

/** Les octets d'une sorte (0 si elle est absente). */
export const octetsDe = (poids: PoidsPdf, sorte: SortePoids) => poids.parts.find((part) => part.sorte === sorte)?.octets ?? 0;

/**
 * Avant et après la compression, sorte par sorte : celles qui ont changé d'au moins 1 % du fichier
 * d'avant (ou qui ont disparu), de la plus allégée à la moins allégée.
 */
export function comparaison(avant: PoidsPdf, apres: PoidsPdf): { sorte: SortePoids; avant: number; apres: number }[] {
  const sortes = [...new Set([...avant.parts, ...apres.parts].map((part) => part.sorte))];
  return sortes
    .map((sorte) => ({ sorte, avant: octetsDe(avant, sorte), apres: octetsDe(apres, sorte) }))
    .filter((ligne) => ligne.avant !== ligne.apres && (Math.abs(ligne.avant - ligne.apres) >= avant.total / 100 || (ligne.apres === 0 && ligne.avant > 0)))
    .sort((a, b) => b.avant - b.apres - (a.avant - a.apres));
}
