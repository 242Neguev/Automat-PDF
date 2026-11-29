// Pièces jointes d'un PDF dans le lecteur : leurs détails, et un nom de fichier sûr pour les
// enregistrer (comme le cœur, pieces_jointes.rs).
import type { PieceJointePdf } from "../coeur";
import { formaterTaille } from "./tailles";

/** Un nom de fichier sûr : sans dossier, sans caractère interdit par Windows, pas un nom réservé, pas vide. */
export function nomDeFichierSur(nom: string): string {
  let propre = nom.replace(/[\u0000-\u001f\u007f-\u009f<>:"/\\|?*]/g, "_").trim().replace(/[. ]+$/, "");
  const base = (propre.split(".")[0] ?? "").toUpperCase();
  if (/^(CON|PRN|AUX|NUL|COM\d|LPT\d)$/.test(base)) propre = `_${propre}`;
  propre = [...propre].slice(0, 150).join("");
  return propre.replace(/[._ ]/g, "") === "" ? "Pièce jointe" : propre;
}

/** Les détails d'une pièce jointe, sur une ligne : « 21 o · 28/11/2026 14:35 ». */
export function detailsPieceJointe(piece: PieceJointePdf): string {
  return [piece.taille !== null ? formaterTaille(piece.taille) : null, piece.modifiee].filter((d): d is string => !!d).join(" · ");
}
