// Panneau des calques du PDF, dans le lecteur : chacun dans l'ordre du PDF, avec sa case pour le
// montrer ou le masquer (un calque verrouillé par le PDF ne change pas). L'affichage choisi vaut
// pour les pages, la recherche et l'impression ; le fichier ne change pas.
import { useMemo } from "react";
import { Button, Checkbox, Group, Loader, Text, Tooltip } from "@mantine/core";
import { IconLock, IconRestore } from "@tabler/icons-react";
import type { CalquesPdf } from "../../coeur";
import { lignesCalques, type Visibilites } from "../../donnees/calques";
import { textes } from "../../textes";

const t = textes.lecteur.calques;

interface Props {
  calques: CalquesPdf;
  visibilites: Visibilites;
  /** L'affichage n'est plus celui du PDF. */
  modifie: boolean;
  /** L'affichage choisi est en train de s'appliquer. */
  enCours: boolean;
  onBasculer: (repere: string, visible: boolean) => void;
  onRetablir: () => void;
}

export default function ColonneCalques({ calques, visibilites, modifie, enCours, onBasculer, onRetablir }: Props) {
  const lignes = useMemo(() => lignesCalques(calques.elements), [calques]);
  return (
    <div className="colonne-calques" data-calques-lecteur>
      {lignes.map((ligne, rang) =>
        ligne.sorte === "groupe" ? (
          <Text key={rang} size="xs" fw={700} c="dimmed" className="calque__groupe" style={{ paddingLeft: ligne.niveau * 14 }}>
            {ligne.titre}
          </Text>
        ) : (
          <Group key={ligne.repere} gap={4} wrap="nowrap" className="calque" style={{ paddingLeft: ligne.niveau * 14 }}>
            <Checkbox
              size="xs"
              label={ligne.nom}
              checked={visibilites[ligne.repere] ?? true}
              disabled={ligne.verrouille}
              onChange={(evenement) => onBasculer(ligne.repere, evenement.currentTarget.checked)}
              styles={{ label: { overflowWrap: "anywhere" } }}
              data-calque={ligne.nom}
            />
            {ligne.verrouille && (
              <Tooltip label={t.verrouille} withArrow>
                <IconLock size={12} className="calque__verrou" aria-label={t.verrouille} />
              </Tooltip>
            )}
          </Group>
        ),
      )}
      <Group gap={6} mt={6} wrap="nowrap">
        {modifie && (
          <Button size="compact-xs" variant="default" leftSection={<IconRestore size={12} />} onClick={onRetablir} data-retablir-calques>
            {t.retablir}
          </Button>
        )}
        {enCours && <Loader size={14} />}
      </Group>
      <Text size="xs" c="dimmed" lh={1.4} mt={4}>
        {t.aide}
      </Text>
    </div>
  );
}
