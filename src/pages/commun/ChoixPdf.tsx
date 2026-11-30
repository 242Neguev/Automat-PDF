// Les PDF sur lesquels travailler : un seul (le travail habituel de l'outil), ou plusieurs, choisis
// ensemble ou pris dans un dossier : le même travail sur chacun, avec les mêmes réglages
// (traitement par lot, 1.0.0).
import { useState } from "react";
import { ActionIcon, Anchor, Button, Checkbox, Group, Paper, ScrollArea, Stack, Text, ThemeIcon, Tooltip } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconFilePlus, IconFiles, IconFolderPlus, IconX } from "@tabler/icons-react";
import { open } from "@tauri-apps/plugin-dialog";
import { listerPdfDossier } from "../../coeur";
import { nomDe } from "../../donnees/chemins";
import { ajouter } from "../../donnees/lot";
import { textes } from "../../textes";
import { signalerErreur } from "./signalerErreur";
import { ZoneDepot, ZoneFichier } from "./ZoneFichier";

const t = textes.lot;

interface Props {
  fichiers: string[];
  onFichiers: (fichiers: string[]) => void;
  /** Ce que l'on sait du PDF quand il est seul (« 3 pages », « 1,2 Mo »). */
  details?: string;
  /** Bouton de la zone de dépôt (« Choisir le PDF… ») et bouton pour changer de PDF. */
  bouton: string;
  changer: string;
}

/** Choisir un PDF, ou plusieurs ; à plusieurs, leur liste (en ajouter, d'un dossier aussi, en retirer). */
export default function ChoixPdf({ fichiers, onFichiers, details, bouton, changer }: Props) {
  const [sousDossiers, setSousDossiers] = useState(false);

  async function choisirPdf(garder: boolean) {
    const choisis = await open({ multiple: true, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!choisis) return;
    onFichiers(ajouter(garder ? fichiers : [], Array.isArray(choisis) ? choisis : [choisis]));
  }

  async function choisirDossier() {
    const dossier = await open({ directory: true, multiple: false });
    if (typeof dossier !== "string") return;
    try {
      const liste = await listerPdfDossier(dossier, sousDossiers);
      if (liste.fichiers.length === 0) {
        notifications.show({ color: "orange", title: t.aucunPdf, message: dossier, autoClose: 8000 });
        return;
      }
      onFichiers(ajouter(fichiers, liste.fichiers));
    } catch (e) {
      signalerErreur(e);
    }
  }

  if (fichiers.length === 0) {
    return (
      <ZoneDepot
        invite={t.invite}
        detail={t.inviteDetail}
        bouton={bouton}
        onChoisir={() => void choisirPdf(false)}
        secondaire={{ libelle: t.choisirDossier, icone: IconFolderPlus, onChoisir: () => void choisirDossier() }}
      />
    );
  }

  if (fichiers.length === 1) {
    return (
      <Stack gap={4}>
        <ZoneFichier fichier={{ nom: nomDe(fichiers[0]), details }} invite={t.invite} bouton={bouton} changer={changer} onChoisir={() => void choisirPdf(false)} />
        <Anchor component="button" size="sm" ta="left" ml={4} onClick={() => void choisirPdf(true)} data-ajouter-autres>
          {t.ajouterAutres}
        </Anchor>
      </Stack>
    );
  }

  return (
    <Paper withBorder p="sm" radius="md" data-lot={fichiers.length}>
      <Group justify="space-between" wrap="wrap" gap="sm">
        <Group gap="sm" wrap="nowrap" style={{ minWidth: 0 }}>
          <ThemeIcon variant="light" size={38} radius="md">
            <IconFiles size={22} stroke={1.6} />
          </ThemeIcon>
          <div style={{ minWidth: 0 }}>
            <Text fw={600}>{t.nombre(fichiers.length)}</Text>
            <Text size="sm" c="dimmed">
              {t.memeTravail}
            </Text>
          </div>
        </Group>
        <Group gap={6} wrap="wrap">
          <Button size="xs" variant="light" leftSection={<IconFilePlus size={16} />} onClick={() => void choisirPdf(true)} data-ajouter-pdf>
            {t.ajouterPdf}
          </Button>
          <Button size="xs" variant="light" leftSection={<IconFolderPlus size={16} />} onClick={() => void choisirDossier()} data-ajouter-dossier>
            {t.ajouterDossier}
          </Button>
          <Button size="xs" variant="subtle" color="gray" onClick={() => onFichiers([])} data-tout-retirer>
            {t.toutRetirer}
          </Button>
        </Group>
      </Group>
      <Checkbox size="xs" mt={8} label={t.sousDossiers} checked={sousDossiers} onChange={(e) => setSousDossiers(e.currentTarget.checked)} />
      <ScrollArea.Autosize mah={220} mt={8} type="auto">
        <Stack gap={0} data-liste-lot>
          {fichiers.map((chemin) => (
            <Group key={chemin} justify="space-between" wrap="nowrap" gap="xs" className="ligne-lot">
              <Text size="sm" truncate title={chemin}>
                {nomDe(chemin)}
              </Text>
              <Tooltip label={t.retirer}>
                <ActionIcon variant="subtle" color="gray" size="sm" aria-label={t.retirer} onClick={() => onFichiers(fichiers.filter((autre) => autre !== chemin))}>
                  <IconX size={14} />
                </ActionIcon>
              </Tooltip>
            </Group>
          ))}
        </Stack>
      </ScrollArea.Autosize>
    </Paper>
  );
}
