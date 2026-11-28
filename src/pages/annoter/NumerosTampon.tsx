// Numéros, en-tête, filigrane : en-tête et pied de page (numéros de page, date, nom du fichier,
// numéros Bates), tampon ou filigrane (texte ou image), sur les pages choisies, avec un aperçu
// fidèle de la page.
import { useEffect, useMemo, useState } from "react";
import { ActionIcon, Box, Group, Loader, Paper, SegmentedControl, Stack, Text, TextInput, Title, Tooltip } from "@mantine/core";
import { IconChevronLeft, IconChevronRight, IconStack2 } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { apercuMarques, marquerPdf, pagesPdf, type OptionsBates, type OptionsMarques, type OptionsTampon } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import {
  batesDeDepart,
  dateDuJour,
  DEPART,
  enTeteEnvoye,
  garderSuiteBates,
  lireSuiteBates,
  numeroBates,
  suiteApres,
  ZONES_DE_DEPART,
  type SuiteBates,
  type Zones,
} from "../../donnees/marques";
import { pagesSelon, type ChoixPages } from "../../donnees/plages";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { ZoneFichier } from "../commun/ZoneFichier";
import EnTetePied, { type ReglagesEnTete } from "./EnTetePied";
import TamponFiligrane from "./TamponFiligrane";

const t = textes.marques;
const LARGEUR_APERCU = 420;

