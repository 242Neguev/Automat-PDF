// Signets du lecteur (le sommaire d'un PDF) : lequel est déplié, lesquels se voient, lequel
// correspond à la page lue. Les signets arrivent à plat, dans l'ordre du sommaire, avec leur niveau.

export interface SignetPlace {
  niveau: number;
  ouvert: boolean;
  destination: { page: number } | null;
}

/** Le signet a-t-il des sous-signets ? (le suivant est d'un niveau plus profond) */
export function aDesSousSignets(signets: SignetPlace[], rang: number): boolean {
  return rang + 1 < signets.length && signets[rang + 1].niveau > signets[rang].niveau;
}

/** Signets dépliés à l'ouverture : ceux que le PDF déplie. */
export function ouvertsAuDepart(signets: SignetPlace[]): Set<number> {
  return new Set(signets.flatMap((signet, rang) => (signet.ouvert && aDesSousSignets(signets, rang) ? [rang] : [])));
}

/** Rangs des signets visibles : ceux dont tous les parents sont dépliés. */
export function signetsVisibles(signets: SignetPlace[], deplies: ReadonlySet<number>): number[] {
  const visibles: number[] = [];
  const parents: { niveau: number; deplie: boolean }[] = [];
  signets.forEach((signet, rang) => {
    while (parents.length > 0 && parents[parents.length - 1].niveau >= signet.niveau) parents.pop();
    if (parents.every((parent) => parent.deplie)) visibles.push(rang);
    parents.push({ niveau: signet.niveau, deplie: deplies.has(rang) });
  });
  return visibles;
}

/** Le signet de la page lue : le dernier, dans l'ordre du sommaire, qui mène à cette page ou avant. */
export function signetCourant(signets: SignetPlace[], page: number): number | null {
  let courant: number | null = null;
  let meilleure = -1;
  signets.forEach((signet, rang) => {
    const cible = signet.destination?.page;
    if (cible !== undefined && cible <= page && cible >= meilleure) {
      meilleure = cible;
      courant = rang;
    }
  });
  return courant;
}

// Signets modifiés dans le lecteur (1.5.0), en mode Annoter : chacun a une clé stable (pour
// l'affichage : ce qui est déplié, ce qui est choisi) et, s'il vient du PDF, son rang d'origine,
// grâce auquel le cœur garde ce que le lecteur ne montre pas (couleur, style, action).

/** Où mène un signet : une page (et une hauteur, depuis le haut de la page affichée). */
export interface CibleSignet {
  page: number;
  y: number | null;
}

/** Un signet du sommaire, modifiable. */
export interface SignetModifiable {
  cle: string;
  titre: string;
  niveau: number;
  destination: CibleSignet | null;
  /** Page web ou e-mail, pour un signet du PDF qui y mène. */
  adresse: string | null;
  ouvert: boolean;
  /** Son rang parmi les signets du PDF d'origine ; null pour un nouveau signet. */
  origine: number | null;
}

/** Un signet tel que le PDF le donne. */
export interface SignetLu {
  titre: string;
  niveau: number;
  destination: CibleSignet | null;
  adresse: string | null;
  ouvert: boolean;
}

/** Les signets du PDF, prêts à être modifiés. */
export const modifiables = (signets: SignetLu[]): SignetModifiable[] =>
  signets.map((signet, rang) => ({ ...signet, destination: signet.destination ? { page: signet.destination.page, y: signet.destination.y } : null, cle: `o${rang}`, origine: rang }));

let compteur = 0;
/** La clé d'un nouveau signet, unique dans la session. */
export const nouvelleCle = () => `n${Date.now().toString(36)}-${(compteur++).toString(36)}`;

/** Ce que le cœur reçoit : les signets sans leur clé. */
export const versLeCoeur = (signets: SignetModifiable[]) => signets.map(({ cle: _cle, ...signet }) => signet);

/** Les signets sont-ils ceux du PDF, tels quels (titres, ordre, niveaux, cibles) ? */
export function memesSignets(signets: SignetModifiable[], lus: SignetLu[]): boolean {
  return (
    signets.length === lus.length &&
    signets.every((signet, rang) => {
      const lu = lus[rang];
      return (
        signet.origine === rang &&
        signet.titre === lu.titre &&
        signet.niveau === lu.niveau &&
        signet.adresse === lu.adresse &&
        signet.ouvert === lu.ouvert &&
        signet.destination?.page === lu.destination?.page &&
        (signet.destination?.y ?? null) === (lu.destination?.y ?? null)
      );
    })
  );
}

/** La fin (exclue) d'un signet et de ses sous-signets. */
export function finDe(signets: SignetModifiable[], rang: number): number {
  let fin = rang + 1;
  while (fin < signets.length && signets[fin].niveau > signets[rang].niveau) fin += 1;
  return fin;
}

