// Images du PDF (1.3.0) : sur chaque page, un cadre autour de chaque image que la page dessine.
// Un clic la choisit ; glisser la déplace, un coin la redimensionne sans la déformer ; sa barre
// la remplace par un fichier, la supprime ou la rétablit. Le geste fini, le cœur redessine la page
// (les retouches, rejouées depuis le PDF d'origine) ; pendant le geste, seul le cadre bouge.
import { useEffect, useRef, useState, type PointerEvent as EvenementPointeur } from "react";
import { Button, Group, Paper, Tooltip } from "@mantine/core";
import { IconArrowBackUp, IconPhotoUp, IconTrash } from "@tabler/icons-react";
import type { ImageModifiable } from "../../coeur";
import type { Point, Zone } from "../../donnees/annotations";
import { versLaPage, type Rotation } from "../../donnees/affichage";
import { cadreActuel, COINS, deplace, estOrigine, memeCadre, redimensionne, type Coin, type EtatImage } from "../../donnees/imagesPdf";
import { textes } from "../../textes";

const t = textes.lecteur.annotation.imagesPdf;

/** Un geste en cours sur une image : la déplacer, ou tirer un de ses coins. */
interface Geste {
  rang: number;
  coin: Coin | null;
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
  onChoisir: (rang: number | null) => void;
  onPlacer: (rang: number, zone: Zone) => void;
  onRemplacer: (rang: number) => void;
  onSupprimer: (rang: number) => void;
  /** Revenir à l'image d'origine, ou rétablir une image supprimée. */
  onRetablir: (rang: number, restaurer: boolean) => void;
}

export function CoucheImagesPdf(props: Props) {
  const { echelle, rotation, images, etats, choisie, onChoisir } = props;
  const couche = useRef<HTMLDivElement>(null);
  const [geste, setGeste] = useState<Geste | null>(null);

  const point = (evenement: { clientX: number; clientY: number }): Point => {
    const element = couche.current!;
    const rect = element.getBoundingClientRect();
    const ici = versLaPage(evenement.clientX - rect.left, evenement.clientY - rect.top, element.offsetWidth, element.offsetHeight, rotation);
    return { x: ici.x / echelle, y: ici.y / echelle };
  };

  // Suppr ou Retour arrière supprime l'image choisie ; Échap la laisse (hors d'un champ de saisie).
  useEffect(() => {
    if (choisie === null) return;
    const touche = (evenement: KeyboardEvent) => {
      const cible = evenement.target as HTMLElement | null;
      if (cible?.closest("input, textarea, [contenteditable=true]")) return;
      if (evenement.key === "Escape") onChoisir(null);
      else if ((evenement.key === "Delete" || evenement.key === "Backspace") && !etats.get(choisie)?.supprimee) {
        evenement.preventDefault();
        props.onSupprimer(choisie);
      }
    };
    window.addEventListener("keydown", touche);
    return () => window.removeEventListener("keydown", touche);
  });

  function commencer(evenement: EvenementPointeur<HTMLElement>, rang: number, coin: Coin | null) {
    if (evenement.button !== 0) return;
    evenement.stopPropagation();
    evenement.preventDefault();
    couche.current?.setPointerCapture(evenement.pointerId);
    const image = images.find((i) => i.rang === rang);
    if (!image) return;
    const zone0 = cadreActuel(image, etats.get(rang));
    onChoisir(rang);
    setGeste({ rang, coin, depart: point(evenement), zone0, zone: zone0 });
  }

  function suivre(evenement: EvenementPointeur<HTMLDivElement>) {
    if (!geste) return;
    const ici = point(evenement);
    const zone = geste.coin ? redimensionne(geste.zone0, geste.coin, ici) : deplace(geste.zone0, ici.x - geste.depart.x, ici.y - geste.depart.y);
    setGeste({ ...geste, zone });
  }

  function finir() {
    if (!geste) return;
    if (!memeCadre(geste.zone, geste.zone0)) props.onPlacer(geste.rang, geste.zone);
    setGeste(null);
  }

  const place = (zone: Zone) => ({ left: zone.x * echelle, top: zone.y * echelle, width: zone.largeur * echelle, height: zone.hauteur * echelle });

  return (
    <div
      ref={couche}
      className="couche-images-pdf"
      onPointerDown={(evenement) => {
        // Un clic hors des images : plus d'image choisie.
        if (evenement.button === 0 && evenement.target === couche.current) onChoisir(null);
      }}
      onPointerMove={suivre}
      onPointerUp={finir}
      onPointerCancel={() => setGeste(null)}
      data-couche-images-pdf
    >
      {images.map((image) => {
        const etat = etats.get(image.rang);
        const zone = geste?.rang === image.rang ? geste.zone : cadreActuel(image, etat);
        const supprimee = etat?.supprimee ?? false;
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
            onPointerDown={(evenement) => (supprimee ? (evenement.stopPropagation(), onChoisir(image.rang)) : commencer(evenement, image.rang, null))}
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
                <span key={coin} className="poignee-image-pdf" data-coin={coin} aria-label={t.redimensionner} onPointerDown={(evenement) => commencer(evenement, image.rang, coin)} />
              ))}
          </div>
        );
      })}
      {choisie !== null &&
        !geste &&
        (() => {
          const image = images.find((i) => i.rang === choisie);
          if (!image) return null;
          const etat = etats.get(choisie);
          const zone = cadreActuel(image, etat);
          const supprimee = etat?.supprimee ?? false;
          // La barre sous l'image, ou au-dessus quand l'image touche le bas de la page.
          const enDessous = (zone.y + zone.hauteur) * echelle + 44 < (couche.current?.offsetHeight ?? Infinity);
          return (
            <Paper
              className="barre-image-pdf"
              shadow="md"
              withBorder
              radius="md"
              p={4}
              style={{ left: zone.x * echelle, top: enDessous ? (zone.y + zone.hauteur) * echelle + 6 : zone.y * echelle - 40 }}
              onPointerDown={(evenement) => evenement.stopPropagation()}
              data-barre-image-pdf
            >
              <Group gap={4} wrap="nowrap">
                {supprimee ? (
                  <Button size="compact-xs" variant="subtle" leftSection={<IconArrowBackUp size={14} />} onClick={() => props.onRetablir(choisie, true)} data-retablir-image>
                    {t.restaurer}
                  </Button>
                ) : (
                  <>
                    <Button size="compact-xs" variant="subtle" leftSection={<IconPhotoUp size={14} />} onClick={() => props.onRemplacer(choisie)} data-remplacer-image>
                      {t.remplacer}
                    </Button>
                    <Button size="compact-xs" variant="subtle" color="red" leftSection={<IconTrash size={14} />} onClick={() => props.onSupprimer(choisie)} data-supprimer-image>
                      {t.supprimer}
                    </Button>
                    {etat && !estOrigine(etat) && (
                      <Tooltip label={t.retablirAide} withArrow openDelay={300}>
                        <Button size="compact-xs" variant="subtle" color="gray" leftSection={<IconArrowBackUp size={14} />} onClick={() => props.onRetablir(choisie, false)} data-origine-image>
                          {t.retablir}
                        </Button>
                      </Tooltip>
                    )}
                  </>
                )}
              </Group>
            </Paper>
          );
        })()}
    </div>
  );
}
