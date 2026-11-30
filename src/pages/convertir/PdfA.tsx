// Archiver en PDF/A : une copie du PDF au format de l'archivage (PDF/A-2b, ou PDF/A-3b avec ses
// pièces jointes), après avoir dit ce qui change. L'original n'est pas modifié.
import { useEffect, useState } from "react";
import { Alert, Box, Checkbox, Group, List, Loader, Paper, Stack, Text, ThemeIcon, Title } from "@mantine/core";
import { IconAlertTriangle, IconArchive, IconCheck, IconPaperclip } from "@tabler/icons-react";
import { save } from "@tauri-apps/plugin-dialog";
import { convertirPdfa, examinerPdfa, pdfaLot, type ExamenPdfa } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { ajouter } from "../../donnees/lot";
import { aSurveiller, changements, normeChoisie, type Changement } from "../../donnees/pdfa";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import ChoixPdf from "../commun/ChoixPdf";
import { SuiviLot, useLot } from "../commun/Lot";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { designation } from "../organiser/pages";

const t = textes.pdfa;
const tl = textes.lot.pdfa;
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


/**
 * Archiver en PDF/A : voir ce qui change, puis créer la copie ; à plusieurs PDF, une copie de
 * chacun dans un dossier choisi, et le compte rendu de ce qui a changé (traitement par lot).
 */
export default function PdfA() {
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [examen, setExamen] = useState<ExamenPdfa | null>(null);
  const [garder, setGarder] = useState(false);
  const [lecture, setLecture] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const lot = useLot();
  const seul = fichiers.length === 1 ? fichiers[0] : null;
  const plusieurs = fichiers.length > 1;

  // Un seul PDF : ce que la copie changera, dit avant de la créer.
  useEffect(() => {
    setExamen(null);
    setGarder(false);
    setCree(null);
    if (!seul) return;
    let actuel = true;
    setLecture(true);
    examinerPdfa(seul, { garderPiecesJointes: false })
      .then(
        (lu) => actuel && setExamen(lu),
        (e) => {
          if (!actuel) return;
          setFichiers([]);
          signalerErreur(e);
        },
      )
      .finally(() => actuel && setLecture(false));
    return () => {
      actuel = false;
    };
  }, [seul]);
  useFichiersRecus("pdfa", (recus) => setFichiers(ajouter([], recus)));

  async function creer() {
    if (!seul || !examen) return;
    const sortie = await save({ defaultPath: aCote(seul, t.nomFichier(nomDe(seul).replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      const fait = await convertirPdfa(seul, { garderPiecesJointes: garder }, sortie);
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

  function creerTout() {
    void lot.lancer(
      fichiers,
      (dossier) => pdfaLot(fichiers, { garderPiecesJointes: garder }, dossier),
      (fait) => {
        // Ce qu'il faut savoir de chaque PDF : ses pages passées en image, sa signature qui ne vaut plus.
        const remarques = fait.examens.flatMap(({ rang, examen: fini }) => {
          const nom = nomDe(fichiers[rang] ?? "");
          return [...(fini.pagesEnImage.length > 0 ? [tl.enImage(nom, designation(fini.pagesEnImage))] : []), ...(fini.signe ? [tl.signe(nom)] : [])];
        });
        return { titre: tl.cree(fait.crees.length), details: remarques.length > 0 ? remarques : undefined, attention: remarques.length > 0 };
      },
    );
  }

  return (
    <Stack gap="md" maw={720}>
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} bouton={t.choisir} changer={t.autre} />

      {lecture && (
        <Group gap="xs">
          <Loader size="sm" />
          <Text size="sm">{t.lecture}</Text>
        </Group>
      )}

      {seul && examen && (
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

      {plusieurs && (
        <>
          <Paper withBorder p="md" data-pdfa-lot>
            <Stack gap="sm">
              <Title order={5}>{tl.titre}</Title>
              <Text size="sm">{tl.aide}</Text>
              <Checkbox label={tl.garder} description={tl.garderAide} checked={garder} onChange={(e) => setGarder(e.currentTarget.checked)} data-garder-pieces-lot />
              <Text size="sm" c="dimmed">
                {t.fidele}
              </Text>
            </Stack>
          </Paper>
          <BarreAction>
            <Action icone={IconArchive} enCours={lot.enCours} onClick={creerTout}>
              {tl.action(fichiers.length)}
            </Action>
          </BarreAction>
          <SuiviLot lot={lot} />
        </>
      )}
    </Stack>
  );
}
