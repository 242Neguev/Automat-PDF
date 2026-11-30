// Rechercher dans des PDF : un mot, un nom ou un numéro dans tous les PDF d'un dossier (sous-dossiers
// compris, au choix) ou dans des PDF reçus ; les passages trouvés, PDF par PDF ; un clic ouvre le PDF
// dans le lecteur, à ce passage. Le cœur lit les PDF trois à la fois (recherche_dossier.rs) et garde
// leur texte : une autre recherche dans le même dossier est immédiate.
import { useRef, useState } from "react";
import { Alert, Anchor, Button, Checkbox, Group, List, Loader, Paper, Progress, Stack, Text, TextInput, ThemeIcon, Title, Tooltip, UnstyledButton } from "@mantine/core";
import { IconAlertTriangle, IconExternalLink, IconFileTypePdf, IconFiles, IconFolder, IconFolderSearch, IconSearch, IconTextScan2 } from "@tabler/icons-react";
import { open } from "@tauri-apps/plugin-dialog";
import { chercherDansPdf, enErreur, listerPdfDossier, type PassageTrouve, type TrouvesPdf } from "../../coeur";
import { nomDe } from "../../donnees/chemins";
import { bilan, dossierGarde, garderDossier, parcourir, sansDoublon, sousDossier, type Source } from "../../donnees/rechercheDossier";
import { textes } from "../../textes";
import { demanderLecture, demanderOutil, useFichiersRecus } from "../commun/reception";
import { signalerErreur } from "../commun/signalerErreur";
import { ZoneDepot } from "../commun/ZoneFichier";

const t = textes.rechercherDossier;
/** PDF lus en même temps par le cœur. */
const EN_MEME_TEMPS = 3;
/** Passages montrés d'abord pour chaque PDF (les autres, sur demande). */
const PASSAGES_MONTRES = 4;
/** Noms des PDF illisibles montrés au plus. */
const ILLISIBLES_MONTRES = 8;

/** Une recherche lancée : ce qu'on cherche, les PDF à lire, et ce que donnent ceux déjà lus. */
interface Recherche {
  numero: number;
  requete: string;
  /** Le dossier cherché (null : des PDF choisis). */
  dossier: string | null;
  /** Les PDF à lire (null : liste en cours). */
  fichiers: string[] | null;
  enPlus: boolean;
  lus: number;
  /** Les PDF où il y a des passages. */
  trouves: ReadonlyMap<string, TrouvesPdf>;
  sansTexte: string[];
  illisibles: string[];
  fini: boolean;
  arretee: boolean;
}

/** Un passage : sa page, et le texte autour, ce qui a été trouvé en couleur. */
function LignePassage({ passage, onClick }: { passage: PassageTrouve; onClick: () => void }) {
  return (
    <UnstyledButton className="ligne-passage" onClick={onClick} data-passage={passage.page + 1}>
      <Text size="xs" c="dimmed" w={42} style={{ flexShrink: 0 }}>
        {t.page(passage.page + 1)}
      </Text>
      <Text size="sm" lh={1.4} style={{ minWidth: 0, overflowWrap: "anywhere" }}>
        {passage.debutCoupe && "…"}
        {passage.avant}
        <mark className="passage-trouve">{passage.texte}</mark>
        {passage.apres}
        {passage.finCoupee && "…"}
      </Text>
    </UnstyledButton>
  );
}

/** Un PDF où il y a des passages : son nom, son sous-dossier, ses passages (les premiers, puis tous). */
function PdfTrouve({ chemin, trouves, requete, dossier }: { chemin: string; trouves: TrouvesPdf; requete: string; dossier: string | null }) {
  const [tous, setTous] = useState(false);
  const montres = tous ? trouves.passages : trouves.passages.slice(0, PASSAGES_MONTRES);
  const reste = trouves.passages.length - montres.length;
  const ou = sousDossier(dossier, chemin);
  const lire = (passage: PassageTrouve) => demanderLecture({ sorte: "passage", chemin, recherche: requete, page: passage.page, rang: passage.rang });
  return (
    <Paper withBorder p="sm" data-pdf-trouve={nomDe(chemin)}>
      <Group justify="space-between" wrap="nowrap" gap="sm">
        <Group gap="sm" wrap="nowrap" style={{ minWidth: 0 }}>
          <ThemeIcon variant="light" size={34} radius="md">
            <IconFileTypePdf size={20} stroke={1.6} />
          </ThemeIcon>
          <div style={{ minWidth: 0 }}>
            <Text fw={600} truncate title={chemin}>
              {nomDe(chemin)}
            </Text>
            {ou && (
              <Text size="xs" c="dimmed" truncate title={ou}>
                {ou}
              </Text>
            )}
          </div>
        </Group>
        <Group gap="sm" wrap="nowrap" style={{ flexShrink: 0 }}>
          <Text size="sm" c="dimmed">
            {t.passages(trouves.nombre)}
          </Text>
          <Tooltip label={t.ouvrirAide}>
            <Button size="xs" variant="light" leftSection={<IconExternalLink size={14} />} onClick={() => lire(trouves.passages[0])} data-ouvrir-pdf-trouve>
              {t.ouvrir}
            </Button>
          </Tooltip>
        </Group>
      </Group>
      <Stack gap={0} mt={6}>
        {montres.map((passage) => (
          <LignePassage key={`${passage.page}-${passage.rang}`} passage={passage} onClick={() => lire(passage)} />
        ))}
        {reste > 0 && (
          <Anchor component="button" size="sm" ml={8} mt={4} ta="left" onClick={() => setTous(true)} data-voir-autres>
            {t.voirAutres(reste)}
          </Anchor>
        )}
        {(tous || reste === 0) && trouves.nombre > trouves.passages.length && (
          <Text size="xs" c="dimmed" ml={8} mt={4}>
            {t.enPlus(trouves.nombre - trouves.passages.length)}
          </Text>
        )}
      </Stack>
    </Paper>
  );
}

