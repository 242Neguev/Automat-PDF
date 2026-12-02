// Enchaîner des outils (1.6.0) : plusieurs outils d'un coup, sur un PDF ou sur tout un lot, dans
// l'ordre où aucun ne défait le travail d'un autre ; chaque PDF n'est écrit qu'une fois, à la fin.
// Une chaîne se reprend d'un clic : prête à l'emploi, ou enregistrée (sans son mot de passe).
import { useEffect, useRef, useState, type ChangeEvent } from "react";
import { Alert, Box, Button, Checkbox, Collapse, Group, List, Modal, Paper, PasswordInput, Progress, SegmentedControl, Select, Stack, Switch, Text, TextInput, ThemeIcon, Title } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import {
  IconArchive,
  IconArrowsMinimize,
  IconCheck,
  IconChevronDown,
  IconChevronRight,
  IconClockCheck,
  IconDeviceFloppy,
  IconListNumbers,
  IconLock,
  IconNumbers,
  IconSpyOff,
  IconTextScan2,
  IconTrash,
} from "@tabler/icons-react";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { enchainerOutils, enregistrerChaines, lireChaines, type AvanceeChaine, type EtapeChaine, type OutilChaine, type SortieChaine } from "../../coeur";
import {
  avecChaine,
  avecOutil,
  batesRepris,
  CHAINE_DE_DEPART,
  compteRendu,
  dejaEnregistree,
  empechement,
  etapesDe,
  lireChainesEnregistrees,
  MODELES,
  nomTraite,
  ORDRE,
  partFaite,
  sansChaine,
  type Chaine,
  type ChaineEnregistree,
  type ReglagesMarques,
} from "../../donnees/chaines";
import { aCote, dossierDe, nomDe } from "../../donnees/chemins";
import { auNiveau, memesReglages, REGLAGES, type Niveau } from "../../donnees/compression";
import { SORTES } from "../../donnees/informations";
import { ajouter, dernierFait, suiteApresLot } from "../../donnees/lot";
import { batesDeDepart, dateDuJour, garderSuiteBates, lireSuiteBates, numeroBates, type SuiteBates } from "../../donnees/marques";
import { textes } from "../../textes";
import EnTetePied from "../annoter/EnTetePied";
import TamponFiligrane from "../annoter/TamponFiligrane";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import ChoixPdf from "../commun/ChoixPdf";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { ReglagesAvances } from "../optimiser/CeQuiPese";

const t = textes.chaines;

/** L'icône de chaque outil de la chaîne, celle de l'outil seul (outils.tsx). */
const ICONES: Record<OutilChaine, typeof IconCheck> = {
  ocr: IconTextScan2,
  marques: IconNumbers,
  informationsCachees: IconSpyOff,
  compresser: IconArrowsMinimize,
  pdfa: IconArchive,
  horodater: IconClockCheck,
  motDePasse: IconLock,
};

/** La valeur d'une chaîne dans la liste : prête à l'emploi (« modele:archiver ») ou enregistrée (« chaine:Mon archivage »). */
const valeurModele = (cle: string) => `modele:${cle}`;
const valeurChaine = (nom: string) => `chaine:${nom}`;

/** Le compte rendu d'une chaîne faite : les PDF écrits (le seul, ou leur dossier), et ceux en échec. */
interface CompteRendu {
  cree: Cree | null;
  echecs: string[];
}

