import { useEffect, useState } from "react";
import { Button, Collapse, Paper, SegmentedControl, Stack, Text, Title } from "@mantine/core";
import { IconArrowsMinimize, IconChevronDown, IconChevronRight } from "@tabler/icons-react";
import { save } from "@tauri-apps/plugin-dialog";
import { compresserLot, compresserPdf, poidsPdf, tailleFichier, type PoidsPdf, type ReglagesCompression } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { auNiveau, memesReglages, REGLAGES, reglagesAvances, type Niveau } from "../../donnees/compression";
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
import { AvantApres, CeQuiPese, ReglagesAvances } from "./CeQuiPese";

const t = textes.compression;
const tl = textes.lot.compresser;

/** La part gagnée, en pour cent. */
const gain = (avant: number, apres: number) => Math.round((1 - apres / Math.max(1, avant)) * 100);

/**
 * Compresser : un PDF plus léger (images réduites, doublons retirés), à la qualité choisie ; ou
 * plusieurs, chacun compressé de même dans un dossier choisi (traitement par lot). Pour un seul
 * PDF, ce qui pèse dans le fichier (1.5.0) ; pour tous, les réglages avancés (1.5.0).
 */
export default function Compresser() {
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [taille, setTaille] = useState<number | null>(null);
  const [niveau, setNiveau] = useState<Niveau>("moyenne");
  const [reglages, setReglages] = useState<ReglagesCompression>(REGLAGES.moyenne);
  const [avance, setAvance] = useState(false);
  /** Ce qui pèse dans le PDF choisi ; « illisible » si le relevé n'a pas pu se faire. */
  const [poids, setPoids] = useState<PoidsPdf | "illisible" | null>(null);
  const [apres, setApres] = useState<PoidsPdf | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const lot = useLot();
  const seul = fichiers.length === 1 ? fichiers[0] : null;

  // Un seul PDF : sa taille, pour comparer, et ce qui pèse dedans.
  useEffect(() => {
    setTaille(null);
    setCree(null);
    setPoids(null);
    setApres(null);
    if (!seul) return;
    let actuel = true;
    tailleFichier(seul).then(
      (octets) => actuel && setTaille(octets),
      (e) => actuel && signalerErreur(e),
    );
    poidsPdf(seul).then(
      (lu) => actuel && setPoids(lu),
      () => actuel && setPoids("illisible"),
    );
    return () => {
      actuel = false;
    };
  }, [seul]);

  useFichiersRecus("compresser", (recus) => setFichiers(ajouter([], recus)));

  const poidsLu = poids === "illisible" ? null : poids;
  const personnalises = !memesReglages(reglages, REGLAGES[niveau]);

  function choisirNiveau(choisi: Niveau) {
    setNiveau(choisi);
    setReglages((actuels) => auNiveau(choisi, actuels));
  }

  async function compresser() {
    if (!seul) return;
    const sortie = await save({ defaultPath: aCote(seul, t.nomFichier(nomDe(seul).replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    setApres(null);
    try {
      const bilan = await compresserPdf(seul, niveau, sortie, reglagesAvances(niveau, reglages));
      setCree({
        titre: t.cree,
        chemin: sortie,
        details: [bilan.apres < bilan.avant ? t.resultat(formaterTaille(bilan.avant), formaterTaille(bilan.apres), gain(bilan.avant, bilan.apres), bilan.images) : t.dejaCompact],
      });
      // Ce qui pèse dans le PDF compressé, pour comparer sorte par sorte.
      if (bilan.apres < bilan.avant) poidsPdf(sortie).then(setApres, () => undefined);
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  function compresserTout() {
    void lot.lancer(
      fichiers,
      (dossier) => compresserLot(fichiers, niveau, dossier, reglagesAvances(niveau, reglages)),
      (fait) => ({
        titre: tl.cree(fait.crees.length),
        details: fait.crees.length === 0 ? [] : [fait.apres < fait.avant ? tl.resultat(formaterTaille(fait.avant), formaterTaille(fait.apres), gain(fait.avant, fait.apres)) : tl.dejaCompacts],
      }),
    );
  }

  const plusieurs = fichiers.length > 1;
  const Chevron = avance ? IconChevronDown : IconChevronRight;
  return (
    <Stack gap="md" maw={720}>
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} details={taille !== null ? formaterTaille(taille) : undefined} bouton={t.choisir} changer={t.autre} />
      {seul && poids !== "illisible" && <CeQuiPese poids={poidsLu} />}
      {fichiers.length > 0 && (
        <Paper withBorder p="md">
          <Stack gap="sm">
            <Title order={5}>{t.niveau}</Title>
            <SegmentedControl value={niveau} onChange={(v) => choisirNiveau(v as Niveau)} data={(["legere", "moyenne", "forte"] as const).map((value) => ({ value, label: t.niveaux[value] }))} />
            <Text size="sm" c="dimmed">
              {personnalises ? `${t.niveauxAide[niveau]} ${t.avance.personnalises}.` : t.niveauxAide[niveau]}
            </Text>
            <div>
              <Button variant="subtle" size="compact-sm" color="gray" px={4} leftSection={<Chevron size={16} />} onClick={() => setAvance((ouvert) => !ouvert)} aria-expanded={avance} data-reglages-avances-bouton>
                {t.avance.titre}
              </Button>
            </div>
            <Collapse expanded={avance}>
              <ReglagesAvances reglages={reglages} onChange={setReglages} poids={seul ? poidsLu : null} modifies={personnalises} onRetablir={() => setReglages(REGLAGES[niveau])} />
            </Collapse>
            <BarreAction>
              <Action icone={IconArrowsMinimize} enCours={plusieurs ? lot.enCours : enCours} onClick={() => (plusieurs ? compresserTout() : void compresser())}>
                {plusieurs ? tl.action(fichiers.length) : t.compresser}
              </Action>
            </BarreAction>
          </Stack>
        </Paper>
      )}
      {plusieurs ? <SuiviLot lot={lot} /> : <Resultat cree={cree} onFermer={() => setCree(null)} />}
      {!plusieurs && cree && poidsLu && apres && <AvantApres avant={poidsLu} apres={apres} />}
    </Stack>
  );
}
