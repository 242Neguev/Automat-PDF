// Signer avec un certificat (1.0.0) : la date montrée dans la signature, celles de validité d'un
// certificat, et la place d'une signature visible sur la page (en fractions de la page).

/** La place d'une signature visible, en fractions de la page affichée. */
export interface Place {
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}

/** En bas à droite, comme la plupart des documents se signent. */
export const PLACE_PAR_DEFAUT: Place = { x: 0.52, y: 0.84, largeur: 0.42, hauteur: 0.085 };
/** La plus petite signature visible, en fractions de la page. */
const MIN = { largeur: 0.12, hauteur: 0.03 };

const borner = (valeur: number, min: number, max: number) => Math.min(Math.max(valeur, min), Math.max(min, max));
const deux = (n: number) => String(n).padStart(2, "0");

/** La date et l'heure montrées dans la signature : « 30/11/2026 à 14:05 ». */
export function dateAffichee(date: Date): string {
  return `${deux(date.getDate())}/${deux(date.getMonth() + 1)}/${date.getFullYear()} à ${deux(date.getHours())}:${deux(date.getMinutes())}`;
}

/** Une date ISO 8601 du certificat, à la française : « 27/11/2036 » ; « ? » sans date. */
export function dateCourte(iso: string | null): string {
  const jour = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso ?? "");
  return jour ? `${jour[3]}/${jour[2]}/${jour[1]}` : "?";
}

/** La place déplacée de (dx, dy), gardée sur la page. */
export function deplacer(place: Place, dx: number, dy: number): Place {
  return { ...place, x: borner(place.x + dx, 0, 1 - place.largeur), y: borner(place.y + dy, 0, 1 - place.hauteur) };
}

/** La place agrandie (ou réduite) de (dl, dh) par son coin en bas à droite, gardée sur la page. */
export function agrandir(place: Place, dl: number, dh: number): Place {
  return { ...place, largeur: borner(place.largeur + dl, MIN.largeur, 1 - place.x), hauteur: borner(place.hauteur + dh, MIN.hauteur, 1 - place.y) };
}
