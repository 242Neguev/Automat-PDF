// Panneau des pièces jointes du PDF, dans le lecteur : chacune avec son nom, sa taille, sa date et sa
// description ; un PDF joint s'ouvre dans le lecteur, toute pièce jointe s'enregistre. Rien n'est
// jamais lancé : un programme ou un document joint s'ouvre d'où on l'a enregistré.
import { useEffect, useRef } from "react";
import { Anchor, Button, Group, Stack, Text, Tooltip } from "@mantine/core";
import { IconDownload, IconExternalLink, IconFile, IconFileTypePdf } from "@tabler/icons-react";
import type { PieceJointePdf } from "../../coeur";
import { detailsPieceJointe } from "../../donnees/piecesJointes";
import { textes } from "../../textes";

const t = textes.lecteur.piecesJointes;

interface Props {
  pieces: PieceJointePdf[];
  /** La pièce jointe dont on a cliqué le trombone sur sa page (son rang) : mise en avant. */
  enAvant?: number | null;
  onOuvrir: (piece: PieceJointePdf) => void;
  onEnregistrer: (piece: PieceJointePdf) => void;
  onToutEnregistrer: () => void;
  /** La page du commentaire qui porte la pièce jointe (à partir de 0). */
  onPage: (page: number) => void;
}

export default function ColonnePiecesJointes({ pieces, enAvant = null, onOuvrir, onEnregistrer, onToutEnregistrer, onPage }: Props) {
  const elements = useRef<Record<number, HTMLDivElement | null>>({});
  useEffect(() => {
    if (enAvant !== null) elements.current[enAvant]?.scrollIntoView({ block: "nearest" });
  }, [enAvant]);
  return (
    <div className="colonne-pieces-jointes" data-pieces-jointes-lecteur>
      {pieces.length > 1 && (
        <Button size="compact-xs" variant="light" color="eau" fullWidth leftSection={<IconDownload size={14} />} onClick={onToutEnregistrer} data-tout-enregistrer>
          {t.toutEnregistrer}
        </Button>
      )}
      {pieces.map((piece) => {
        const details = detailsPieceJointe(piece);
        const Icone = piece.pdf ? IconFileTypePdf : IconFile;
        return (
          <div
            key={piece.rang}
            ref={(element) => {
              elements.current[piece.rang] = element;
            }}
            className="piece-jointe"
            data-en-avant={piece.rang === enAvant || undefined}
            data-piece-jointe={piece.nom}
          >
            <Group gap={6} wrap="nowrap" align="flex-start">
              <Icone size={16} stroke={1.6} className="piece-jointe__icone" />
              <Stack gap={0} style={{ minWidth: 0, flex: 1 }}>
                <Text size="xs" fw={600} lh={1.35} style={{ overflowWrap: "anywhere" }}>
                  {piece.nom}
                </Text>
                {details && (
                  <Text size="xs" c="dimmed" lh={1.35}>
                    {details}
                  </Text>
                )}
                {piece.description && piece.description !== piece.nom && (
                  <Text size="xs" c="dimmed" lh={1.35} fs="italic" style={{ overflowWrap: "anywhere" }}>
                    {piece.description}
                  </Text>
                )}
                {piece.page !== null && (
                  <Anchor component="button" type="button" size="xs" ta="left" onClick={() => onPage(piece.page!)}>
                    {t.page(piece.page + 1)}
                  </Anchor>
                )}
              </Stack>
            </Group>
            <Group gap={4} mt={6} pl={22}>
              {piece.pdf && (
                <Tooltip label={t.ouvrirAide} withArrow openDelay={400}>
                  <Button size="compact-xs" variant="light" color="eau" leftSection={<IconExternalLink size={12} />} onClick={() => onOuvrir(piece)} data-ouvrir-piece>
                    {t.ouvrir}
                  </Button>
                </Tooltip>
              )}
              <Button size="compact-xs" variant="default" leftSection={<IconDownload size={12} />} onClick={() => onEnregistrer(piece)} data-enregistrer-piece>
                {t.enregistrer}
              </Button>
            </Group>
          </div>
        );
      })}
      <Text size="xs" c="dimmed" lh={1.4} mt={4}>
        {t.aide}
      </Text>
    </div>
  );
}