export default function NumerosTampon() {
  const [source, setSource] = useState<{ chemin: string; nom: string; pages: number } | null>(null);
  const [avecEnTete, setAvecEnTete] = useState(true);
  const [zones, setZones] = useState<Zones>(ZONES_DE_DEPART);
  const [reglages, setReglages] = useState<ReglagesEnTete>({ taille: 10, premier: 1, margeMm: 10 });
  const [suite, setSuite] = useState<SuiteBates | null>(() => lireSuiteBates());
  const [bates, setBates] = useState<OptionsBates>(() => batesDeDepart(suite));
  const [date] = useState(() => dateDuJour());
  const [avecTampon, setAvecTampon] = useState(false);
  const [tampon, setTampon] = useState<OptionsTampon>({ texte: "COPIE", image: null, style: "filigrane", couleur: "gris", ...DEPART.filigrane, dessous: false });
  const [enImage, setEnImage] = useState(false);
  const [choix, setChoix] = useState<ChoixPages>("toutes");
  const [plages, setPlages] = useState("2-");
  const [page, setPage] = useState(0);
  const [apercu, setApercu] = useState<string | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const selection = source ? pagesSelon(choix, plages, source.pages, page) : null;
  const pagesChoisies = selection && "pages" in selection ? selection.pages : null;
  const enTete = useMemo(() => (avecEnTete ? enTeteEnvoye(zones, reglages, bates, date) : null), [avecEnTete, zones, reglages, bates, date]);
  // Une image pas encore choisie ne pose rien ; un texte ne garde pas l'image choisie avant.
  const tamponEnvoye = useMemo(() => (!avecTampon ? null : enImage ? (tampon.image ? tampon : null) : { ...tampon, image: null }), [avecTampon, enImage, tampon]);
  const aDessiner = (enTete !== null && enTete.zones.length > 0) || tamponEnvoye !== null;
  const options: OptionsMarques | null = useMemo(
    () => (aDessiner && pagesChoisies ? { enTete, tampon: tamponEnvoye, pages: pagesChoisies } : null),
    // Les pages choisies, par leur liste : `selection` est recalculée à chaque rendu.
    [aDessiner, enTete, tamponEnvoye, pagesChoisies?.join(",")],
  );

  // Aperçu fidèle de la page affichée, recalculé peu après chaque changement.
  useEffect(() => {
    if (!source || !options) return;
    let actuel = true;
    const minuteur = setTimeout(() => {
      apercuMarques(source.chemin, page, options, LARGEUR_APERCU * 2).then(
        (octets) =>
          actuel &&
          setApercu((precedent) => {
            if (precedent) URL.revokeObjectURL(precedent);
            return URL.createObjectURL(new Blob([octets], { type: "image/jpeg" }));
          }),
        (e) => actuel && signalerErreur(e),
      );
    }, 250);
    return () => {
      actuel = false;
      clearTimeout(minuteur);
    };
  }, [source, page, options]);

  async function choisir() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin === "string") await ouvrir(chemin);
  }

  async function ouvrir(chemin: string) {
    try {
      setSource({ chemin, nom: nomDe(chemin), pages: (await pagesPdf(chemin)).length });
      setPage(0);
      setApercu(null);
      setCree(null);
    } catch (e) {
      signalerErreur(e);
    }
  }
  useFichiersRecus("marques", (fichiers) => void ouvrir(fichiers[0]));

  async function creer() {
    if (!source || !options) return;
    const sortie = await save({ defaultPath: aCote(source.chemin, t.nomFichier(source.nom.replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      await marquerPdf(source.chemin, options, sortie);
      const details: string[] = [];
      if (options.enTete?.bates) {
        // La suite des numéros Bates : gardée, et proposée pour le prochain PDF.
        const nombre = options.pages.length > 0 ? options.pages.length : source.pages;
        const nouvelle = suiteApres(options.enTete.bates, nombre, source.nom);
        details.push(t.batesCrees(numeroBates(options.enTete.bates, options.enTete.bates.premier), nouvelle.dernier), t.batesSuivant(nouvelle.suivant));
        garderSuiteBates(nouvelle);
        setSuite(nouvelle);
        setBates((actuels) => ({ ...actuels, premier: nouvelle.suivant }));
      }
      setCree({ titre: t.cree, chemin: sortie, details: details.length > 0 ? details : undefined });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  const raison = !source
    ? t.raisons.pdf
    : avecTampon && enImage && !tampon.image && !(enTete && enTete.zones.length > 0)
      ? t.raisons.image
      : !aDessiner
        ? t.rien
        : !options
          ? t.raisons.pages
          : null;

  return (
    <Stack gap="md">
      <Box maw={720}>
        <ZoneFichier
          fichier={source ? { nom: source.nom, details: textes.pdf.pages(source.pages) } : null}
          invite={textes.depot.pdf}
          bouton={t.choisir}
          changer={t.autre}
          onChoisir={() => void choisir()}
        />
      </Box>

      {/* Fenêtre étroite (portable) : l'aperçu passe sous les réglages au lieu de les écraser. */}
      <Group align="flex-start" gap="lg">
        <Stack gap="md" style={{ flex: "1 1 340px", minWidth: 0 }} maw={620}>
          <EnTetePied
            actif={avecEnTete}
            onActif={setAvecEnTete}
            zones={zones}
            onZones={setZones}
            reglages={reglages}
            onReglages={setReglages}
            bates={bates}
            onBates={setBates}
            suite={suite}
          />

          <TamponFiligrane
            actif={avecTampon}
            onActif={setAvecTampon}
            tampon={tampon}
            onTampon={(modification) => setTampon((actuel) => ({ ...actuel, ...modification }))}
            enImage={enImage}
            onEnImage={setEnImage}
          />

          <Paper withBorder p="md">
            <Stack gap="xs">
              <Title order={5}>{t.pages}</Title>
              <SegmentedControl value={choix} onChange={(v) => setChoix(v as ChoixPages)} data={(["toutes", "sauf-premiere", "certaines"] as const).map((value) => ({ value, label: t.choixPages[value] }))} />
              {choix === "certaines" && (
                <TextInput label={t.plages} description={t.plagesAide} value={plages} onChange={(e) => setPlages(e.currentTarget.value)} error={selection && "erreur" in selection ? selection.erreur : undefined} />
              )}
              {choix === "sauf-premiere" && selection && "erreur" in selection && (
                <Text size="sm" c="red">
                  {selection.erreur}
                </Text>
              )}
            </Stack>
          </Paper>

          <BarreAction>
            <Action icone={IconStack2} enCours={enCours} raison={raison} onClick={() => void creer()}>
              {t.creer}
            </Action>
          </BarreAction>
          <Resultat cree={cree} onFermer={() => setCree(null)} />
        </Stack>

        {source && (
          <Paper withBorder p="md" data-apercu-marques style={{ position: "sticky", top: 12 }}>
            <Stack gap="xs" align="center">
              <Group justify="space-between" w="100%">
                <Title order={5}>{t.apercu}</Title>
                <Group gap={4}>
                  <Tooltip label={t.precedente}>
                    <ActionIcon variant="default" aria-label={t.precedente} disabled={page === 0} onClick={() => setPage((p) => p - 1)}>
                      <IconChevronLeft size={16} />
                    </ActionIcon>
                  </Tooltip>
                  <Text size="sm" w={110} ta="center">
                    {t.page(page + 1, source.pages)}
                  </Text>
                  <Tooltip label={t.suivante}>
                    <ActionIcon variant="default" aria-label={t.suivante} disabled={page >= source.pages - 1} onClick={() => setPage((p) => p + 1)}>
                      <IconChevronRight size={16} />
                    </ActionIcon>
                  </Tooltip>
                </Group>
              </Group>
              <Box w={LARGEUR_APERCU} mih={LARGEUR_APERCU} style={{ display: "flex", alignItems: "center", justifyContent: "center" }}>
                {apercu && options ? (
                  <img src={apercu} alt={t.page(page + 1, source.pages)} width={LARGEUR_APERCU} style={{ boxShadow: "var(--automat-ombre-page)" }} />
                ) : options ? (
                  <Loader size="sm" color="gray" />
                ) : (
                  <Text size="sm" c="dimmed">
                    {t.rien}
                  </Text>
                )}
              </Box>
            </Stack>
          </Paper>
        )}
      </Group>
    </Stack>
  );
}