/** Rechercher dans des PDF : où chercher, quoi chercher, puis les passages trouvés. */
export default function RechercherDossier() {
  const [source, setSource] = useState<Source | null>(() => {
    const garde = dossierGarde();
    return garde ? { sorte: "dossier", chemin: garde.chemin } : null;
  });
  const [sousDossiers, setSousDossiers] = useState(() => dossierGarde()?.sousDossiers ?? true);
  const [saisie, setSaisie] = useState("");
  const [entiers, setEntiers] = useState(false);
  const [recherche, setRecherche] = useState<Recherche | null>(null);
  const compteur = useRef(0);
  const arret = useRef(false);

  async function choisirDossier() {
    const choisi = await open({ directory: true, multiple: false });
    if (typeof choisi !== "string") return;
    setSource({ sorte: "dossier", chemin: choisi });
    garderDossier(choisi, sousDossiers);
  }

  useFichiersRecus("rechercher", (fichiers) => {
    setSource({ sorte: "fichiers", fichiers: sansDoublon(fichiers) });
    setRecherche(null);
  });

  async function lancer() {
    const requete = saisie.trim();
    if (!source || requete === "") return;
    const numero = ++compteur.current;
    arret.current = false;
    const dossier = source.sorte === "dossier" ? source.chemin : null;
    setRecherche({ numero, requete, dossier, fichiers: null, enPlus: false, lus: 0, trouves: new Map(), sansTexte: [], illisibles: [], fini: false, arretee: false });
    // Chaque PDF lu met à jour la recherche en cours, et seulement elle.
    const maj = (changer: (actuelle: Recherche) => Recherche) => setRecherche((actuelle) => (actuelle && actuelle.numero === numero ? changer(actuelle) : actuelle));
    try {
      const liste = source.sorte === "dossier" ? await listerPdfDossier(source.chemin, sousDossiers) : { fichiers: source.fichiers, enPlus: false };
      if (numero !== compteur.current) return;
      if (source.sorte === "dossier") garderDossier(source.chemin, sousDossiers);
      maj((actuelle) => ({ ...actuelle, fichiers: liste.fichiers, enPlus: liste.enPlus }));
      const fin = () => arret.current || numero !== compteur.current;
      await parcourir(
        liste.fichiers,
        async (chemin) => {
          try {
            const trouves = await chercherDansPdf(chemin, requete, entiers);
            maj((actuelle) => ({
              ...actuelle,
              lus: actuelle.lus + 1,
              trouves: trouves.nombre > 0 ? new Map(actuelle.trouves).set(chemin, trouves) : actuelle.trouves,
              sansTexte: trouves.sansTexte ? [...actuelle.sansTexte, chemin] : actuelle.sansTexte,
            }));
          } catch (e) {
            console.warn(`Rechercher dans des PDF : ${nomDe(chemin)} :`, enErreur(e).message);
            maj((actuelle) => ({ ...actuelle, lus: actuelle.lus + 1, illisibles: [...actuelle.illisibles, chemin] }));
          }
        },
        EN_MEME_TEMPS,
        fin,
      );
      maj((actuelle) => ({ ...actuelle, fini: true, arretee: arret.current }));
    } catch (e) {
      if (numero !== compteur.current) return;
      setRecherche(null);
      signalerErreur(e);
    }
  }

  const fichiers = recherche?.fichiers ?? null;
  const trouves = recherche ? bilan(recherche.trouves) : { pdf: 0, passages: 0 };
  // Les PDF où il y a des passages, dans l'ordre du dossier.
  const ordre = recherche && fichiers ? fichiers.filter((chemin) => recherche.trouves.has(chemin)) : [];

  return (
    <Stack gap="md" maw={920}>
      {source === null ? (
        <ZoneDepot invite={t.inviteDossier} detail={t.detailDossier} bouton={t.choisirDossier} icone={IconFolderSearch} onChoisir={() => void choisirDossier()} />
      ) : (
        <Paper withBorder p="sm" radius="md" data-source-recherche={source.sorte}>
          <Group justify="space-between" wrap="nowrap" gap="sm">
            <Group gap="sm" wrap="nowrap" style={{ minWidth: 0 }}>
              <ThemeIcon variant="light" size={38} radius="md">
                {source.sorte === "dossier" ? <IconFolder size={22} stroke={1.6} /> : <IconFiles size={22} stroke={1.6} />}
              </ThemeIcon>
              <div style={{ minWidth: 0 }}>
                <Text fw={600} truncate>
                  {source.sorte === "dossier" ? nomDe(source.chemin) : t.fichiersChoisis(source.fichiers.length)}
                </Text>
                <Text size="sm" c="dimmed" truncate>
                  {source.sorte === "dossier" ? source.chemin : source.fichiers.map(nomDe).join(", ")}
                </Text>
              </div>
            </Group>
            <Button variant="light" leftSection={<IconFolderSearch size={18} />} onClick={() => void choisirDossier()} style={{ flexShrink: 0 }} data-choisir-dossier>
              {source.sorte === "dossier" ? t.autreDossier : t.choisirDossier}
            </Button>
          </Group>
          {source.sorte === "dossier" && (
            <Checkbox mt="sm" label={t.sousDossiers} checked={sousDossiers} onChange={(e) => setSousDossiers(e.currentTarget.checked)} data-sous-dossiers />
          )}
        </Paper>
      )}

      <Stack gap="xs">
        <Group align="flex-start" gap="sm" wrap="nowrap">
          <TextInput
            style={{ flex: 1 }}
            size="md"
            radius="md"
            leftSection={<IconSearch size={18} />}
            placeholder={t.placeholder}
            aria-label={t.placeholder}
            description={t.aide}
            inputWrapperOrder={["input", "description"]}
            value={saisie}
            onChange={(e) => setSaisie(e.currentTarget.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") void lancer();
            }}
            data-requete
          />
          <Button size="md" leftSection={<IconSearch size={18} />} disabled={!source || saisie.trim() === ""} onClick={() => void lancer()} data-lancer-recherche>
            {t.chercher}
          </Button>
        </Group>
        <Checkbox label={t.entiers} description={t.entiersAide} checked={entiers} onChange={(e) => setEntiers(e.currentTarget.checked)} data-entiers />
      </Stack>

      {recherche && !recherche.fini && (
        <Paper withBorder p="sm" data-recherche-en-cours>
          <Group justify="space-between" gap="sm">
            <Group gap="xs">
              <Loader size="sm" />
              <Text size="sm">{fichiers === null ? t.liste : t.lecture(recherche.lus, fichiers.length)}</Text>
            </Group>
            <Button size="xs" variant="default" onClick={() => (arret.current = true)} data-arreter>
              {t.arreter}
            </Button>
          </Group>
          {fichiers !== null && <Progress mt={8} value={(100 * recherche.lus) / Math.max(1, fichiers.length)} />}
        </Paper>
      )}

      {recherche && fichiers !== null && (
        <Stack gap="sm" data-resultats-recherche>
          {recherche.fini && (
            <div>
              <Title order={4} data-bilan-recherche={trouves.passages}>
                {fichiers.length === 0 ? t.aucunPdf : t.resultat(recherche.requete, trouves.passages, trouves.pdf)}
              </Title>
              {fichiers.length > 0 && (
                <Text size="sm" c="dimmed">
                  {recherche.arretee ? t.arretee(recherche.lus, fichiers.length) : t.dans(recherche.lus, recherche.dossier ? nomDe(recherche.dossier) : null)}
                </Text>
              )}
            </div>
          )}
          {recherche.enPlus && (
            <Alert color="orange" variant="light" icon={<IconAlertTriangle size={18} />} p="xs">
              <Text size="sm">{t.trop(fichiers.length)}</Text>
            </Alert>
          )}
          {recherche.sansTexte.length > 0 && (
            <Alert color="yellow" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-pdf-sans-texte={recherche.sansTexte.length}>
              <Stack gap={6}>
                <Text size="sm">{t.sansTexte(recherche.sansTexte.length)}</Text>
                <Text size="xs" c="dimmed">
                  {t.sansTexteAide}
                </Text>
                <Group>
                  <Button size="xs" radius="xl" leftSection={<IconTextScan2 size={15} />} onClick={() => demanderOutil("ocr", recherche.sansTexte)} data-reconnaitre-texte>
                    {t.reconnaitre}
                  </Button>
                </Group>
              </Stack>
            </Alert>
          )}
          {recherche.illisibles.length > 0 && (
            <Alert color="gray" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-pdf-illisibles={recherche.illisibles.length}>
              <Text size="sm">{t.illisibles(recherche.illisibles.length)}</Text>
              <List size="sm" mt={4}>
                {recherche.illisibles.slice(0, ILLISIBLES_MONTRES).map((chemin) => (
                  <List.Item key={chemin}>{nomDe(chemin)}</List.Item>
                ))}
                {recherche.illisibles.length > ILLISIBLES_MONTRES && <List.Item>…</List.Item>}
              </List>
            </Alert>
          )}
          {ordre.map((chemin) => (
            <PdfTrouve key={`${recherche.numero}-${chemin}`} chemin={chemin} trouves={recherche.trouves.get(chemin)!} requete={recherche.requete} dossier={recherche.dossier} />
          ))}
        </Stack>
      )}
    </Stack>
  );
}