/** Le frère d'avant (même niveau, même parent), s'il y en a un. */
export function frereAvant(signets: SignetModifiable[], rang: number): number | null {
  for (let avant = rang - 1; avant >= 0; avant -= 1) {
    if (signets[avant].niveau === signets[rang].niveau) return avant;
    if (signets[avant].niveau < signets[rang].niveau) return null;
  }
  return null;
}

/** Le frère d'après, s'il y en a un. */
export function frereApres(signets: SignetModifiable[], rang: number): number | null {
  const fin = finDe(signets, rang);
  return fin < signets.length && signets[fin].niveau === signets[rang].niveau ? fin : null;
}

/** Le parent, s'il y en a un. */
export function parentDe(signets: SignetModifiable[], rang: number): number | null {
  for (let avant = rang - 1; avant >= 0; avant -= 1) if (signets[avant].niveau < signets[rang].niveau) return avant;
  return null;
}

const decaler = (bloc: SignetModifiable[], pas: number) => bloc.map((signet) => ({ ...signet, niveau: signet.niveau + pas }));

/** Un nouveau signet, après `apres` et ses sous-signets, à son niveau (à la fin, au premier niveau, sans `apres`). */
export function ajouterSignet(signets: SignetModifiable[], apres: number | null, nouveau: Omit<SignetModifiable, "niveau">): { signets: SignetModifiable[]; rang: number } {
  const rang = apres === null ? signets.length : finDe(signets, apres);
  const niveau = apres === null ? 0 : signets[apres].niveau;
  return { signets: [...signets.slice(0, rang), { ...nouveau, niveau }, ...signets.slice(rang)], rang };
}

export const renommerSignet = (signets: SignetModifiable[], rang: number, titre: string) => signets.map((signet, r) => (r === rang ? { ...signet, titre } : signet));

/** Le signet mène désormais à cette page, à cette hauteur (plus à une adresse). */
export const menerSignet = (signets: SignetModifiable[], rang: number, destination: CibleSignet) =>
  signets.map((signet, r) => (r === rang ? { ...signet, destination, adresse: null } : signet));

/** Le signet et ses sous-signets passent avant leur frère d'avant. */
export function monterSignet(signets: SignetModifiable[], rang: number): { signets: SignetModifiable[]; rang: number } | null {
  const avant = frereAvant(signets, rang);
  if (avant === null) return null;
  const fin = finDe(signets, rang);
  return { signets: [...signets.slice(0, avant), ...signets.slice(rang, fin), ...signets.slice(avant, rang), ...signets.slice(fin)], rang: avant };
}

/** Le signet et ses sous-signets passent après leur frère d'après. */
export function descendreSignet(signets: SignetModifiable[], rang: number): { signets: SignetModifiable[]; rang: number } | null {
  const apres = frereApres(signets, rang);
  if (apres === null) return null;
  const fin = finDe(signets, rang);
  const finApres = finDe(signets, apres);
  return { signets: [...signets.slice(0, rang), ...signets.slice(apres, finApres), ...signets.slice(rang, fin), ...signets.slice(finApres)], rang: rang + (finApres - apres) };
}

/** Le signet devient le dernier sous-signet de son frère d'avant (qui se déplie). */
export function enRetraitSignet(signets: SignetModifiable[], rang: number): { signets: SignetModifiable[]; parent: number } | null {
  const avant = frereAvant(signets, rang);
  if (avant === null) return null;
  const fin = finDe(signets, rang);
  const ouverts = signets.map((signet, r) => (r === avant ? { ...signet, ouvert: true } : signet));
  return { signets: [...ouverts.slice(0, rang), ...decaler(ouverts.slice(rang, fin), 1), ...ouverts.slice(fin)], parent: avant };
}

/** Le signet remonte d'un niveau : il suit son ancien parent (et les sous-signets de celui-ci). */
export function desindenterSignet(signets: SignetModifiable[], rang: number): { signets: SignetModifiable[]; rang: number } | null {
  const parent = parentDe(signets, rang);
  if (parent === null) return null;
  const fin = finDe(signets, rang);
  const finParent = finDe(signets, parent);
  const bloc = decaler(signets.slice(rang, fin), -1);
  return { signets: [...signets.slice(0, rang), ...signets.slice(fin, finParent), ...bloc, ...signets.slice(finParent)], rang: finParent - (fin - rang) };
}

/** Le signet et ses sous-signets retirés. */
export function supprimerSignet(signets: SignetModifiable[], rang: number): SignetModifiable[] {
  return [...signets.slice(0, rang), ...signets.slice(finDe(signets, rang))];
}

/** Les signets tirés des titres du document : de nouveaux signets, dépliés. */
export function signetsDesTitres(titres: { titre: string; niveau: number; page: number; y: number }[]): SignetModifiable[] {
  return titres.map((titre) => ({ cle: nouvelleCle(), titre: titre.titre, niveau: titre.niveau, destination: { page: titre.page, y: titre.y }, adresse: null, ouvert: true, origine: null }));
}
