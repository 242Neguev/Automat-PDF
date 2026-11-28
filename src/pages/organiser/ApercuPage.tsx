import { useEffect } from "react";
import { ActionIcon, Group, Modal, Stack, Text, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight } from "@tabler/icons-react";
import { textes } from "../../textes";
import { useTailleFenetre } from "../commun/useTailleFenetre";
import Vignette, { VignetteBlanche } from "../commun/Vignette";
import { COTE_APERCU, coteApercu, type PageTravail } from "./pages";

const t = textes.organisation;

interface Props {
  pages: PageTravail[];
  /** Page affichée (position dans le document), ou null : aperçu fermé. */
  index: number | null;
  /** Le PDF d'où vient une page (pas une page blanche). */
  source: (page: PageTravail) => { chemin: string; nom: string };
  onIndex: (index: number | null) => void;
}

/** Une page en grand, avec les flèches (boutons ou clavier) pour passer aux voisines. */
export default function ApercuPage({ pages, index, source, onIndex }: Props) {
  const page = index === null ? null : pages[index];
  const legende = !page ? "" : page.blanche ? t.blancheAjoutee : t.origine(source(page).nom, page.page + 1);
  // Sur un portable, l'aperçu rétrécit : la fenêtre tient entière, flèches et légende comprises.
  const { largeur, hauteur } = useTailleFenetre();
  const cote = coteApercu(largeur, hauteur);
  const aller = (sens: number) => index !== null && onIndex(Math.min(pages.length - 1, Math.max(0, index + sens)));

  useEffect(() => {
    if (index === null) return;
    const touche = (evenement: KeyboardEvent) => {
      if (evenement.key === "ArrowLeft") aller(-1);
      if (evenement.key === "ArrowRight") aller(1);
    };
    window.addEventListener("keydown", touche);
    return () => window.removeEventListener("keydown", touche);
  });

  return (
    <Modal opened={page !== null && page !== undefined} onClose={() => onIndex(null)} size="auto" centered title={index !== null ? t.position(index + 1, pages.length) : ""}>
      {page && (
        <Stack align="center" gap="sm">
          <Group gap="md" wrap="nowrap">
            <Tooltip label={t.precedente}>
              <ActionIcon variant="light" size="lg" aria-label={t.precedente} disabled={index === 0} onClick={() => aller(-1)}>
                <IconChevronLeft size={20} />
              </ActionIcon>
            </Tooltip>
            {page.blanche ? (
              <VignetteBlanche key={page.id} format={page.format} rotation={page.rotation} taille={cote} alt={legende} />
            ) : (
              <Vignette key={page.id} chemin={source(page).chemin} page={page.page} rotation={page.rotation} taille={cote} largeur={Math.round(COTE_APERCU * Math.min(2, window.devicePixelRatio || 1))} alt={legende} />
            )}
            <Tooltip label={t.suivante}>
              <ActionIcon variant="light" size="lg" aria-label={t.suivante} disabled={index === pages.length - 1} onClick={() => aller(1)}>
                <IconChevronRight size={20} />
              </ActionIcon>
            </Tooltip>
          </Group>
          <Text size="sm" c="dimmed">
            {legende}
          </Text>
        </Stack>
      )}
    </Modal>
  );
}
