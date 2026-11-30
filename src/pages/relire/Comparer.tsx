// Comparer deux PDF : deux versions d'un document (un contrat, un devis). Ce qui a été ajouté,
// supprimé, modifié ou déplacé est listé, et surligné sur les pages des deux versions, côte à côte ;
// la nouvelle version peut être enregistrée avec un commentaire sur chaque différence. Seul le texte
// est comparé (comparaison.rs).
import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { ActionIcon, Alert, Box, Button, Center, Checkbox, Grid, Group, Loader, Paper, Progress, ScrollArea, Stack, Text, Title, Tooltip, UnstyledButton } from "@mantine/core";
import { useElementSize } from "@mantine/hooks";
import { IconAlertTriangle, IconArrowsLeftRight, IconChevronDown, IconChevronLeft, IconChevronRight, IconChevronUp, IconHighlight, IconTextScan2, IconZoomIn, IconZoomOut } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { annoterPdf, comparerPdf, type Comparaison, type DifferenceComparaison, type FormatPage, type SorteDifference } from "../../coeur";
import { pourLeCoeur } from "../../donnees/annotations";
import { aCote, nomDe } from "../../donnees/chemins";
import { annotationsDesDifferences, compter, court, marquesDeLaPage, nomAnnote, peuEnCommun, placer, rangeeDe, SORTES, type Fichiers, type Marque, type Version } from "../../donnees/comparaison";
import { ecrirePlages } from "../../donnees/plages";
import { textes } from "../../textes";
import { useFichiersRecus } from "../commun/reception";
import { useReconnaissance } from "../commun/reconnaissance";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { imagePage } from "../commun/vignettes";
import { ZoneFichier } from "../commun/ZoneFichier";

const t = textes.comparer;
const VERSIONS: readonly Version[] = ["avant", "apres"];
/** Couleur de chaque sorte dans la liste ; sur les pages, celles de interface.css (.marque-comparaison). */
const COULEURS: Record<SorteDifference, string> = { modification: "orange", ajout: "green", suppression: "red", deplacement: "blue" };
/** Agrandissements des pages, la première à la largeur de la place. */
const ZOOMS = [1, 1.5, 2, 3];
/** Écart entre les deux pages en regard, et marge autour de chaque page, en pixels. */
const ECART = 12;
const MARGE = 8;
/** Hauteur de la liste et des pages : la fenêtre, moins ce qui est au-dessus d'elles. */
const HAUTEUR = "max(420px, calc(100vh - 300px))";

/** Fait défiler `conteneur` pour mettre `element` en son milieu, en hauteur et en largeur. */
function centrer(conteneur: HTMLElement | null | undefined, element: Element | null | undefined) {
  if (!conteneur || !element) return;
  const boite = conteneur.getBoundingClientRect();
  const cible = element.getBoundingClientRect();
  conteneur.scrollTo({
    top: conteneur.scrollTop + cible.top - boite.top - (boite.height - cible.height) / 2,
    left: conteneur.scrollLeft + cible.left - boite.left - (boite.width - cible.width) / 2,
    behavior: "smooth",
  });
}

/** Fait défiler `conteneur`, juste assez pour que `element` y soit visible. */
function garderVisible(conteneur: HTMLElement | null, element: Element | null | undefined) {
  if (!conteneur || !element) return;
  const boite = conteneur.getBoundingClientRect();
  const cible = element.getBoundingClientRect();
  if (cible.top < boite.top) conteneur.scrollTop -= boite.top - cible.top + 8;
  else if (cible.bottom > boite.bottom) conteneur.scrollTop += cible.bottom - boite.bottom + 8;
}

