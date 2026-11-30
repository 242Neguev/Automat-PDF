import { useEffect, useState } from "react";
import { Paper, Stack, Switch, Text } from "@mantine/core";
import { IconClockCheck } from "@tabler/icons-react";
import { save } from "@tauri-apps/plugin-dialog";
import { horodaterLot, horodaterPdf } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { ajouter } from "../../donnees/lot";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import ChoixPdf from "../commun/ChoixPdf";
import { SuiviLot, useLot } from "../commun/Lot";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";

const t = textes.horodater;

/**
 * Horodater un PDF (1.1.0) : une autorité d'horodatage atteste qu'il existait, tel quel, à cette
 * date (un jeton RFC 3161 de tout le fichier, dans un champ invisible /DocTimeStamp), sans
 * certificat à soi ; avec, si on le veut, la validation à long terme de cet horodatage. À
 * plusieurs PDF, chacun le sien (traitement par lot).
 */
export default function Horodater() {
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [valider, setValider] = useState(true);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const lot = useLot();
  const seul = fichiers.length === 1 ? fichiers[0] : null;
  const plusieurs = fichiers.length > 1;

  useEffect(() => setCree(null), [seul]);
  useFichiersRecus("horodater", (recus) => setFichiers(ajouter([], recus)));

  async function horodater() {
    if (plusieurs) {
      void lot.lancer(fichiers, (dossier) => horodaterLot(fichiers, valider, dossier), (fait) => ({ titre: t.lotCree(fait.crees.length) }));
      return;
    }
    if (!seul) return;
    const sortie = await save({ defaultPath: aCote(seul, t.nom(nomDe(seul).replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      await horodaterPdf(seul, sortie, valider);
      setCree({ titre: t.cree, chemin: sortie, details: [t.creeDetail] });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Stack gap="md" maw={720}>
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} bouton={t.choisir} changer={t.autre} />
      {fichiers.length > 0 && (
        <Paper withBorder p="md">
          <Stack gap="sm">
            <Text size="sm">{t.explication}</Text>
            <Switch label={t.valider} description={t.validerAide} checked={valider} onChange={(e) => setValider(e.currentTarget.checked)} data-valider-horodatage />
            <BarreAction>
              <Action icone={IconClockCheck} enCours={plusieurs ? lot.enCours : enCours} onClick={() => void horodater()}>
                {plusieurs ? t.lot(fichiers.length) : t.horodater}
              </Action>
            </BarreAction>
          </Stack>
        </Paper>
      )}
      {plusieurs ? <SuiviLot lot={lot} /> : <Resultat cree={cree} onFermer={() => setCree(null)} />}
    </Stack>
  );
}
