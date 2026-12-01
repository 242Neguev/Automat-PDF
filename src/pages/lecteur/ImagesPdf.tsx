// Images du PDF (1.3.0) : sur chaque page, un cadre autour de chaque image que la page dessine.
// Un clic la choisit ; glisser la déplace, un coin la redimensionne sans la déformer ; sa barre la
// recadre, la pivote d'un quart de tour, la retourne, la remplace par un fichier, la supprime ou la
// rétablit. Le geste fini, le cœur redessine la page (les retouches, rejouées depuis le PDF
// d'origine) ; pendant le geste, seul le cadre bouge. Pour recadrer, le cœur dessine l'image entière
// autour de sa partie gardée : on en tire les bords, le reste est voilé.
import { useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type PointerEvent as EvenementPointeur, type ReactNode } from "react";
import { ActionIcon, Button, Divider, Group, Paper, Text, Tooltip } from "@mantine/core";
import { IconArrowBackUp, IconCheck, IconCrop, IconFlipHorizontal, IconFlipVertical, IconPhotoUp, IconRestore, IconRotate, IconRotateClockwise, IconTrash, IconX } from "@tabler/icons-react";
import type { ImageModifiable } from "../../coeur";
import type { Point, Zone } from "../../donnees/annotations";
import { versLaPage, type Rotation } from "../../donnees/affichage";
import {
  BORDS,
  cadreActuel,
  COINS,
  deplace,
  estOrigine,
  etendue,
  glisse,
  memeCadre,
  ORIGINE,
  pivote,
  recadre,
  redimensionne,
  retourne,
  rogne,
  type Bord,
  type Coin,
  type EtatImage,
} from "../../donnees/imagesPdf";
import { textes } from "../../textes";

const t = textes.lecteur.annotation.imagesPdf;

/**
 * Un geste en cours : placer une image (la déplacer, ou tirer un de ses coins), ou, pendant qu'on la
 * recadre, régler sa partie gardée (la déplacer, ou tirer un de ses bords).
 */
interface Geste {
  sorte: "placer" | "rogner";
  rang: number;
  /** Le coin ou le bord tiré ; null : le cadre déplacé. */
  prise: Bord | null;
  depart: Point;
  zone0: Zone;
  zone: Zone;
}

interface Props {
  echelle: number;
  rotation: Rotation;
  /** Les images que la page dessine (dans le PDF d'origine). */
  images: ImageModifiable[];
  /** Le dernier état de chacune, par rang (absent : telle qu'à l'origine). */
  etats: Map<number, EtatImage>;
  choisie: number | null;
  /** L'image choisie se recadre : le cœur la dessine entière autour de sa partie gardée. */
  recadrage: boolean;
  onChoisir: (rang: number | null) => void;
  /** Le nouvel état d'une image : déplacée, redimensionnée, recadrée, pivotée, retournée, supprimée ou rétablie. */
  onChanger: (rang: number, changement: Partial<EtatImage>) => void;
  onRemplacer: (rang: number) => void;
  /** Commencer à recadrer une image, ou s'arrêter (null). */
  onRecadrer: (rang: number | null) => void;
}