/** Une différence dans la liste : sa sorte, ses pages, et ce qui a changé, dans son contexte. */
function LigneDifference({ difference, rang, actuelle, onClick }: { difference: DifferenceComparaison; rang: number; actuelle: boolean; onClick: () => void }) {
  const { sorte, avant, apres } = difference;
  const pages =
    sorte === "ajout" ? t.page(apres.page + 1) : sorte === "suppression" ? t.page(avant.page + 1) : sorte === "deplacement" ? t.deplace(avant.page + 1, apres.page + 1) : t.pages(avant.page + 1, apres.page + 1);
  const contexteAvant = difference.contexteAvant && <span className="texte-contexte">…{court(difference.contexteAvant, 60)} </span>;
  const contexteApres = difference.contexteApres && <span className="texte-contexte"> {court(difference.contexteApres, 60)}…</span>;
  return (
    <UnstyledButton className="ligne-difference" data-difference={rang} data-sorte={sorte} data-actuelle={actuelle || undefined} onClick={onClick}>
      <Group gap={8} wrap="nowrap" justify="space-between" mb={2}>
        <Text size="xs" fw={750} c={COULEURS[sorte]} tt="uppercase" style={{ letterSpacing: "0.05em" }}>
          {t.sortes[sorte].un}
        </Text>
        <Text size="xs" c="dimmed" ta="right">
          {pages}
        </Text>
      </Group>
      <Text size="sm" lh={1.4} style={{ overflowWrap: "anywhere" }}>
        {sorte === "modification" ? (
          <>
            <del className="texte-supprime">{court(avant.texte, 160)}</del> → <ins className="texte-ajoute">{court(apres.texte, 160)}</ins>
          </>
        ) : sorte === "ajout" ? (
          <>
            {contexteAvant}
            <ins className="texte-ajoute">{court(apres.texte, 200)}</ins>
            {contexteApres}
          </>
        ) : sorte === "suppression" ? (
          <>
            {contexteAvant}
            <del className="texte-supprime">{court(avant.texte, 200)}</del>
            {contexteApres}
          </>
        ) : (
          <span className="texte-deplace">{court(apres.texte, 200)}</span>
        )}
      </Text>
    </UnstyledButton>
  );
}

interface PropsPage {
  chemin: string;
  page: number;
  format: FormatPage;
  /** Largeur de la page à l'écran, en pixels. */
  largeur: number;
  version: Version;
  marques: Marque[];
  /** Rang de la différence choisie (ses marques sont cerclées). */
  actuelle: number | null;
  onMarque: (rang: number) => void;
}

/** Une page d'une version, à la largeur donnée, et les marques des différences posées dessus. */
function PageComparee({ chemin, page, format, largeur, version, marques, actuelle, onMarque }: PropsPage) {
  const [image, setImage] = useState<string | null>(null);
  const echelle = largeur / Math.max(1, format.largeur);
  const hauteur = Math.round(format.hauteur * echelle);
  // Image un peu plus large que la page affichée (écran haute définition), par paliers de 200 pixels.
  const demandee = Math.min(2400, Math.max(200, Math.ceil((largeur * (window.devicePixelRatio || 1)) / 200) * 200));

  useEffect(() => {
    let encoreVoulue = true;
    imagePage(chemin, page, demandee).then(
      (adresse) => encoreVoulue && setImage(adresse),
      () => undefined,
    );
    return () => {
      encoreVoulue = false;
    };
  }, [chemin, page, demandee]);

  return (
    <Box pos="relative" w={largeur} h={hauteur} style={{ flexShrink: 0, background: "white", boxShadow: "var(--automat-ombre-page)" }} data-page-comparee={version} data-page={page + 1}>
      {image ? (
        <img src={image} alt={t.alt(t.versions[version], page + 1)} draggable={false} style={{ width: "100%", height: "100%", display: "block", userSelect: "none" }} />
      ) : (
        <Center h="100%">
          <Loader size="sm" color="gray" />
        </Center>
      )}
      {marques.map((marque, i) => {
        const { x, y, largeur: l, hauteur: h } = marque.cadre;
        // Le texte manque ici : un trait, de la hauteur de la ligne.
        const style = marque.repere
          ? { left: x * echelle - 1.5, top: y * echelle, width: 3, height: Math.max(8, h * echelle) }
          : { left: x * echelle - 1, top: y * echelle - 1, width: l * echelle + 2, height: h * echelle + 2 };
        const libelle = t.marque(t.sortes[marque.sorte].un, court(marque.texte, 120));
        return (
          <button
            key={i}
            type="button"
            className="marque-comparaison"
            data-sorte={marque.sorte}
            data-repere={marque.repere || undefined}
            data-actuelle={marque.rang === actuelle || undefined}
            style={style}
            title={libelle}
            aria-label={libelle}
            onClick={() => onMarque(marque.rang)}
          />
        );
      })}
    </Box>
  );
}

