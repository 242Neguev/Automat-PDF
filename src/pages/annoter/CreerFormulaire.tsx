import { List, Paper, Stack, Text, Title } from "@mantine/core";
import { IconForms } from "@tabler/icons-react";
import { open } from "@tauri-apps/plugin-dialog";
import { textes } from "../../textes";
import { demanderLecture, useFichiersRecus } from "../commun/reception";
import { ZoneDepot } from "../commun/ZoneFichier";

const t = textes.creerFormulaire;

/**
 * Créer un formulaire (1.0.0) : le PDF choisi (ou reçu) s'ouvre dans le lecteur, en mode
 * « Formulaire », où ses champs se détectent, se tracent et se règlent.
 */
export default function CreerFormulaire() {
  const ouvrir = (chemin: string) => demanderLecture({ sorte: "formulaire", chemin });
  useFichiersRecus("formulaire", (recus) => recus[0] && ouvrir(recus[0]));

  async function choisir() {
    const choisi = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof choisi === "string") ouvrir(choisi);
  }

  return (
    <Stack gap="md" maw={720}>
      <ZoneDepot invite={t.deposer} detail={t.deposerDetail} bouton={t.choisir} icone={IconForms} onChoisir={() => void choisir()} />
      <Paper withBorder p="md" radius="md">
        <Stack gap="xs">
          <Title order={5}>{t.etapesTitre}</Title>
          <List size="sm" spacing={6} type="ordered">
            {t.etapes.map((etape) => (
              <List.Item key={etape}>{etape}</List.Item>
            ))}
          </List>
          <Text size="xs" c="dimmed">
            {t.original}
          </Text>
        </Stack>
      </Paper>
    </Stack>
  );
}
