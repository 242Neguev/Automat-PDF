import { useEffect, useMemo, useRef, useState, type FormEvent, type PointerEvent } from "react";
import { ActionIcon, Alert, Badge, Box, Button, Checkbox, CloseButton, Group, Loader, Paper, Progress, ScrollArea, SegmentedControl, Stack, Text, TextInput, Title, Tooltip } from "@mantine/core";
import { IconAlertTriangle, IconChevronLeft, IconChevronRight, IconEraser, IconEyeOff, IconSearch, IconX } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { caviarderPdf, motsPage, pagesPdf, type FormatPage, type Zone } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { MOTIFS, sourceMotif, sourceTerme, termesSaisis, trouver, uniques, type Motif, type MotPlace, type Trouve } from "../../donnees/masquage";
import { ecrirePlages } from "../../donnees/plages";
import { normaliser } from "../../donnees/recherche-texte";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { imagePage } from "../commun/vignettes";
import { ZoneFichier } from "../commun/ZoneFichier";

const t = textes.caviardage;
const r = t.recherche;
const LARGEUR = 560;
/** Pages lues à la fois pour la recherche. */
const EN_PARALLELE = 3;
const borner = (valeur: number) => Math.min(1, Math.max(0, valeur));

interface PropsPage {
  chemin: string;
  page: number;
  zones: Zone[];
  onZones: (zones: Zone[]) => void;
  /** Les passages trouvés sur la page : un clic sur l'un d'eux le laisse visible. */
  trouves: Trouve[];
  onEcarter: (cle: string) => void;
}

/** La page, ses zones noires (tracées, ou posées sur les passages trouvés), et le rectangle en cours de tracé. */
function PageZones({ chemin, page, zones, onZones, trouves, onEcarter }: PropsPage) {
  const cadre = useRef<HTMLDivElement>(null);
  const depart = useRef<{ x: number; y: number } | null>(null);
  const [fond, setFond] = useState<string | null>(null);
  const [hauteur, setHauteur] = useState<number | null>(null);
  const [trace, setTrace] = useState<Zone | null>(null);

  useEffect(() => {
    let actuel = true;
    setFond(null);
    imagePage(chemin, page, LARGEUR * 2).then((adresse) => actuel && setFond(adresse), signalerErreur);
    return () => {
      actuel = false;
    };
  }, [chemin, page]);

  const position = (evenement: PointerEvent) => {
    const rect = cadre.current!.getBoundingClientRect();
    return { x: borner((evenement.clientX - rect.left) / rect.width), y: borner((evenement.clientY - rect.top) / rect.height) };
  };

  function debut(evenement: PointerEvent) {
    if (!hauteur) return;
    evenement.currentTarget.setPointerCapture(evenement.pointerId);
    depart.current = position(evenement);
    setTrace({ ...depart.current, largeur: 0, hauteur: 0 });
  }

  function mouvement(evenement: PointerEvent) {
    if (!depart.current) return;
    const ici = position(evenement);
    setTrace({
      x: Math.min(depart.current.x, ici.x),
      y: Math.min(depart.current.y, ici.y),
      largeur: Math.abs(ici.x - depart.current.x),
      hauteur: Math.abs(ici.y - depart.current.y),
    });
  }

  function fin() {
    // Un simple clic (rectangle minuscule) n'ajoute rien.
    if (trace && trace.largeur > 0.005 && trace.hauteur > 0.003) onZones([...zones, trace]);
    depart.current = null;
    setTrace(null);
  }

  const style = (zone: Zone) => ({ left: zone.x * LARGEUR, top: zone.y * (hauteur ?? 0), width: zone.largeur * LARGEUR, height: zone.hauteur * (hauteur ?? 0) });

  return (
    <Box
      ref={cadre}
      pos="relative"
      w={LARGEUR}
      h={hauteur ?? LARGEUR * 1.414}
      onPointerDown={debut}
      onPointerMove={mouvement}
      onPointerUp={fin}
      data-page-caviardage
      style={{ boxShadow: "var(--automat-ombre-page)", background: "white", cursor: "crosshair", touchAction: "none", userSelect: "none", flexShrink: 0 }}
    >
      {fond ? (
        <img src={fond} width={LARGEUR} alt="" draggable={false} onLoad={(e) => setHauteur((LARGEUR * e.currentTarget.naturalHeight) / e.currentTarget.naturalWidth)} style={{ display: "block" }} />
      ) : (
        <Loader size="sm" color="gray" pos="absolute" top="45%" left="47%" />
      )}
      {hauteur &&
        trouves.flatMap((trouve) =>
          trouve.zones.map((zone, i) => (
            <Tooltip key={`${trouve.cle}-${i}`} label={r.cache(trouve.texte)} withArrow openDelay={150} multiline maw={320}>
              <Box
                data-zone-trouvee
                pos="absolute"
                style={{ ...style(zone), background: "rgba(0, 0, 0, 0.82)", outline: "1.5px solid var(--mantine-color-orange-5)", cursor: "pointer" }}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={() => onEcarter(trouve.cle)}
              />
            </Tooltip>
          )),
        )}
      {hauteur &&
        zones.map((zone, i) => (
          <Box key={i} data-zone pos="absolute" style={{ ...style(zone), background: "rgba(0, 0, 0, 0.82)" }}>
            <Tooltip label={t.retirer} withArrow>
              <ActionIcon
                size="xs"
                color="red"
                variant="filled"
                aria-label={t.retirer}
                pos="absolute"
                top={-8}
                right={-8}
                onPointerDown={(e) => e.stopPropagation()}
                onClick={() => onZones(zones.filter((_, autre) => autre !== i))}
              >
                <IconX size={12} />
              </ActionIcon>
            </Tooltip>
          </Box>
        ))}
      {trace && <Box pos="absolute" style={{ ...style(trace), outline: "1.5px dashed var(--mantine-color-red-6)", background: "rgba(0, 0, 0, 0.35)" }} />}
    </Box>
  );
}

