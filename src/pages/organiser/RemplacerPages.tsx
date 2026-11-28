// Remplacer des pages : les pages sélectionnées dans l'organiseur cèdent la place à des pages
// choisies, en les voyant, dans un autre PDF (une page signée et scannée, une version corrigée).
import { useState } from "react";
import { Button, Group, Modal, Stack, Text } from "@mantine/core";
import { IconReplace } from "@tabler/icons-react";
import type { FormatPage } from "../../coeur";
import { textes } from "../../textes";
import ChoixPages from "../commun/ChoixPages";
import { designation } from "./pages";

const t = textes.organisation.remplacement;
/** Hauteur que prend la fenêtre de dialogue autour du choix des pages (marges, titre, consigne, boutons) : elle tient dans la fenêtre. */
const HAUTEUR_FENETRE = 260;

/** Le PDF d'où viennent les pages de remplacement, avec la taille de chacune de ses pages. */
export interface Remplacement {
  chemin: string;
  nom: string;
  formats: FormatPage[];
}

interface Props {
  remplacement: Remplacement | null;
  /** Positions (à partir de 1) des pages sélectionnées, dans l'ordre du document. */
  positions: number[];
  /** Pages du PDF de remplacement choisies (à partir de 0), dans l'ordre du document. */
  onRemplacer: (pages: number[]) => void;
  onFermer: () => void;
}

/** Ce que fera le remplacement, quand il ne va pas de soi (plusieurs pages d'un côté ou de l'autre). */
function effet(selectionnees: number[], choisies: number): string | null {
  if (choisies === 0) return null;
  if (selectionnees.length === 1) return choisies > 1 ? t.enBloc(choisies, selectionnees[0]) : null;
  if (choisies === selectionnees.length) return t.unePourUne;
  return t.enBlocRetirees(choisies, selectionnees[0]);
}

function Contenu({ remplacement, positions, onRemplacer, onFermer }: Props & { remplacement: Remplacement }) {
  // Au départ, les premières pages du PDF : autant que de pages sélectionnées.
  const [choisies, setChoisies] = useState(() => Array.from({ length: Math.min(positions.length, remplacement.formats.length) }, (_, i) => i));
  const [vue, setVue] = useState(0);
  const explication = effet(positions, choisies.length);
  return (
    <Stack gap="md" data-remplacer-pages>
      <Text size="sm">{t.consigne(remplacement.nom, designation(positions))}</Text>
      <ChoixPages chemin={remplacement.chemin} total={remplacement.formats.length} choisies={choisies} onChoisies={setChoisies} vue={vue} onVue={setVue} hauteurPrise={HAUTEUR_FENETRE} />
      <Group justify="space-between" align="center" wrap="nowrap">
        <Text size="sm" c="dimmed" data-effet-remplacement>
          {explication}
        </Text>
        <Group gap="xs" wrap="nowrap">
          <Button variant="default" onClick={onFermer} data-annuler-remplacement>
            {t.annuler}
          </Button>
          <Button leftSection={<IconReplace size={18} />} disabled={choisies.length === 0} onClick={() => onRemplacer(choisies)} data-valider-remplacement>
            {t.valider(choisies.length)}
          </Button>
        </Group>
      </Group>
    </Stack>
  );
}

/** La fenêtre où l'on choisit les pages qui remplaceront la sélection. */
export default function RemplacerPages(props: Props) {
  const { remplacement, positions, onFermer } = props;
  return (
    <Modal opened={remplacement !== null} onClose={onFermer} size={1180} centered title={t.titre(positions.length)}>
      {remplacement && <Contenu key={remplacement.chemin} {...props} remplacement={remplacement} />}
    </Modal>
  );
}
