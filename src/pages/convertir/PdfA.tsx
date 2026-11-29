// Archiver en PDF/A : une copie du PDF au format de l'archivage (PDF/A-2b, ou PDF/A-3b avec ses
// pièces jointes), après avoir dit ce qui change. L'original n'est pas modifié.
import { useState } from "react";
import { Alert, Box, Checkbox, Group, List, Loader, Paper, Stack, Text, ThemeIcon, Title } from "@mantine/core";
import { IconAlertTriangle, IconArchive, IconCheck, IconPaperclip } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { convertirPdfa, examinerPdfa, type ExamenPdfa } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { aSurveiller, changements, normeChoisie, type Changement } from "../../donnees/pdfa";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { ZoneFichier } from "../commun/ZoneFichier";
import { designation } from "../organiser/pages";

const t = textes.pdfa;
/** Pièces jointes nommées au plus. */
const NOMS_MAX = 8;

/** Une ligne de ce qui change : son texte, son aide, et pour les pièces jointes, le choix de les garder. */
function Ligne({ changement, onGarder }: { changement: Changement; onGarder: (garder: boolean) => void }) {
  const attention = aSurveiller(changement);
  const [texte, aide] = ((): [string, string | null] => {
    switch (changement.sorte) {
      case "absentes":
        return [t.absentes(changement.polices), t.absentesAide(designation(changement.pages), changement.pages.length > 1)];
      case "piecesJointes":
        return [t.piecesJointes(changement.noms.length), changement.gardees ? t.garderAide : t.piecesRetirees(changement.noms.length)];
      case "polices":
        return [t.polices(changement.polices), t.policesAide(changement.polices.length)];
      case "actions":
        return [t.actions(changement.nombre), t.actionsAide];
      case "annotations":
        return [t.annotations(changement.nombre), t.annotationsAide];
      case "restrictions":
        return [t.restrictions, t.restrictionsAide];
      case "cmjn":
        return [t.cmjn, null];
    }
  })();
  return (
    <Group gap="sm" align="flex-start" wrap="nowrap" data-changement={changement.sorte}>
      <ThemeIcon size={26} radius="xl" variant="light" color={attention ? "orange" : "teal"}>
        {attention ? <IconAlertTriangle size={16} /> : changement.sorte === "piecesJointes" ? <IconPaperclip size={16} /> : <IconCheck size={16} />}
      </ThemeIcon>
      <Stack gap={2} style={{ flex: 1, minWidth: 0 }}>
        <Text size="sm" fw={500} style={{ overflowWrap: "anywhere" }}>
          {texte}
        </Text>
        {aide && (
          <Text size="xs" c="dimmed">
            {aide}
          </Text>
        )}
        {changement.sorte === "piecesJointes" && (
          <>
            <List size="sm" spacing={2} c="dimmed">
              {changement.noms.slice(0, NOMS_MAX).map((nom, i) => (
                <List.Item key={i} style={{ overflowWrap: "anywhere" }}>
                  {nom}
                </List.Item>
              ))}
              {changement.noms.length > NOMS_MAX && <List.Item>{textes.informationsCachees.etAutres(changement.noms.length - NOMS_MAX)}</List.Item>}
            </List>
            <Checkbox
              mt={4}
              label={t.garderPieces(changement.noms.length)}
              checked={changement.gardees}
              onChange={(e) => onGarder(e.currentTarget.checked)}
              data-garder-pieces
            />
          </>
        )}
      </Stack>
    </Group>
  );
}

/** Archiver en PDF/A : voir ce qui change, puis créer la copie. */
export default function PdfA() {
  const [source, setSource] = useState<{ chemin: string; nom: string } | null>(null);
  const [examen, setExamen] = useState<ExamenPdfa | null>(null);
  const [garder, setGarder] = useState(false);
  const [lecture, setLecture] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);

  async function choisir() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin === "string") await ouvrir(chemin);
  }

  async function ouvrir(chemin: string) {
    setSource({ chemin, nom: nomDe(chemin) });
    setExamen(null);
    setGarder(false);
    setCree(null);
    setLecture(true);
    try {
      setExamen(await examinerPdfa(chemin, { garderPiecesJointes: false }));
    } catch (e) {
      setSource(null);
      signalerErreur(e);
    } finally {
      setLecture(false);
    }
  }
  useFichiersRecus("pdfa", (fichiers) => void ouvrir(fichiers[0]));

  async function creer() {
    if (!source || !examen) return;
    const sortie = await save({ defaultPath: aCote(source.chemin, t.nomFichier(source.nom.replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      const fait = await convertirPdfa(source.chemin, { garderPiecesJointes: garder }, sortie);
      const enImage = fait.pagesEnImage;
      const details = [
        t.fait(fait.norme),
        ...(enImage.length > 0 ? [t.pagesFaites(designation(enImage), enImage.length > 1)] : []),
        ...(fait.signe ? [t.signatureRetiree] : []),
      ];
      setCree({ titre: t.cree, chemin: sortie, details, attention: enImage.length > 0 });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Stack gap="md" maw={720}>
      <ZoneFichier fichier={source} invite={textes.depot.pdf} bouton={t.choisir} changer={t.autre} onChoisir={() => void choisir()} />

      {lecture && (
        <Group gap="xs">
          <Loader size="sm" />
          <Text size="sm">{t.lecture}</Text>
        </Group>
      )}

      {examen && (
        <>
          <Paper withBorder p="md" data-pdfa>
            <Stack gap="sm">
              <Title order={5}>{t.titre}</Title>
              <Text size="sm" data-norme>
                {t.norme(normeChoisie(examen, garder))}
              </Text>
              {examen.declare && (
                <Text size="sm" c="dimmed" data-declare>
                  {t.declare(examen.declare)}
                </Text>
              )}
              {examen.signe && (
                <Alert color="yellow" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-signe>
                  <Text size="sm">{t.signe}</Text>
                </Alert>
              )}
              {changements(examen, garder).map((changement) => (
                <Ligne key={changement.sorte} changement={changement} onGarder={setGarder} />
              ))}
              <Box>
                <Text size="sm" c="dimmed">
                  {t.fidele}
                </Text>
              </Box>
            </Stack>
          </Paper>
          <BarreAction>
            <Action icone={IconArchive} enCours={enCours} onClick={() => void creer()}>
              {t.creer}
            </Action>
          </BarreAction>
          <Resultat cree={cree} onFermer={() => setCree(null)} />
        </>
      )}
    </Stack>
  );
}
