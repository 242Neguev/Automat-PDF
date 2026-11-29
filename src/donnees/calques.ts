// Calques d'un PDF dans le lecteur : les lignes du panneau, la visibilité de chacun (à l'ouverture,
// puis choisie), et ce que le cœur reçoit pour l'affichage (en mémoire seulement : le fichier ne
// change pas).
import type { CalquesPdf, ElementCalque, VisibiliteCalque } from "../coeur";

/** La visibilité de chaque calque, par repère. */
export type Visibilites = Record<string, boolean>;

/** Une ligne du panneau des calques : un calque, ou le titre d'un groupe ; son niveau dit sa place. */
export type LigneCalque = { sorte: "calque"; repere: string; nom: string; niveau: number; verrouille: boolean } | { sorte: "groupe"; titre: string; niveau: number };

/** Les lignes du panneau, dans l'ordre du PDF : chaque calque, puis ceux rangés sous lui. */
export function lignesCalques(elements: ElementCalque[], niveau = 0): LigneCalque[] {
  return elements.flatMap((element): LigneCalque[] =>
    element.sorte === "calque"
      ? [{ sorte: "calque", repere: element.repere, nom: element.nom, niveau, verrouille: element.verrouille }, ...lignesCalques(element.enfants, niveau + 1)]
      : [{ sorte: "groupe", titre: element.titre, niveau }, ...lignesCalques(element.enfants, niveau + 1)],
  );
}

/** La visibilité de chaque calque à l'ouverture du PDF. */
export function visibilitesDOrigine(calques: CalquesPdf): Visibilites {
  const visibilites: Visibilites = {};
  const parcourir = (elements: ElementCalque[]) => {
    for (const element of elements) {
      if (element.sorte === "calque") visibilites[element.repere] = element.visible;
      parcourir(element.enfants);
    }
  };
  parcourir(calques.elements);
  return visibilites;
}

/** Montre ou masque un calque. Montré, un calque d'un groupe exclusif (un seul à la fois) masque les autres. */
export function basculer(visibilites: Visibilites, calques: CalquesPdf, repere: string, visible: boolean): Visibilites {
  const apres = { ...visibilites, [repere]: visible };
  if (visible) {
    for (const groupe of calques.exclusifs.filter((g) => g.includes(repere))) {
      for (const autre of groupe) if (autre !== repere) apres[autre] = false;
    }
  }
  return apres;
}

/** Ce que le cœur reçoit : null quand l'affichage est celui du PDF, sinon les calques qui en changent. */
export function choixPourLeCoeur(visibilites: Visibilites, origine: Visibilites): VisibiliteCalque[] | null {
  const changes = Object.entries(visibilites)
    .filter(([repere, visible]) => origine[repere] !== visible)
    .map(([repere, visible]) => ({ repere, visible }));
  return changes.length === 0 ? null : changes;
}

/** Le nombre de calques du panneau. */
export const nombreDeCalques = (calques: CalquesPdf) => lignesCalques(calques.elements).filter((ligne) => ligne.sorte === "calque").length;