/** Pas de page en regard : une place vide, de la hauteur de l'autre page. */
function SansPage({ version, largeur, hauteur }: { version: Version; largeur: number; hauteur: number }) {
  return (
    <Center w={largeur} h={hauteur} className="sans-page" data-sans-page={version} p="md">
      <Text size="sm" c="dimmed" ta="center" maw={260}>
        {t.sansPage[version]}
      </Text>
    </Center>
  );
}

/** Comparer deux PDF : choisir les deux versions, voir leurs différences, enregistrer la nouvelle annotée. */
export default function Comparer() {
  const [fichiers, setFichiers] = useState<Fichiers>({ avant: null, apres: null });
  const [ignorerEntetes, setIgnorerEntetes] = useState(true);
  /** La comparaison faite, et les deux fichiers comparés. */
  const [faite, setFaite] = useState<({ comparaison: Comparaison } & Record<Version, string>) | null>(null);
  const [lecture, setLecture] = useState(false);
  /** La différence choisie (rang dans la liste), et les pages en regard affichées (rang dans les rangées). */
  const [rang, setRang] = useState<number | null>(null);
  const [rangee, setRangee] = useState(0);
  const [zoom, setZoom] = useState(0);
  const [montrees, setMontrees] = useState<ReadonlySet<SorteDifference>>(() => new Set(SORTES));
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  /** Change pour refaire la comparaison : le texte des pages numérisées vient d'être reconnu. */
  const [relance, setRelance] = useState(0);
  const demande = useRef(0);
  const liste = useRef<HTMLDivElement>(null);
  /** Les deux panneaux où défilent les pages de chaque version. */
  const panneaux = useRef<Partial<Record<Version, HTMLDivElement | null>>>({});
  // La largeur visible d'un panneau (les deux sont égaux) : celle où la page doit tenir.
  const { ref: mesurer, width: largeurPanneau } = useElementSize();
  const reconnaissance = useReconnaissance();
  const { avant, apres } = fichiers;

  // Les deux versions choisies (ou un réglage changé) : la comparaison se fait aussitôt.
  useEffect(() => {
    const numero = ++demande.current;
    const pret = avant !== null && apres !== null && avant !== apres;
    setFaite(null);
    setRang(null);
    setRangee(0);
    setCree(null);
    setLecture(pret);
    if (!pret) return;
    comparerPdf(avant, apres, { ignorerEntetes })
      .then((comparaison) => {
        if (numero !== demande.current) return;
        setFaite({ avant, apres, comparaison });
        // La première différence d'emblée : on la voit sur les pages.
        if (comparaison.differences.length > 0) {
          setRang(0);
          setRangee(rangeeDe(comparaison, comparaison.differences[0]));
        }
      })
      .catch((e) => {
        if (numero === demande.current) signalerErreur(e);
      })
      .finally(() => {
        if (numero === demande.current) setLecture(false);
      });
  }, [avant, apres, ignorerEntetes, relance]);

  useFichiersRecus("comparer", (recus) => setFichiers((actuels) => placer(recus, actuels)));

  async function choisir(version: Version) {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin === "string") setFichiers((actuels) => ({ ...actuels, [version]: chemin }));
  }

  const comparaison = faite?.comparaison ?? null;
  const differences = useMemo(() => comparaison?.differences ?? [], [comparaison]);
  const comptes = useMemo(() => compter(differences), [differences]);
  /** Les différences montrées (rangs dans la liste) : celles des sortes que l'on n'a pas cachées. */
  const visibles = useMemo(() => differences.flatMap((difference, i) => (montrees.has(difference.sorte) ? [i] : [])), [differences, montrees]);
  const rangees = comparaison?.rangees ?? [];
  const enRegard = rangees[Math.min(rangee, rangees.length - 1)] ?? null;
  const position = rang === null ? -1 : visibles.indexOf(rang);

  // La différence choisie : visible dans la liste, et au milieu de chacune des deux pages.
  useEffect(() => {
    if (rang === null) return;
    garderVisible(liste.current, liste.current?.querySelector(`[data-difference="${rang}"]`));
    const minuterie = window.setTimeout(() => {
      for (const version of VERSIONS) centrer(panneaux.current[version], panneaux.current[version]?.querySelector("[data-actuelle]"));
    }, 50);
    return () => window.clearTimeout(minuterie);
  }, [rang, rangee, zoom]);

  function montrer(i: number) {
    if (!comparaison) return;
    setRang(i);
    setRangee(rangeeDe(comparaison, differences[i]));
  }

  function voisine(sens: 1 | -1) {
    if (visibles.length === 0) return;
    const suivante = position === -1 ? (sens === 1 ? 0 : visibles.length - 1) : Math.min(visibles.length - 1, Math.max(0, position + sens));
    montrer(visibles[suivante]);
  }

  function basculer(sorte: SorteDifference) {
    setMontrees((actuelles) => {
      const suivantes = new Set(actuelles);
      if (suivantes.has(sorte)) suivantes.delete(sorte);
      else suivantes.add(sorte);
      return suivantes;
    });
  }

  /** Les versions qui ont des pages sans texte, et ces pages. */
  const sansTexte = comparaison
    ? VERSIONS.map((version) => ({ version, pages: version === "avant" ? comparaison.sansTexteAvant : comparaison.sansTexteApres })).filter(({ pages }) => pages.length > 0)
    : [];

  async function reconnaitre() {
    if (!faite) return;
    try {
      for (const { version } of sansTexte) await reconnaissance.lancer(faite[version]);
      setRelance((n) => n + 1);
    } catch (e) {
      signalerErreur(e);
    }
  }

  async function creer() {
    if (!faite || faite.comparaison.differences.length === 0) return;
    const sortie = await save({ defaultPath: aCote(faite.apres, nomAnnote(nomDe(faite.apres))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      const { differences: toutes, enPlus } = faite.comparaison;
      await annoterPdf(faite.apres, pourLeCoeur(annotationsDesDifferences(toutes)), sortie);
      setCree({ titre: t.cree, chemin: sortie, details: [t.annotees(toutes.length), ...(enPlus > 0 ? [t.nonAnnotees(enPlus)] : [])] });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  // Chaque page à la largeur de son panneau (la moitié de la place), puis agrandie.
  // Des références stables : le panneau de l'ancienne version est aussi mesuré.
  const refsPanneaux = useMemo<Record<Version, (element: HTMLDivElement | null) => void>>(
    () => ({
      avant: (element) => {
        panneaux.current.avant = element;
        mesurer(element);
      },
      apres: (element) => {
        panneaux.current.apres = element;
      },
    }),
    [mesurer],
  );
  // Un pixel de moins : pas de barre de défilement pour un arrondi.
  const largeurPage = Math.max(120, Math.floor((largeurPanneau - 2 * MARGE - 1) * ZOOMS[zoom]));
  const format = (version: Version, page: number | null) => (page === null || !comparaison ? null : (version === "avant" ? comparaison.formatsAvant : comparaison.formatsApres)[page]);
  const hauteurDe = (f: FormatPage | null | undefined) => (f ? Math.round((f.hauteur * largeurPage) / Math.max(1, f.largeur)) : 0);
  const hauteurRangee = Math.max(hauteurDe(format("avant", enRegard?.avant ?? null)), hauteurDe(format("apres", enRegard?.apres ?? null)), 200);
  const entetes = comparaison ? comparaison.entetesAvant + comparaison.entetesApres : 0;

  return (
    <Stack gap="md">
      <Group align="flex-end" gap="sm" wrap="nowrap" data-versions>
        {VERSIONS.map((version, i) => {
          const chemin = fichiers[version];
          const pages = comparaison && faite?.[version] === chemin ? (version === "avant" ? comparaison.formatsAvant : comparaison.formatsApres).length : null;
          return (
            <Fragment key={version}>
              {i === 1 && (
                <Tooltip label={t.inverser}>
                  <ActionIcon
                    variant="light"
                    size="lg"
                    radius="xl"
                    mb={avant && apres ? 14 : 60}
                    aria-label={t.inverser}
                    disabled={!avant && !apres}
                    onClick={() => setFichiers({ avant: apres, apres: avant })}
                    data-inverser
                  >
                    <IconArrowsLeftRight size={18} />
                  </ActionIcon>
                </Tooltip>
              )}
              <Stack gap={6} style={{ flex: 1, minWidth: 0 }} data-version={version}>
                <Text fw={650} size="sm">
                  {t.versions[version]}
                </Text>
                <ZoneFichier
                  fichier={chemin ? { nom: nomDe(chemin), details: pages === null ? undefined : t.nombrePages(pages) } : null}
                  invite={t.invites[version]}
                  bouton={t.choisir[version]}
                  changer={t.autre}
                  onChoisir={() => void choisir(version)}
                />
              </Stack>
            </Fragment>
          );
        })}
      </Group>

      {avant !== null && avant === apres && (
        <Alert color="orange" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-meme-fichier>
          <Text size="sm">{t.memeFichier}</Text>
        </Alert>
      )}

      {lecture && (
        <Group gap="xs" data-comparaison-en-cours>
          <Loader size="sm" />
          <Text size="sm">{t.lecture}</Text>
        </Group>
      )}

      {comparaison && faite && (
        <>
          {sansTexte.length > 0 && (
            <Alert color="yellow" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-pages-sans-texte>
              <Stack gap={6}>
                {sansTexte.map(({ version, pages }) => (
                  <Text key={version} size="sm">
                    {t.sansTexte(nomDe(faite[version]), ecrirePlages(pages), pages.length === (version === "avant" ? comparaison.formatsAvant : comparaison.formatsApres).length)}
                  </Text>
                ))}
                <Text size="xs" c="dimmed">
                  {t.sansTexteAide}
                </Text>
                {reconnaissance.enCours ? (
                  <div>
                    <Text size="sm" c="dimmed" mb={4}>
                      {reconnaissance.avancement ? t.reconnaissance(reconnaissance.avancement[0], reconnaissance.avancement[1]) : textes.lecteur.numerise.demarrage}
                    </Text>
                    <Progress value={reconnaissance.avancement ? (100 * reconnaissance.avancement[0]) / Math.max(1, reconnaissance.avancement[1]) : 0} animated={!reconnaissance.avancement} />
                  </div>
                ) : (
                  <Group>
                    <Button size="xs" radius="xl" leftSection={<IconTextScan2 size={15} />} onClick={() => void reconnaitre()} data-reconnaitre-texte>
                      {t.reconnaitre}
                    </Button>
                  </Group>
                )}
              </Stack>
            </Alert>
          )}
          {peuEnCommun(comparaison) && (
            <Alert color="orange" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-peu-en-commun>
              <Text size="sm">{t.peuEnCommun}</Text>
            </Alert>
          )}
          {comparaison.enPlus > 0 && (
            <Alert color="orange" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-en-plus>
              <Text size="sm">{t.enPlus(comparaison.enPlus)}</Text>
            </Alert>
          )}

          <Grid gap="md" align="stretch">
            <Grid.Col span={{ base: 12, lg: 4 }}>
              <Paper withBorder p={0} h={HAUTEUR} style={{ display: "flex", flexDirection: "column", overflow: "hidden" }} data-resume-comparaison>
                <Stack gap={8} p="sm" style={{ borderBottom: "1px solid var(--automat-verre-bord)" }}>
                  <Group justify="space-between" gap="xs" wrap="nowrap">
                    <Title order={4} data-nombre-differences={differences.length + comparaison.enPlus}>
                      {differences.length === 0 ? t.aucune : t.nombre(differences.length + comparaison.enPlus)}
                    </Title>
                    {differences.length > 0 && (
                      <Group gap={2} wrap="nowrap">
                        <Text size="xs" c="dimmed" mr={4} data-position>
                          {position === -1 ? "" : t.position(position + 1, visibles.length)}
                        </Text>
                        <Tooltip label={t.precedente}>
                          <ActionIcon variant="subtle" color="gray" aria-label={t.precedente} disabled={visibles.length === 0 || position === 0} onClick={() => voisine(-1)} data-difference-precedente>
                            <IconChevronUp size={18} />
                          </ActionIcon>
                        </Tooltip>
                        <Tooltip label={t.suivante}>
                          <ActionIcon variant="subtle" color="gray" aria-label={t.suivante} disabled={visibles.length === 0 || position === visibles.length - 1} onClick={() => voisine(1)} data-difference-suivante>
                            <IconChevronDown size={18} />
                          </ActionIcon>
                        </Tooltip>
                      </Group>
                    )}
                  </Group>
                  {differences.length > 0 ? (
                    <Group gap={6} data-sortes>
                      {SORTES.filter((sorte) => comptes[sorte] > 0).map((sorte) => (
                        <Button
                          key={sorte}
                          size="compact-xs"
                          radius="xl"
                          color={COULEURS[sorte]}
                          variant={montrees.has(sorte) ? "light" : "default"}
                          onClick={() => basculer(sorte)}
                          aria-pressed={montrees.has(sorte)}
                          title={t.filtre}
                          data-sorte={sorte}
                        >
                          <span style={{ textDecoration: montrees.has(sorte) ? undefined : "line-through" }}>
                            {t.sortes[sorte].nom} · {comptes[sorte]}
                          </span>
                        </Button>
                      ))}
                    </Group>
                  ) : (
                    <Text size="sm" c="dimmed">
                      {t.aucuneAide}
                    </Text>
                  )}
                </Stack>
                <ScrollArea style={{ flex: 1 }} viewportRef={liste} type="auto" scrollbarSize={8} data-liste-differences>
                  <Stack gap={2} p={6}>
                    {visibles.map((i) => (
                      <LigneDifference key={i} difference={differences[i]} rang={i} actuelle={i === rang} onClick={() => montrer(i)} />
                    ))}
                  </Stack>
                </ScrollArea>
                <Stack gap={8} p="sm" style={{ borderTop: "1px solid var(--automat-verre-bord)" }}>
                  <Checkbox
                    size="xs"
                    label={entetes > 0 && ignorerEntetes ? `${t.ignorerEntetes} (${t.entetesIgnores(entetes)})` : t.ignorerEntetes}
                    title={t.ignorerEntetesAide}
                    checked={ignorerEntetes}
                    onChange={(e) => setIgnorerEntetes(e.currentTarget.checked)}
                    data-ignorer-entetes
                  />
                  {differences.length > 0 && (
                    <Button leftSection={<IconHighlight size={18} />} loading={enCours} onClick={() => void creer()} data-creer-annotee>
                      {t.creer}
                    </Button>
                  )}
                </Stack>
              </Paper>
            </Grid.Col>
            <Grid.Col span={{ base: 12, lg: 8 }}>
              <Paper withBorder p={0} h={HAUTEUR} style={{ display: "flex", flexDirection: "column", overflow: "hidden" }} data-pages-en-regard>
                <Group justify="space-between" gap="xs" px="xs" py={6} wrap="nowrap" style={{ borderBottom: "1px solid var(--automat-verre-bord)" }}>
                  <Tooltip label={t.rangeePrecedente}>
                    <ActionIcon variant="subtle" color="gray" aria-label={t.rangeePrecedente} disabled={rangee <= 0} onClick={() => setRangee((n) => Math.max(0, n - 1))} data-rangee-precedente data-rangee={rangee + 1}>
                      <IconChevronLeft size={18} />
                    </ActionIcon>
                  </Tooltip>
                  <Group gap={ECART} wrap="nowrap" style={{ flex: 1, minWidth: 0 }}>
                    {VERSIONS.map((version) => {
                      const page = enRegard?.[version] ?? null;
                      return (
                        <Text key={version} size="sm" fw={600} ta="center" truncate style={{ flex: 1, minWidth: 0 }} data-titre-page={version}>
                          {page === null ? t.versions[version] : t.pageDe(t.versions[version], page + 1)}
                        </Text>
                      );
                    })}
                  </Group>
                  <Tooltip label={t.rangeeSuivante}>
                    <ActionIcon
                      variant="subtle"
                      color="gray"
                      aria-label={t.rangeeSuivante}
                      disabled={rangee >= rangees.length - 1}
                      onClick={() => setRangee((n) => Math.min(rangees.length - 1, n + 1))}
                      data-rangee-suivante
                    >
                      <IconChevronRight size={18} />
                    </ActionIcon>
                  </Tooltip>
                  <Group gap={0} wrap="nowrap" style={{ flexShrink: 0 }}>
                    <Tooltip label={t.reduire}>
                      <ActionIcon variant="subtle" color="gray" aria-label={t.reduire} disabled={zoom === 0} onClick={() => setZoom((n) => Math.max(0, n - 1))} data-reduire>
                        <IconZoomOut size={18} />
                      </ActionIcon>
                    </Tooltip>
                    <Text size="xs" c="dimmed" w={40} ta="center" data-zoom={ZOOMS[zoom]}>
                      {t.zoom(ZOOMS[zoom])}
                    </Text>
                    <Tooltip label={t.agrandir}>
                      <ActionIcon variant="subtle" color="gray" aria-label={t.agrandir} disabled={zoom === ZOOMS.length - 1} onClick={() => setZoom((n) => Math.min(ZOOMS.length - 1, n + 1))} data-agrandir>
                        <IconZoomIn size={18} />
                      </ActionIcon>
                    </Tooltip>
                  </Group>
                </Group>
                <Group gap={ECART} wrap="nowrap" align="stretch" style={{ flex: 1, minHeight: 0 }} px={ECART / 2}>
                  {VERSIONS.map((version) => {
                    const page = enRegard?.[version] ?? null;
                    const f = format(version, page);
                    return (
                      <ScrollArea key={version} style={{ flex: 1, minWidth: 0, height: "100%" }} viewportRef={refsPanneaux[version]} type="auto" scrollbarSize={8} data-panneau={version}>
                        <Box p={MARGE} style={{ width: "max-content", margin: "0 auto" }}>
                          {largeurPanneau > 0 &&
                            (page === null || !f ? (
                              <SansPage version={version} largeur={largeurPage} hauteur={hauteurRangee} />
                            ) : (
                              <PageComparee
                                chemin={faite[version]}
                                page={page}
                                format={f}
                                largeur={largeurPage}
                                version={version}
                                marques={marquesDeLaPage(differences, version, page, montrees)}
                                actuelle={rang}
                                onMarque={(i) => setRang(i)}
                              />
                            ))}
                        </Box>
                      </ScrollArea>
                    );
                  })}
                </Group>
              </Paper>
            </Grid.Col>
          </Grid>
          <Resultat cree={cree} onFermer={() => setCree(null)} />
        </>
      )}
    </Stack>
  );
}
