// Vidéos et sons d'un PDF, sur leur page (1.4.0) : un bouton dans le cadre de chacun ; un clic joue
// la vidéo à sa place (ou le son sous son icône), avec ses commandes, jusqu'à « Arrêter ». Une vidéo
// dans un format que le lecteur ne joue pas s'enregistre ; une vidéo sur Internet s'ouvre dans le
// navigateur, après accord.
import { ActionIcon, Tooltip } from "@mantine/core";
import { IconDownload, IconExternalLink, IconPlayerPlayFilled, IconVideoOff, IconVolume, IconX } from "@tabler/icons-react";
import type { MediaPdf } from "../../coeur";
import { titreDe } from "../../donnees/medias";
import { textes } from "../../textes";

const t = textes.lecteur.medias;

/** Le média qui se joue : son rang, et l'adresse de son contenu dans la page (Blob). */
export interface MediaJoue {
  rang: number;
  adresse: string;
}

interface Props {
  /** Les médias de la page. */
  medias: MediaPdf[];
  echelle: number;
  joue: MediaJoue | null;
  onLancer: (media: MediaPdf) => void;
  onArreter: () => void;
}

function Icone({ media, taille }: { media: MediaPdf; taille: number }) {
  switch (media.source) {
    case "lisible":
      return media.sorte === "son" ? <IconVolume size={taille} stroke={1.8} /> : <IconPlayerPlayFilled size={taille} />;
    case "format":
      return <IconDownload size={taille} stroke={1.8} />;
    case "internet":
      return <IconExternalLink size={taille} stroke={1.8} />;
    case "absent":
      return <IconVideoOff size={taille} stroke={1.8} />;
  }
}

export function CoucheMedias({ medias, echelle, joue, onLancer, onArreter }: Props) {
  return (
    <>
      {medias.map((media) => {
        const zone = { left: media.x * echelle, top: media.y * echelle, width: media.largeur * echelle, height: media.hauteur * echelle };
        if (joue?.rang === media.rang) {
          const arreter = (
            <Tooltip label={t.arreter}>
              <ActionIcon className="media-pdf__arreter" variant="filled" color="dark" size="sm" radius="xl" aria-label={t.arreter} onClick={onArreter} data-arreter-media>
                <IconX size={14} />
              </ActionIcon>
            </Tooltip>
          );
          return media.sorte === "son" ? (
            <div key={media.rang} className="media-pdf-son" style={{ left: zone.left, top: zone.top + zone.height + 4 }} data-media-joue={media.nom}>
              <audio src={joue.adresse} controls autoPlay />
              {arreter}
            </div>
          ) : (
            <div key={media.rang} className="media-pdf media-pdf--joue" style={zone} data-media-joue={media.nom}>
              <video src={joue.adresse} controls autoPlay playsInline />
              {arreter}
            </div>
          );
        }
        // Le bouton : au centre du cadre, à la taille du cadre (une icône de son reste petite).
        const cote = Math.max(16, Math.min(56, Math.min(zone.width, zone.height) * 0.45));
        return (
          <button
            key={media.rang}
            type="button"
            className="media-pdf"
            data-dessine={media.dessine || undefined}
            data-source={media.source}
            style={zone}
            title={titreDe(media)}
            aria-label={titreDe(media)}
            onClick={() => onLancer(media)}
            data-media={media.nom}
          >
            <span className="media-pdf__bouton" style={{ width: cote, height: cote }}>
              <Icone media={media} taille={Math.round(cote * 0.5)} />
            </span>
          </button>
        );
      })}
    </>
  );
}