/** Les réglages d'un outil de la chaîne, sous son interrupteur. */
function ReglagesOutil({
  outil,
  chaine,
  onChaine,
  suite,
  motDePasse,
  onMotDePasse,
  confirmation,
  onConfirmation,
}: {
  outil: OutilChaine;
  chaine: Chaine;
  onChaine: (modification: (chaine: Chaine) => Chaine) => void;
  suite: SuiteBates | null;
  motDePasse: string;
  onMotDePasse: (valeur: string) => void;
  confirmation: string;
  onConfirmation: (valeur: string) => void;
}) {
  const [avance, setAvance] = useState(false);
  const marques = (modification: Partial<ReglagesMarques>) => onChaine((actuelle) => ({ ...actuelle, marques: { ...actuelle.marques, ...modification } }));
  switch (outil) {
    case "ocr":
      return (
        <Text size="sm" c="dimmed">
          {t.ocrAide}
        </Text>
      );
    case "marques": {
      const m = chaine.marques;
      return (
        <Stack gap="sm">
          <EnTetePied
            actif={m.avecEnTete}
            onActif={(avecEnTete) => marques({ avecEnTete })}
            zones={m.zones}
            onZones={(zones) => marques({ zones })}
            reglages={{ taille: m.taille, premier: m.premier, margeMm: m.margeMm }}
            onReglages={(reglages) => marques(reglages)}
            bates={m.bates}
            onBates={(bates) => marques({ bates })}
            suite={suite}
          />
          <TamponFiligrane
            actif={m.avecTampon}
            onActif={(avecTampon) => marques({ avecTampon })}
            tampon={m.tampon}
            onTampon={(modification) => onChaine((actuelle) => ({ ...actuelle, marques: { ...actuelle.marques, tampon: { ...actuelle.marques.tampon, ...modification } } }))}
            enImage={m.enImage}
            onEnImage={(enImage) => marques({ enImage })}
          />
          <Stack gap={6}>
            <Text size="sm" fw={500}>
              {t.pages}
            </Text>
            <SegmentedControl
              value={m.pages}
              onChange={(pages) => marques({ pages: pages as ReglagesMarques["pages"] })}
              data={(["toutes", "sauf-premiere", "certaines"] as const).map((value) => ({ value, label: textes.marques.choixPages[value] }))}
            />
            {m.pages === "certaines" && <TextInput label={textes.marques.plages} description={textes.marques.plagesAide} value={m.plages} onChange={(e) => marques({ plages: e.currentTarget.value })} />}
            <Text size="xs" c="dimmed">
              {t.marquesAide}
            </Text>
          </Stack>
        </Stack>
      );
    }
    case "informationsCachees":
      return (
        <Stack gap="xs">
          <Text size="sm" c="dimmed">
            {t.informationsAide}
          </Text>
          {SORTES.map((sorte) => (
            <Checkbox
              key={sorte}
              label={textes.informationsCachees.sortes[sorte].nom}
              description={textes.informationsCachees.sortes[sorte].aide}
              checked={chaine.informations[sorte]}
              onChange={(e) => {
                const coche = e.currentTarget.checked;
                onChaine((actuelle) => ({ ...actuelle, informations: { ...actuelle.informations, [sorte]: coche } }));
              }}
              data-retirer-information={sorte}
            />
          ))}
        </Stack>
      );
    case "compresser": {
      const tc = textes.compression;
      const personnalises = !memesReglages(chaine.compression, REGLAGES[chaine.niveau]);
      const Chevron = avance ? IconChevronDown : IconChevronRight;
      return (
        <Stack gap="xs">
          <SegmentedControl
            value={chaine.niveau}
            onChange={(valeur) => onChaine((actuelle) => ({ ...actuelle, niveau: valeur as Niveau, compression: auNiveau(valeur as Niveau, actuelle.compression) }))}
            data={(["legere", "moyenne", "forte"] as const).map((value) => ({ value, label: tc.niveaux[value] }))}
          />
          <Text size="sm" c="dimmed">
            {personnalises ? `${tc.niveauxAide[chaine.niveau]} ${tc.avance.personnalises}.` : tc.niveauxAide[chaine.niveau]}
          </Text>
          <div>
            <Button variant="subtle" size="compact-sm" color="gray" px={4} leftSection={<Chevron size={16} />} onClick={() => setAvance((ouvert) => !ouvert)} aria-expanded={avance}>
              {tc.avance.titre}
            </Button>
          </div>
          <Collapse expanded={avance}>
            <ReglagesAvances
              reglages={chaine.compression}
              onChange={(compression) => onChaine((actuelle) => ({ ...actuelle, compression }))}
              poids={null}
              modifies={personnalises}
              onRetablir={() => onChaine((actuelle) => ({ ...actuelle, compression: REGLAGES[actuelle.niveau] }))}
            />
          </Collapse>
        </Stack>
      );
    }
    case "pdfa":
      return (
        <Stack gap="xs">
          <Text size="sm" c="dimmed">
            {textes.pdfa.fidele}
          </Text>
          <Checkbox
            label={t.pdfaGarder}
            description={textes.pdfa.garderAide}
            checked={chaine.pdfa.garderPiecesJointes}
            onChange={(e) => {
              const garderPiecesJointes = e.currentTarget.checked;
              onChaine((actuelle) => ({ ...actuelle, pdfa: { garderPiecesJointes } }));
            }}
          />
        </Stack>
      );
    case "horodater":
      return (
        <Stack gap="xs">
          <Text size="sm" c="dimmed">
            {textes.horodater.explication}
          </Text>
          <Checkbox
            label={textes.horodater.valider}
            description={textes.horodater.validerAide}
            checked={chaine.valider}
            onChange={(e) => {
              const valider = e.currentTarget.checked;
              onChaine((actuelle) => ({ ...actuelle, valider }));
            }}
          />
        </Stack>
      );
    case "motDePasse": {
      const tm = textes.motDePasse;
      const droit = (cle: keyof Chaine["droits"]) => (e: ChangeEvent<HTMLInputElement>) => {
        const coche = e.currentTarget.checked;
        onChaine((actuelle) => ({ ...actuelle, droits: { ...actuelle.droits, [cle]: coche } }));
      };
      return (
        <Stack gap="xs">
          <PasswordInput label={tm.motDePasse} description={t.motDePasseAide} value={motDePasse} onChange={(e) => onMotDePasse(e.currentTarget.value)} data-mot-de-passe-chaine />
          <PasswordInput
            label={tm.confirmation}
            value={confirmation}
            onChange={(e) => onConfirmation(e.currentTarget.value)}
            error={confirmation !== "" && confirmation !== motDePasse ? tm.differents : undefined}
          />
          <Text size="sm" fw={500} mt={4}>
            {tm.droits}
          </Text>
          <Switch label={tm.impression} checked={chaine.droits.impression} onChange={droit("impression")} />
          <Switch label={tm.copie} checked={chaine.droits.copie} onChange={droit("copie")} />
          <Switch label={tm.modification} checked={chaine.droits.modification} onChange={droit("modification")} />
        </Stack>
      );
    }
  }
}

