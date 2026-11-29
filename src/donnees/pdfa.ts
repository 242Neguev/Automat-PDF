// Archiver en PDF/A (outil « Archiver en PDF/A ») : la norme de la copie, et ce qui change dans
// l'ordre montré, ce qui demande de l'attention d'abord.
import type { ExamenPdfa } from "../coeur";

export type Changement =
  | { sorte: "absentes"; polices: string[]; pages: number[] }
  | { sorte: "piecesJointes"; noms: string[]; gardees: boolean }
  | { sorte: "polices"; polices: string[] }
  | { sorte: "actions"; nombre: number }
  | { sorte: "annotations"; nombre: number }
  | { sorte: "restrictions" }
  | { sorte: "cmjn" };

/** La norme de la copie : PDF/A-3b quand on garde des pièces jointes, PDF/A-2b sinon. */
export const normeChoisie = (examen: ExamenPdfa, garder: boolean) => (garder && examen.piecesJointes.length > 0 ? "PDF/A-3b" : "PDF/A-2b");

/** Ce qui change dans la copie : pages en image, pièces jointes, polices, actions, commentaires… */
export function changements(examen: ExamenPdfa, garder: boolean): Changement[] {
  const liste: Changement[] = [];
  if (examen.pagesEnImage.length > 0) liste.push({ sorte: "absentes", polices: examen.policesAbsentes, pages: examen.pagesEnImage });
  if (examen.piecesJointes.length > 0) liste.push({ sorte: "piecesJointes", noms: examen.piecesJointes, gardees: garder });
  if (examen.policesIncorporees.length > 0) liste.push({ sorte: "polices", polices: examen.policesIncorporees });
  if (examen.actionsRetirees > 0) liste.push({ sorte: "actions", nombre: examen.actionsRetirees });
  if (examen.annotationsRetirees > 0) liste.push({ sorte: "annotations", nombre: examen.annotationsRetirees });
  if (examen.restrictionsRetirees) liste.push({ sorte: "restrictions" });
  if (examen.couleursCmjn) liste.push({ sorte: "cmjn" });
  return liste;
}

/** Ce changement appelle-t-il l'attention (encadré orange) : des pages en image, des pièces jointes retirées ? */
export const aSurveiller = (changement: Changement) => changement.sorte === "absentes" || (changement.sorte === "piecesJointes" && !changement.gardees);
