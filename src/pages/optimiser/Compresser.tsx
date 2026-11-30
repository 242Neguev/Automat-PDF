import { useEffect, useState } from "react";
import { Paper, SegmentedControl, Stack, Text, Title } from "@mantine/core";
import { IconArrowsMinimize } from "@tabler/icons-react";
import { save } from "@tauri-apps/plugin-dialog";
import { compresserLot, compresserPdf, tailleFichier } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { ajouter } from "../../donnees/lot";
import { formaterTaille } from "../../donnees/tailles";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import ChoixPdf from "../commun/ChoixPdf";
import { SuiviLot, useLot } from "../commun/Lot";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";

const t = textes.compression;
const tl = textes.lot.compresser;
type Niveau = "legere" | "moyenne" | "forte";

/** La part gagnée, en pour cent. */
const gain = (avant: number, apres: number) => Math.round((1 - apres / Math.max(1, avant)) * 100);

/**
 * Compresser : un PDF plus léger (images réduites, doublons retirés), à la qualité choisie ; ou
 * plusieurs, chacun compressé de même dans un dossier choisi (traitement par lot).
 */
export default function Compresser() {
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [taille, setTaille] = useState<number | null>(null);
  const [niveau, setNiveau] = useState<Niveau>("moyenne");
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const lot = useLot();
  const seul = fichiers.length === 1 ? fichiers[0] : null;

  // Un seul PDF : sa taille, pour comparer.
  useEffect(() => {
    setTaille(null);
    setCree(null);
    if (!seul) return;
    let actuel = true;
    tailleFichier(seul).then(
      (octets) => actuel && setTaille(octets),
      (e) => actuel && signalerErreur(e),
    );
    return () => {
      actuel = false;
    };
  }, [seul]);

  useFichiersRecus("compresser", (recus) => setFichiers(ajouter([], recus)));

  async function compresser() {
    if (!seul) return;
    const sortie = await save({ defaultPath: aCote(seul, t.nomFichier(nomDe(seul).replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      const bilan = await compresserPdf(seul, niveau, sortie);
      setCree({
        titre: t.cree,
        chemin: sortie,
        details: [bilan.apres < bilan.avant ? t.resultat(formaterTaille(bilan.avant), formaterTaille(bilan.apres), gain(bilan.avant, bilan.apres), bilan.images) : t.dejaCompact],
      });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  function compresserTout() {
    void lot.lancer(
      fichiers,
      (dossier) => compresserLot(fichiers, niveau, dossier),
      (fait) => ({
        titre: tl.cree(fait.crees.length),
        details: fait.crees.length === 0 ? [] : [fait.apres < fait.avant ? tl.resultat(formaterTaille(fait.avant), formaterTaille(fait.apres), gain(fait.avant, fait.apres)) : tl.dejaCompacts],
      }),
    );
  }

  const plusieurs = fichiers.length > 1;
  return (
    <Stack gap="md" maw={720}>
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} details={taille !== null ? formaterTaille(taille) : undefined} bouton={t.choisir} changer={t.autre} />
      {fichiers.length > 0 && (
        <Paper withBorder p="md">
          <Stack gap="sm">
            <Title order={5}>{t.niveau}</Title>
            <SegmentedControl value={niveau} onChange={(v) => setNiveau(v as Niveau)} data={(["legere", "moyenne", "forte"] as const).map((value) => ({ value, label: t.niveaux[value] }))} />
            <Text size="sm" c="dimmed">
              {t.niveauxAide[niveau]}
            </Text>
            <BarreAction>
              <Action icone={IconArrowsMinimize} enCours={plusieurs ? lot.enCours : enCours} onClick={() => (plusieurs ? compresserTout() : void compresser())}>
                {plusieurs ? tl.action(fichiers.length) : t.compresser}
              </Action>
            </BarreAction>
          </Stack>
        </Paper>
      )}
      {plusieurs ? <SuiviLot lot={lot} /> : <Resultat cree={cree} onFermer={() => setCree(null)} />}
    </Stack>
  );
}
