import { useState } from "react";
import { Group, SegmentedControl, Stack, Text, TextInput } from "@mantine/core";
import { IconWorld, IconWorldDownload } from "@tabler/icons-react";
import { save } from "@tauri-apps/plugin-dialog";
import { pageWebEnPdf, type OptionsPageWeb } from "../../coeur";
import { nomDePage } from "../../donnees/pageWeb";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";

const t = textes.conversion.pageWeb;

/**
 * Page web en PDF (1.4.0) : l'adresse d'une page, le papier et l'orientation ; la page est ouverte
 * par le cœur dans une fenêtre cachée, puis enregistrée avec sa mise en page d'impression.
 */
export default function PageWebEnPdf() {
  const [adresse, setAdresse] = useState("");
  const [papier, setPapier] = useState<OptionsPageWeb["papier"]>("a4");
  const [paysage, setPaysage] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const raison = adresse.trim() === "" ? t.raison : null;

  async function enregistrer() {
    const sortie = await save({ defaultPath: nomDePage(adresse), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      setCree({ titre: t.cree, chemin: await pageWebEnPdf(adresse.trim(), sortie, { papier, paysage }) });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Stack gap="md" maw={720}>
      <TextInput
        label={t.adresse}
        placeholder="https://"
        value={adresse}
        onChange={(evenement) => setAdresse(evenement.currentTarget.value)}
        onKeyDown={(evenement) => {
          if (evenement.key === "Enter" && !raison && !enCours) void enregistrer();
        }}
        leftSection={<IconWorld size={18} />}
        data-adresse-web
      />
      <Group gap="xl" align="flex-start">
        <Stack gap={4}>
          <Text size="sm" fw={500}>
            {t.papier}
          </Text>
          <SegmentedControl
            value={papier}
            onChange={(valeur) => setPapier(valeur === "lettre" ? "lettre" : "a4")}
            data={[
              { value: "a4", label: "A4" },
              { value: "lettre", label: t.lettre },
            ]}
            data-papier-web
          />
        </Stack>
        <Stack gap={4}>
          <Text size="sm" fw={500}>
            {t.orientation}
          </Text>
          <SegmentedControl
            value={paysage ? "paysage" : "portrait"}
            onChange={(valeur) => setPaysage(valeur === "paysage")}
            data={[
              { value: "portrait", label: t.portrait },
              { value: "paysage", label: t.paysage },
            ]}
            data-orientation-web
          />
        </Stack>
      </Group>
      <Text size="sm" c="dimmed">
        {t.aide}
      </Text>
      <BarreAction>
        <Action icone={IconWorldDownload} enCours={enCours} raison={raison} onClick={() => void enregistrer()}>
          {t.bouton}
        </Action>
      </BarreAction>
      {enCours && (
        <Text size="sm" c="dimmed" data-chargement-web>
          {t.enCours}
        </Text>
      )}
      <Resultat cree={cree} onFermer={() => setCree(null)} />
    </Stack>
  );
}