export function CoucheImagesPdf(props: Props) {
  const { echelle, rotation, images, etats, choisie, onChoisir, onChanger } = props;
  const couche = useRef<HTMLDivElement>(null);
  const barre = useRef<HTMLDivElement>(null);
  const [geste, setGeste] = useState<Geste | null>(null);
  // La partie gardée réglée pendant qu'on recadre (sur la page) ; null : le cadre actuel de l'image.
  const [gardee, setGardee] = useState<Zone | null>(null);
  const [largeurBarre, setLargeurBarre] = useState(0);

  const image = choisie === null ? undefined : images.find((i) => i.rang === choisie);
  const etat = choisie === null ? undefined : etats.get(choisie);
  const cadre = image ? cadreActuel(image, etat) : null;
  // Pendant qu'on recadre : l'image entière, et sa partie gardée.
  const recadrer =
    props.recadrage && cadre && !etat?.supprimee
      ? { entiere: etendue(cadre, etat ?? ORIGINE), gardee: geste?.sorte === "rogner" ? geste.zone : (gardee ?? cadre) }
      : null;

  useEffect(() => {
    if (!props.recadrage) setGardee(null);
  }, [props.recadrage, choisie]);

  // La barre reste sur la page : poussée vers la gauche quand l'image est près du bord droit.
  useLayoutEffect(() => {
    setLargeurBarre(barre.current?.offsetWidth ?? 0);
  });

  const point = (evenement: { clientX: number; clientY: number }): Point => {
    const element = couche.current!;
    const rect = element.getBoundingClientRect();
    const ici = versLaPage(evenement.clientX - rect.left, evenement.clientY - rect.top, element.offsetWidth, element.offsetHeight, rotation);
    return { x: ici.x / echelle, y: ici.y / echelle };
  };

  /** La partie gardée devient le nouveau cadre de l'image ; on cesse de recadrer. */
  function validerRecadrage() {
    if (recadrer && choisie !== null && cadre && !memeCadre(recadrer.gardee, cadre)) onChanger(choisie, recadre(recadrer.entiere, recadrer.gardee, etat ?? ORIGINE));
    props.onRecadrer(null);
  }

  // Suppr ou Retour arrière supprime l'image choisie ; Échap la laisse (hors d'un champ de saisie).
  // Pendant qu'on recadre : Entrée valide, Échap abandonne.
  useEffect(() => {
    if (choisie === null) return;
    const touche = (evenement: KeyboardEvent) => {
      const cible = evenement.target as HTMLElement | null;
      if (cible?.closest("input, textarea, [contenteditable=true]")) return;
      if (recadrer) {
        // Entrée sur un bouton le fait agir, lui (Annuler, par exemple).
        if (evenement.key === "Enter" && !cible?.closest("button")) {
          evenement.preventDefault();
          validerRecadrage();
        } else if (evenement.key === "Escape") props.onRecadrer(null);
        return;
      }
      if (evenement.key === "Escape") onChoisir(null);
      else if ((evenement.key === "Delete" || evenement.key === "Backspace") && !etat?.supprimee) {
        evenement.preventDefault();
        onChanger(choisie, { supprimee: true });
      }
    };
    window.addEventListener("keydown", touche);
    return () => window.removeEventListener("keydown", touche);
  });

  function commencer(evenement: EvenementPointeur<HTMLElement>, sorte: Geste["sorte"], rang: number, prise: Bord | null) {
    if (evenement.button !== 0) return;
    evenement.stopPropagation();
    evenement.preventDefault();
    const cible = images.find((i) => i.rang === rang);
    if (!cible) return;
    const zone0 = sorte === "rogner" ? recadrer?.gardee : cadreActuel(cible, etats.get(rang));
    if (!zone0) return;
    couche.current?.setPointerCapture(evenement.pointerId);
    if (rang !== choisie) onChoisir(rang);
    setGeste({ sorte, rang, prise, depart: point(evenement), zone0, zone: zone0 });
  }

  function suivre(evenement: EvenementPointeur<HTMLDivElement>) {
    if (!geste) return;
    const ici = point(evenement);
    const [dx, dy] = [ici.x - geste.depart.x, ici.y - geste.depart.y];
    let zone: Zone;
    if (geste.sorte === "placer") zone = geste.prise ? redimensionne(geste.zone0, geste.prise as Coin, ici) : deplace(geste.zone0, dx, dy);
    else if (recadrer) zone = geste.prise ? rogne(geste.zone0, geste.prise, ici, recadrer.entiere) : glisse(geste.zone0, dx, dy, recadrer.entiere);
    else return;
    setGeste({ ...geste, zone });
  }

  function finir() {
    if (!geste) return;
    if (geste.sorte === "rogner") setGardee(geste.zone);
    else if (!memeCadre(geste.zone, geste.zone0)) onChanger(geste.rang, { zone: geste.zone });
    setGeste(null);
  }

  const place = (zone: Zone): CSSProperties => ({ left: zone.x * echelle, top: zone.y * echelle, width: zone.largeur * echelle, height: zone.hauteur * echelle });
  /** La place d'une zone dans l'image entière qu'on recadre. */
  const dansEntiere = (zone: Zone, entiere: Zone): CSSProperties => ({
    left: (zone.x - entiere.x) * echelle,
    top: (zone.y - entiere.y) * echelle,
    width: zone.largeur * echelle,
    height: zone.hauteur * echelle,
  });

  /** La barre de l'image choisie : sous son cadre, ou au-dessus quand il touche le bas de la page. */
  function barreDe(zone: Zone, contenu: ReactNode) {
    const largeurPage = couche.current?.offsetWidth ?? Infinity;
    const hauteurPage = couche.current?.offsetHeight ?? Infinity;
    const enDessous = (zone.y + zone.hauteur) * echelle + 56 < hauteurPage;
    return (
      <Paper
        ref={barre}
        className="barre-image-pdf"
        shadow="md"
        withBorder
        radius="md"
        p={4}
        style={{
          left: Math.max(0, Math.min(zone.x * echelle, largeurPage - largeurBarre)),
          // Sur une page très étroite, ses boutons passent à la ligne.
          maxWidth: Number.isFinite(largeurPage) ? largeurPage : undefined,
          top: enDessous ? (zone.y + zone.hauteur) * echelle + 10 : undefined,
          bottom: enDessous ? undefined : Math.max(0, hauteurPage - zone.y * echelle + 10),
        }}
        onPointerDown={(evenement) => evenement.stopPropagation()}
        data-barre-image-pdf
      >
        {contenu}
      </Paper>
    );
  }

  /** Une action en icône, avec son nom dans une bulle. */
  const action = (titre: string, icone: ReactNode, faire: () => void, donnees: Record<`data-${string}`, string>, couleur?: string) => (
    <Tooltip label={titre} withArrow openDelay={300} multiline maw={280}>
      <ActionIcon variant="subtle" size="md" color={couleur} aria-label={titre} onClick={faire} {...donnees}>
        {icone}
      </ActionIcon>
    </Tooltip>
  );

  return (
    <div
      ref={couche}
      className="couche-images-pdf"
      onPointerDown={(evenement) => {
        // Un clic hors des images : plus d'image choisie (en recadrant : la partie gardée validée).
        if (evenement.button !== 0 || evenement.target !== couche.current) return;
        if (recadrer) validerRecadrage();
        onChoisir(null);
      }}
      onPointerMove={suivre}
      onPointerUp={finir}
      onPointerCancel={() => setGeste(null)}
      data-couche-images-pdf
    >
      {recadrer && choisie !== null ? (
        <>
          <div className="recadrage-image-pdf" style={place(recadrer.entiere)} data-recadrage-image>
            {/* Le voile sur les parties coupées : l'ombre de la partie gardée, dans l'image entière. */}
            <div className="voile-image-pdf">
              <div style={dansEntiere(recadrer.gardee, recadrer.entiere)} />
            </div>
            <div
              className="gardee-image-pdf"
              style={dansEntiere(recadrer.gardee, recadrer.entiere)}
              onPointerDown={(evenement) => commencer(evenement, "rogner", choisie, null)}
              title={t.rognerAide}
              data-gardee-image
            >
              {!geste &&
                BORDS.map((bord) => (
                  <span key={bord} className="bord-image-pdf" data-bord={bord} aria-label={t.rogner} onPointerDown={(evenement) => commencer(evenement, "rogner", choisie, bord)} />
                ))}
            </div>
          </div>
          {!geste &&
            barreDe(
              recadrer.gardee,
              <>
                <Group gap={4} wrap="nowrap">
                  <Button size="compact-xs" leftSection={<IconCheck size={14} />} onClick={validerRecadrage} data-valider-recadrage>
                    {t.validerRecadrage}
                  </Button>
                  <Button size="compact-xs" variant="subtle" color="gray" leftSection={<IconX size={14} />} onClick={() => props.onRecadrer(null)} data-annuler-recadrage>
                    {t.annulerRecadrage}
                  </Button>
                </Group>
                <Text size="xs" c="dimmed" maw={300} px={4} pt={4} style={{ whiteSpace: "normal" }}>
                  {t.recadrerAide}
                </Text>
              </>,
            )}
        </>
      ) : (
        <>
          {images.map((image) => {
            const etatImage = etats.get(image.rang);
            const zone = geste?.rang === image.rang ? geste.zone : cadreActuel(image, etatImage);
            const supprimee = etatImage?.supprimee ?? false;
            const estChoisie = choisie === image.rang;
            return (
              <div
                key={image.rang}
                className="cadre-image-pdf"
                style={place(zone)}
                data-image-pdf={image.rang}
                data-choisie={estChoisie || undefined}
                data-supprimee={supprimee || undefined}
                data-geste={geste?.rang === image.rang || undefined}
                onPointerDown={(evenement) => (supprimee ? (evenement.stopPropagation(), onChoisir(image.rang)) : commencer(evenement, "placer", image.rang, null))}
                // Un clic seul (clavier, outils d'accessibilité) la choisit aussi.
                onClick={(evenement) => {
                  evenement.stopPropagation();
                  onChoisir(image.rang);
                }}
                title={supprimee ? t.supprimee : t.aide(image.pixels[0], image.pixels[1])}
              >
                {estChoisie &&
                  !supprimee &&
                  !geste &&
                  COINS.map((coin) => (
                    <span key={coin} className="poignee-image-pdf" data-coin={coin} aria-label={t.redimensionner} onPointerDown={(evenement) => commencer(evenement, "placer", image.rang, coin)} />
                  ))}
              </div>
            );
          })}
          {choisie !== null &&
            cadre &&
            !geste &&
            barreDe(
              cadre,
              <Group gap={2}>
                {etat?.supprimee ? (
                  <Button size="compact-xs" variant="subtle" leftSection={<IconArrowBackUp size={14} />} onClick={() => onChanger(choisie, { supprimee: false })} data-retablir-image>
                    {t.restaurer}
                  </Button>
                ) : (
                  <>
                    {action(t.recadrer, <IconCrop size={17} />, () => props.onRecadrer(choisie), { "data-recadrer-image": "" })}
                    {action(t.pivoterGauche, <IconRotate size={17} />, () => onChanger(choisie, pivote(cadre, etat ?? ORIGINE, "gauche")), { "data-pivoter-image": "gauche" })}
                    {action(t.pivoterDroite, <IconRotateClockwise size={17} />, () => onChanger(choisie, pivote(cadre, etat ?? ORIGINE, "droite")), { "data-pivoter-image": "droite" })}
                    {action(t.retournerHorizontal, <IconFlipHorizontal size={17} />, () => onChanger(choisie, retourne(etat ?? ORIGINE, "horizontal")), {
                      "data-retourner-image": "horizontal",
                    })}
                    {action(t.retournerVertical, <IconFlipVertical size={17} />, () => onChanger(choisie, retourne(etat ?? ORIGINE, "vertical")), {
                      "data-retourner-image": "vertical",
                    })}
                    <Divider orientation="vertical" mx={2} />
                    <Button size="compact-xs" variant="subtle" leftSection={<IconPhotoUp size={14} />} onClick={() => props.onRemplacer(choisie)} data-remplacer-image>
                      {t.remplacer}
                    </Button>
                    {action(t.supprimer, <IconTrash size={17} />, () => onChanger(choisie, { supprimee: true }), { "data-supprimer-image": "" }, "red")}
                    {etat && !estOrigine(etat) && action(t.retablir, <IconRestore size={17} />, () => onChanger(choisie, ORIGINE), { "data-origine-image": "" }, "gray")}
                  </>
                )}
              </Group>,
            )}
        </>
      )}
    </div>
  );
}