/** Caviarder : des zones noircies, et ce qui est dessous vraiment supprimé du fichier. */
export default function Caviarder() {
  const [source, setSource] = useState<{ chemin: string; nom: string; formats: FormatPage[] } | null>(null);
  const [page, setPage] = useState(0);
  const [zones, setZones] = useState<Map<number, Zone[]>>(new Map());
  const [mode, setMode] = useState<"texte" | "image">("texte");
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  // Rechercher et masquer : ce que l'on cherche reste d'un PDF à l'autre (le même nom dans plusieurs
  // documents) ; les mots des pages sont lus une fois par document, à la première recherche.
  const [termes, setTermes] = useState<string[]>([]);
  const [saisie, setSaisie] = useState("");
  const [motifs, setMotifs] = useState<Motif[]>([]);
  const [entiers, setEntiers] = useState(false);
  const [mots, setMots] = useState<MotPlace[][] | null>(null);
  const [lecture, setLecture] = useState<{ faites: number; total: number } | null>(null);
  const [ecartes, setEcartes] = useState<Set<string>>(new Set());
  /** Numéro du document ouvert : la lecture d'un document qu'on a quitté est oubliée. */
  const ouvert = useRef(0);

  const pages = source?.formats.length ?? 0;
  const cherche = termes.length > 0 || motifs.length > 0;
  const trouves = useMemo(
    () => (source && mots && cherche ? trouver(mots.map((liste, numero) => ({ mots: liste, format: source.formats[numero] })), { termes, motifs, entiers }) : []),
    [source, mots, cherche, termes, motifs, entiers],
  );
  // Gardés : pas laissés visibles ; chaque recherche compte les siens. Masqués : chacun une fois.
  const gardes = useMemo(() => trouves.filter((trouve) => !ecartes.has(trouve.cle)), [trouves, ecartes]);
  const masques = useMemo(() => uniques(gardes), [gardes]);
  const trouvesPage = masques.filter((trouve) => trouve.page === page);
  const pagesTrouvees = [...new Set(masques.map((trouve) => trouve.page))].sort((a, b) => a - b);
  const ecartesVus = uniques(trouves).length - masques.length;
  const sansTexte = mots ? mots.flatMap((liste, numero) => (liste.length === 0 ? [numero] : [])) : [];
  // Aucune page n'a de texte (un scan) : l'avertissement passe en tête, c'est l'essentiel.
  const aucunTexte = sansTexte.length > 0 && sansTexte.length === pages;
  const avertissement = (
    <Alert color="yellow" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-pages-sans-texte>
      <Text size="xs">{r.sansTexte(ecrirePlages(sansTexte), aucunTexte)}</Text>
    </Alert>
  );
  const nombre = (cle: string) => gardes.filter((trouve) => trouve.source === cle).length;

  const zonesPage = zones.get(page) ?? [];
  const surLaPage = zonesPage.length + trouvesPage.reduce((somme, trouve) => somme + trouve.zones.length, 0);
  const total = [...zones.values()].reduce((somme, liste) => somme + liste.length, 0) + masques.reduce((somme, trouve) => somme + trouve.zones.length, 0);

  async function choisir() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin === "string") await ouvrir(chemin);
  }

  async function ouvrir(chemin: string) {
    try {
      const formats = await pagesPdf(chemin);
      const numero = ++ouvert.current;
      setSource({ chemin, nom: nomDe(chemin), formats });
      setPage(0);
      setZones(new Map());
      setCree(null);
      setMots(null);
      setLecture(null);
      setEcartes(new Set());
      if (cherche) void lireLesMots(chemin, formats.length, numero);
    } catch (e) {
      signalerErreur(e);
    }
  }
  useFichiersRecus("caviarder", (fichiers) => void ouvrir(fichiers[0]));

  /** Lit les mots de toutes les pages ; une page illisible compte comme une page sans texte. */
  async function lireLesMots(chemin: string, nombrePages: number, numero: number) {
    setLecture({ faites: 0, total: nombrePages });
    const lus: MotPlace[][] = Array.from({ length: nombrePages }, () => []);
    let suivante = 0;
    let faites = 0;
    const lire = async () => {
      while (suivante < nombrePages && numero === ouvert.current) {
        const numeroPage = suivante++;
        lus[numeroPage] = await motsPage(chemin, numeroPage).catch(() => []);
        faites++;
        if (numero === ouvert.current) setLecture({ faites, total: nombrePages });
      }
    };
    await Promise.all(Array.from({ length: Math.min(EN_PARALLELE, nombrePages) }, lire));
    if (numero !== ouvert.current) return;
    setMots(lus);
    setLecture(null);
  }

  /** Une première recherche sur ce document : ses mots sont lus. */
  function preparer() {
    if (source && !mots && !lecture) void lireLesMots(source.chemin, pages, ouvert.current);
  }

  function ajouterTerme(evenement: FormEvent) {
    evenement.preventDefault();
    const saisis = termesSaisis(saisie);
    if (saisis.length === 0) return;
    // Chaque terme une fois, même saisi deux fois ou déjà cherché.
    const connus = new Set(termes.map(normaliser));
    const nouveaux = saisis.filter((terme) => !connus.has(normaliser(terme)) && connus.add(normaliser(terme)));
    setTermes([...termes, ...nouveaux]);
    setSaisie("");
    preparer();
  }

  /** Oublie les passages laissés visibles qu'avait trouvés `cle` : chercher de nouveau les masque tous. */
  function oublierEcartes(cle: string) {
    const siens = new Set(trouves.filter((trouve) => trouve.source === cle).map((trouve) => trouve.cle));
    setEcartes((actuels) => new Set([...actuels].filter((ecarte) => !siens.has(ecarte))));
  }

  function retirerTerme(terme: string) {
    setTermes(termes.filter((autre) => autre !== terme));
    oublierEcartes(sourceTerme(terme));
  }

  function basculerMotif(motif: Motif, choisi: boolean) {
    setMotifs(choisi ? MOTIFS.filter((autre) => autre === motif || motifs.includes(autre)) : motifs.filter((autre) => autre !== motif));
    if (choisi) preparer();
    else oublierEcartes(sourceMotif(motif));
  }

  const ecarter = (cle: string) => setEcartes((actuels) => new Set(actuels).add(cle));

  const changerZones = (liste: Zone[]) =>
    setZones((actuelles) => {
      const nouvelles = new Map(actuelles);
      if (liste.length > 0) nouvelles.set(page, liste);
      else nouvelles.delete(page);
      return nouvelles;
    });

  function viderPage() {
    changerZones([]);
    setEcartes((actuels) => new Set([...actuels, ...trouvesPage.map((trouve) => trouve.cle)]));
  }

  async function creer() {
    if (!source || total === 0) return;
    const sortie = await save({ defaultPath: aCote(source.chemin, t.nomFichier(source.nom.replace(/\.pdf$/i, ""))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      const numeros = [...new Set([...zones.keys(), ...pagesTrouvees])].sort((a, b) => a - b);
      const choix = numeros.map((numero) => ({
        page: numero,
        zones: zones.get(numero) ?? [],
        mots: masques.filter((trouve) => trouve.page === numero).flatMap((trouve) => trouve.zones),
      }));
      const { pagesEnImage } = await caviarderPdf(source.chemin, choix, mode, sortie);
      const enImage = mode === "texte" && pagesEnImage.length > 0;
      setCree({ titre: t.cree, chemin: sortie, details: enImage ? [t.pagesEnImage(pagesEnImage)] : undefined, attention: enImage });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Stack gap="md">
      <Box maw={720}>
        <ZoneFichier
          fichier={source ? { nom: source.nom, details: textes.pdf.pages(pages) } : null}
          invite={textes.depot.pdf}
          bouton={t.choisir}
          changer={t.autre}
          onChoisir={() => void choisir()}
        />
      </Box>

      {source && (
        // Fenêtre étroite (portable) : la page passe sous les réglages au lieu de déborder.
        <Group align="flex-start" gap="lg">
          <Stack gap="md" maw={400} style={{ flex: "1 1 300px" }}>
            <Paper withBorder p="md" data-rechercher-masquer>
              <Stack gap="xs">
                <Group gap={8} wrap="nowrap">
                  <IconSearch size={18} stroke={1.8} />
                  <Title order={5}>{r.titre}</Title>
                </Group>
                <Text size="sm" c="dimmed">
                  {r.aide}
                </Text>
                {aucunTexte && avertissement}
                <form onSubmit={ajouterTerme}>
                  <Group gap="xs" wrap="nowrap" align="flex-end">
                    <TextInput
                      style={{ flex: 1 }}
                      label={r.terme}
                      description={r.plusieurs}
                      placeholder={r.exemple}
                      value={saisie}
                      onChange={(e) => setSaisie(e.currentTarget.value)}
                      data-terme-a-masquer
                    />
                    <Button type="submit" variant="light" disabled={termesSaisis(saisie).length === 0} data-chercher-terme>
                      {r.chercher}
                    </Button>
                  </Group>
                </form>
                {termes.length > 0 && (
                  <Group gap={6}>
                    {termes.map((terme) => (
                      <Badge
                        key={terme}
                        variant="light"
                        size="lg"
                        pr={3}
                        style={{ textTransform: "none" }}
                        data-terme={terme}
                        rightSection={<CloseButton size="xs" variant="transparent" aria-label={r.retirerTerme(terme)} onClick={() => retirerTerme(terme)} />}
                      >
                        {mots ? r.compte(terme, nombre(sourceTerme(terme))) : terme}
                      </Badge>
                    ))}
                  </Group>
                )}
                <Checkbox size="xs" label={r.entiers} description={r.entiersAide} checked={entiers} onChange={(e) => setEntiers(e.currentTarget.checked)} />
                <Text size="sm" fw={600} mt={4}>
                  {r.motifs}
                </Text>
                {MOTIFS.map((motif) => (
                  <Checkbox
                    key={motif}
                    label={mots && motifs.includes(motif) ? r.compte(r.noms[motif], nombre(sourceMotif(motif))) : r.noms[motif]}
                    checked={motifs.includes(motif)}
                    onChange={(e) => basculerMotif(motif, e.currentTarget.checked)}
                    data-motif={motif}
                  />
                ))}
                {lecture && (
                  <Stack gap={4}>
                    <Text size="sm">{r.lecture(lecture.faites, lecture.total)}</Text>
                    <Progress value={(100 * lecture.faites) / Math.max(1, lecture.total)} size="sm" />
                  </Stack>
                )}
                {mots && cherche && (
                  <Stack gap={6} data-resultat-recherche>
                    <Text size="sm" fw={600}>
                      {r.trouves(masques.length)}
                    </Text>
                    {pagesTrouvees.length > 0 && (
                      <Group gap={4}>
                        {pagesTrouvees.map((numero) => (
                          <Button key={numero} size="compact-xs" variant={numero === page ? "filled" : "light"} aria-label={r.allerPage(numero + 1)} onClick={() => setPage(numero)}>
                            {numero + 1}
                          </Button>
                        ))}
                      </Group>
                    )}
                    {trouvesPage.length > 0 && (
                      <Stack gap={2}>
                        <Text size="xs" c="dimmed">
                          {r.surCettePage}
                        </Text>
                        <ScrollArea.Autosize mah={150} type="auto" offsetScrollbars>
                          <Stack gap={0}>
                            {trouvesPage.map((trouve) => (
                              <Group key={trouve.cle} gap={4} wrap="nowrap">
                                <CloseButton size="sm" aria-label={r.ecarter} onClick={() => ecarter(trouve.cle)} />
                                <Text size="xs" truncate="end" title={trouve.texte} style={{ flex: 1, minWidth: 0 }}>
                                  {trouve.texte}
                                </Text>
                              </Group>
                            ))}
                          </Stack>
                        </ScrollArea.Autosize>
                      </Stack>
                    )}
                    {ecartesVus > 0 && (
                      <Button size="compact-xs" variant="subtle" color="gray" w="fit-content" onClick={() => setEcartes(new Set())}>
                        {r.remettre(ecartesVus)}
                      </Button>
                    )}
                  </Stack>
                )}
                {sansTexte.length > 0 && !aucunTexte && avertissement}
              </Stack>
            </Paper>
            <Paper withBorder p="md">
              <Stack gap="xs">
                <Text size="sm">{t.aide}</Text>
                <Badge variant="light" size="lg" style={{ textTransform: "none" }}>
                  {t.zones(surLaPage, total)}
                </Badge>
                <Button variant="subtle" color="gray" size="xs" leftSection={<IconEraser size={16} />} disabled={surLaPage === 0} onClick={viderPage} w="fit-content">
                  {t.viderPage}
                </Button>
              </Stack>
            </Paper>
            <Paper withBorder p="md">
              <Stack gap="xs">
                <Title order={5}>{t.mode}</Title>
                <SegmentedControl
                  orientation="vertical"
                  fullWidth
                  value={mode}
                  onChange={(v) => setMode(v as typeof mode)}
                  data={(["texte", "image"] as const).map((value) => ({ value, label: t.modes[value] }))}
                />
                <Text size="sm" c="dimmed">
                  {t.modesAide[mode]}
                </Text>
                <Text size="sm" c="dimmed">
                  {t.garanties}
                </Text>
              </Stack>
            </Paper>
            <BarreAction>
              <Action icone={IconEyeOff} couleur="dark" enCours={enCours} raison={total === 0 ? t.raison : null} onClick={() => void creer()}>
                {t.creer}
              </Action>
            </BarreAction>
            <Resultat cree={cree} onFermer={() => setCree(null)} />
          </Stack>

          <Stack gap="xs" align="center">
            <Group gap={4}>
              <Tooltip label={t.precedente}>
                <ActionIcon variant="default" aria-label={t.precedente} disabled={page === 0} onClick={() => setPage((p) => p - 1)}>
                  <IconChevronLeft size={16} />
                </ActionIcon>
              </Tooltip>
              <Text size="sm" w={110} ta="center">
                {t.page(page + 1, pages)}
              </Text>
              <Tooltip label={t.suivante}>
                <ActionIcon variant="default" aria-label={t.suivante} disabled={page >= pages - 1} onClick={() => setPage((p) => p + 1)}>
                  <IconChevronRight size={16} />
                </ActionIcon>
              </Tooltip>
            </Group>
            <PageZones chemin={source.chemin} page={page} zones={zonesPage} onZones={changerZones} trouves={trouvesPage} onEcarter={ecarter} />
          </Stack>
        </Group>
      )}
    </Stack>
  );
}