export default function Enchainer() {
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [suite, setSuite] = useState<SuiteBates | null>(() => lireSuiteBates());
  const [chaine, setChaine] = useState<Chaine>(() => ({ ...CHAINE_DE_DEPART, marques: { ...CHAINE_DE_DEPART.marques, bates: batesDeDepart(suite) } }));
  const [date] = useState(() => dateDuJour());
  const [motDePasse, setMotDePasse] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [enregistrees, setEnregistrees] = useState<ChaineEnregistree[]>([]);
  const [choisie, setChoisie] = useState<string | null>(null);
  const [nomEnregistrement, setNomEnregistrement] = useState<string | null>(null);
  const [aSupprimer, setASupprimer] = useState<string | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [avancee, setAvancee] = useState<AvanceeChaine | null>(null);
  const [etapesLancees, setEtapesLancees] = useState<EtapeChaine[]>([]);
  const [resultat, setResultat] = useState<CompteRendu | null>(null);
  // L'avancement n'est écouté que pendant la chaîne.
  const actif = useRef(false);

  useEffect(() => {
    lireChaines().then((contenu) => setEnregistrees(lireChainesEnregistrees(contenu)), signalerErreur);
    const arret = listen<AvanceeChaine>("progression-chaine", (evenement) => {
      if (actif.current) setAvancee(evenement.payload);
    }).catch(() => () => {});
    return () => void arret.then((arreter) => arreter());
  }, []);

  useFichiersRecus("enchainer", (recus) => setFichiers(ajouter([], recus)));

  const changer = (modification: (actuelle: Chaine) => Chaine) => setChaine(modification);
  const preparees = etapesDe(chaine, motDePasse, date);
  const differents = chaine.outils.includes("motDePasse") && motDePasse !== "" && confirmation !== motDePasse;
  const raison =
    fichiers.length === 0
      ? t.raisons.pdf
      : "raison" in preparees
        ? (preparees.message ?? t.raisons[preparees.raison])
        : chaine.outils.includes("motDePasse") && !confirmation
          ? t.raisons.confirmation
          : differents
            ? t.raisons.differents
            : null;

  /** Reprend une chaîne prête à l'emploi ou enregistrée ; les numéros Bates continuent la suite gardée. */
  function reprendre(valeur: string | null) {
    setChoisie(valeur);
    const nom = valeur?.startsWith("chaine:") ? valeur.slice("chaine:".length) : null;
    const reprise = valeur?.startsWith("modele:") ? MODELES.find((modele) => valeurModele(modele.cle) === valeur)?.chaine : enregistrees.find((existante) => existante.nom === nom);
    if (!reprise) return;
    const { outils, marques, informations, niveau, compression, pdfa, valider, droits, suffixe } = reprise;
    setChaine({ outils, marques: { ...marques, bates: batesRepris(marques.bates, suite) }, informations, niveau, compression, pdfa, valider, droits, suffixe });
    const titre = nom ?? t.modeles[MODELES.find((modele) => valeurModele(modele.cle) === valeur)?.cle ?? "archiver"].nom;
    notifications.show({ color: "teal", icon: <IconCheck size={18} />, title: t.enregistrees.reprise(titre), message: outils.includes("motDePasse") ? t.enregistrees.retaper : "" });
  }

  async function enregistrer() {
    const nom = nomEnregistrement?.trim();
    if (!nom) return;
    const nouvelles = avecChaine(enregistrees, { ...chaine, nom });
    try {
      await enregistrerChaines(JSON.stringify(nouvelles, null, 2));
      setEnregistrees(nouvelles);
      setChoisie(valeurChaine(nouvelles.find((existante) => existante.nom.toLocaleLowerCase("fr") === nom.toLocaleLowerCase("fr"))?.nom ?? nom));
      setNomEnregistrement(null);
      notifications.show({ color: "teal", icon: <IconCheck size={18} />, title: t.enregistrees.enregistree(nom), message: "" });
    } catch (e) {
      signalerErreur(e);
    }
  }

  async function supprimer() {
    const nom = aSupprimer;
    setASupprimer(null);
    if (!nom) return;
    const nouvelles = sansChaine(enregistrees, nom);
    try {
      await enregistrerChaines(JSON.stringify(nouvelles, null, 2));
      setEnregistrees(nouvelles);
      setChoisie(null);
      notifications.show({ color: "teal", icon: <IconCheck size={18} />, title: t.enregistrees.supprimee(nom), message: "" });
    } catch (e) {
      signalerErreur(e);
    }
  }

  async function lancer() {
    if (raison || "raison" in preparees) return;
    const premier = fichiers[0];
    let sortie: SortieChaine;
    if (fichiers.length === 1) {
      const chemin = await save({ defaultPath: aCote(premier, nomTraite(nomDe(premier), chaine.suffixe)), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
      if (!chemin) return;
      sortie = { sorte: "fichier", chemin };
    } else {
      const dossier = await open({ directory: true, multiple: false, title: textes.lot.dossierSortie, defaultPath: dossierDe(premier) || undefined });
      if (typeof dossier !== "string") return;
      sortie = { sorte: "dossier", dossier, suffixe: chaine.suffixe };
    }
    actif.current = true;
    setEnCours(true);
    setAvancee(null);
    setEtapesLancees(preparees.etapes);
    setResultat(null);
    try {
      const lot = await enchainerOutils(fichiers, preparees.etapes, sortie);
      const { details, attention } = compteRendu(lot, fichiers.map(nomDe));
      const marques = preparees.etapes.find((etape) => etape.outil === "marques");
      const bates = marques?.outil === "marques" ? marques.options.enTete?.bates : null;
      if (lot.bates && bates) {
        // La suite des numéros Bates : gardée, et proposée pour la prochaine fois.
        const nouvelle = suiteApresLot(bates, lot.bates, nomDe(dernierFait(fichiers, lot.echecs) ?? ""));
        details.unshift(textes.marques.batesCrees(numeroBates(bates, lot.bates[0]), nouvelle.dernier), textes.marques.batesSuivant(nouvelle.suivant));
        garderSuiteBates(nouvelle);
        setSuite(nouvelle);
        setChaine((actuelle) => ({ ...actuelle, marques: { ...actuelle.marques, bates: { ...actuelle.marques.bates, premier: nouvelle.suivant } } }));
      }
      const titre = t.cree(lot.crees.length);
      setResultat({
        cree:
          lot.crees.length === 0
            ? null
            : sortie.sorte === "dossier" && lot.crees.length > 1
              ? { titre, chemin: sortie.dossier, dossier: true, details, attention }
              : { titre, chemin: lot.crees[0], details, attention },
        echecs: lot.echecs.map((echec) => textes.lot.echec(nomDe(fichiers[echec.rang] ?? ""), echec.message)),
      });
    } catch (e) {
      signalerErreur(e);
    } finally {
      actif.current = false;
      setEnCours(false);
      setAvancee(null);
    }
  }

  const exemple = nomTraite(fichiers.length > 0 ? nomDe(fichiers[0]) : "Contrat.pdf", chaine.suffixe);
  const etapeEnCours = avancee ? etapesLancees[avancee.etape] : undefined;
  let numero = 0;

  return (
    <Stack gap="md" maw={760}>
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} bouton={t.choisir} changer={t.autre} />

      <Paper withBorder p="md" bg="var(--automat-encart)" data-chaines>
        <Stack gap={6}>
          <Group align="flex-end" gap="sm">
            <Select
              label={t.enregistrees.titre}
              placeholder={t.enregistrees.choisir}
              data={[
                { group: t.enregistrees.pretes, items: MODELES.map((modele) => ({ value: valeurModele(modele.cle), label: t.modeles[modele.cle].nom })) },
                ...(enregistrees.length > 0 ? [{ group: t.enregistrees.votres, items: enregistrees.map((existante) => ({ value: valeurChaine(existante.nom), label: existante.nom })) }] : []),
              ]}
              renderOption={({ option }) => {
                const modele = MODELES.find((m) => valeurModele(m.cle) === option.value);
                return (
                  <div>
                    <Text size="sm">{option.label}</Text>
                    {modele && (
                      <Text size="xs" c="dimmed">
                        {t.modeles[modele.cle].description}
                      </Text>
                    )}
                  </div>
                );
              }}
              value={choisie}
              onChange={reprendre}
              style={{ flex: 1 }}
              data-choix-chaine
            />
            <Button
              variant="light"
              leftSection={<IconDeviceFloppy size={18} />}
              onClick={() => setNomEnregistrement(choisie?.startsWith("chaine:") ? choisie.slice("chaine:".length) : t.enregistrees.nomParDefaut)}
              disabled={chaine.outils.length === 0}
              data-enregistrer-chaine
            >
              {t.enregistrees.enregistrer}
            </Button>
            {choisie?.startsWith("chaine:") && (
              <Button variant="subtle" color="red" leftSection={<IconTrash size={18} />} onClick={() => setASupprimer(choisie.slice("chaine:".length))}>
                {t.enregistrees.supprimer}
              </Button>
            )}
          </Group>
          <Text size="sm" c="dimmed">
            {t.enregistrees.aide}
          </Text>
        </Stack>
      </Paper>

      <Stack gap="xs">
        <div>
          <Title order={4}>{t.etapes}</Title>
          <Text size="sm" c="dimmed">
            {t.etapesAide}
          </Text>
        </div>
        {ORDRE.map((outil) => {
          const actifOutil = chaine.outils.includes(outil);
          const empeche = actifOutil ? null : empechement(chaine.outils, outil);
          const Icone = ICONES[outil];
          if (actifOutil) numero += 1;
          return (
            <Paper key={outil} withBorder p="md" data-outil-chaine={outil} data-actif={actifOutil || undefined}>
              <Group gap="sm" wrap="nowrap" align="flex-start">
                {actifOutil ? (
                  <span className="numero-etape" data-numero-outil={numero}>
                    {numero}
                  </span>
                ) : (
                  <ThemeIcon variant="light" color="gray" radius="xl" size={28} aria-hidden>
                    <Icone size={16} />
                  </ThemeIcon>
                )}
                <Box style={{ flex: 1, minWidth: 0 }}>
                  <Switch
                    checked={actifOutil}
                    disabled={!!empeche}
                    onChange={(e) => {
                      const coche = e.currentTarget.checked;
                      setChaine((actuelle) => avecOutil(actuelle, outil, coche));
                    }}
                    label={
                      <Text fw={600} size="sm">
                        {t.outils[outil].titre}
                      </Text>
                    }
                    description={empeche ? t.incompatibles[empeche] : t.outils[outil].aide}
                    labelPosition="left"
                    styles={{ body: { justifyContent: "space-between" }, labelWrapper: { flex: 1 } }}
                    data-activer-outil={outil}
                  />
                  <Collapse expanded={actifOutil}>
                    <Box pt="sm">
                      <ReglagesOutil
                        outil={outil}
                        chaine={chaine}
                        onChaine={changer}
                        suite={suite}
                        motDePasse={motDePasse}
                        onMotDePasse={setMotDePasse}
                        confirmation={confirmation}
                        onConfirmation={setConfirmation}
                      />
                    </Box>
                  </Collapse>
                </Box>
              </Group>
            </Paper>
          );
        })}
        <Text size="xs" c="dimmed">
          {t.signe}
        </Text>
      </Stack>

      <Paper withBorder p="md">
        <TextInput label={t.nom} description={t.nomAide(exemple)} value={chaine.suffixe} onChange={(e) => setChaine({ ...chaine, suffixe: e.currentTarget.value })} maw={360} data-suffixe-chaine />
      </Paper>

      <BarreAction>
        <Action icone={IconListNumbers} enCours={enCours} raison={raison} onClick={() => void lancer()}>
          {t.lancer(fichiers.length)}
        </Action>
      </BarreAction>

      {enCours && avancee && (
        <div data-avancement-chaine>
          <Progress value={100 * partFaite(avancee, etapesLancees.length)} />
          <Text size="sm" c="dimmed" mt={4}>
            {[avancee.total > 1 ? t.avancement(avancee.fait, avancee.total) : null, etapeEnCours ? t.enCours(t.outils[etapeEnCours.outil].titre, avancee.page, avancee.pages) : null].filter(Boolean).join(" · ")}
          </Text>
        </div>
      )}
      {resultat?.cree && <Resultat cree={resultat.cree} onFermer={() => setResultat(null)} />}
      {resultat && resultat.echecs.length > 0 && (
        <Alert color="red" title={textes.lot.echecs(resultat.echecs.length)} data-echecs-chaine>
          <List size="sm" spacing={2}>
            {resultat.echecs.map((ligne, rang) => (
              <List.Item key={rang} style={{ overflowWrap: "anywhere" }}>
                {ligne}
              </List.Item>
            ))}
          </List>
        </Alert>
      )}

      <Modal opened={nomEnregistrement !== null} onClose={() => setNomEnregistrement(null)} title={t.enregistrees.enregistrer}>
        <Stack gap="sm">
          <TextInput
            label={t.enregistrees.nom}
            value={nomEnregistrement ?? ""}
            onChange={(e) => setNomEnregistrement(e.currentTarget.value)}
            description={nomEnregistrement !== null && dejaEnregistree(enregistrees, nomEnregistrement) ? t.enregistrees.remplace : undefined}
            data-autofocus
            data-nom-chaine
          />
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setNomEnregistrement(null)}>
              {t.enregistrees.annuler}
            </Button>
            <Button onClick={() => void enregistrer()} disabled={!nomEnregistrement?.trim()} data-valider-chaine>
              {t.enregistrees.valider}
            </Button>
          </Group>
        </Stack>
      </Modal>

      <Modal opened={aSupprimer !== null} onClose={() => setASupprimer(null)} title={aSupprimer ? t.enregistrees.supprimerTitre(aSupprimer) : ""}>
        <Stack gap="sm">
          <Text size="sm">{t.enregistrees.supprimerTexte}</Text>
          <Group justify="flex-end">
            <Button variant="default" onClick={() => setASupprimer(null)}>
              {t.enregistrees.annuler}
            </Button>
            <Button color="red" onClick={() => void supprimer()}>
              {t.enregistrees.supprimer}
            </Button>
          </Group>
        </Stack>
      </Modal>
    </Stack>
  );
}
