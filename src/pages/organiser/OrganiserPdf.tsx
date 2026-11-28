import { useRef, useState, type KeyboardEvent, type MouseEvent } from "react";
import { Badge, Box, Button, Group, Paper, SegmentedControl, Stack, Text, Tooltip } from "@mantine/core";
import {
  IconArrowBackUp,
  IconClearAll,
  IconDeviceFloppy,
  IconFile,
  IconFileExport,
  IconFilePlus,
  IconMaximize,
  IconReplace,
  IconRotate,
  IconRotateClockwise,
  IconSelectAll,
  IconTrash,
} from "@tabler/icons-react";
import { closestCenter, DndContext, DragOverlay, KeyboardSensor, PointerSensor, useSensor, useSensors, type DragEndEvent, type DragStartEvent } from "@dnd-kit/core";
import { rectSortingStrategy, SortableContext, sortableKeyboardCoordinates } from "@dnd-kit/sortable";
import { open, save } from "@tauri-apps/plugin-dialog";
import { enregistrerPages, pagesPdf } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { nomExtrait } from "../../donnees/plages";
import { textes } from "../../textes";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import Vignette, { VignetteBlanche } from "../commun/Vignette";
import { oublier } from "../commun/vignettes";
import { ZoneDepot } from "../commun/ZoneFichier";
import ApercuPage from "./ApercuPage";
import CartePage from "./CartePage";
import { deplacer, insererBlanche, pivoter, plage, remplacer, type PageTravail } from "./pages";
import RemplacerPages, { type Remplacement } from "./RemplacerPages";
import "./organiser.css";

const t = textes.organisation;
const TAILLES = { petite: 110, moyenne: 160, grande: 230 } as const;
type Taille = keyof typeof TAILLES;
/** Une couleur par PDF ajouté, pour reconnaître d'où vient chaque page. */
const COULEURS = ["eau", "orange", "grape", "indigo", "pink", "lime", "cyan", "red"];
const RETOURS_MAX = 50;

interface Source {
  chemin: string;
  nom: string;
}

/**
 * Organiser : les pages d'un ou de plusieurs PDF, à remettre dans l'ordre, pivoter, retirer,
 * remplacer, extraire ; des pages blanches à ajouter.
 */
export default function OrganiserPdf() {
  const [sources, setSources] = useState<Source[]>([]);
  const [pages, setPages] = useState<PageTravail[]>([]);
  const [selection, setSelection] = useState<Set<string>>(new Set());
  const [ancre, setAncre] = useState<string | null>(null);
  const [retours, setRetours] = useState<PageTravail[][]>([]);
  const [taille, setTaille] = useState<Taille>("moyenne");
  const [tirees, setTirees] = useState<{ actif: string; groupe: string[] } | null>(null);
  const [apercu, setApercu] = useState<number | null>(null);
  const [remplacement, setRemplacement] = useState<Remplacement | null>(null);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const compteur = useRef(0);
  const cote = TAILLES[taille];
  const largeur = Math.round(cote * Math.min(2, window.devicePixelRatio || 1));
  const capteurs = useSensors(
    // Un clic sélectionne ; il faut tirer de quelques pixels pour déplacer.
    useSensor(PointerSensor, { activationConstraint: { distance: 6 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const choisies = pages.filter((page) => selection.has(page.id));

  /** Nouvel état des pages, que « Annuler » sait défaire. */
  function modifier(nouvelles: PageTravail[]) {
    if (nouvelles === pages) return;
    setRetours((precedents) => [...precedents.slice(-(RETOURS_MAX - 1)), pages]);
    setPages(nouvelles);
  }

  function annuler() {
    const precedent = retours[retours.length - 1];
    if (!precedent) return;
    setRetours(retours.slice(0, -1));
    setPages(precedent);
    // La sélection ne garde que les pages encore là (une page blanche ajoutée, puis retirée par « Annuler »).
    const restantes = new Set(precedent.map((page) => page.id));
    setSelection((choix) => new Set([...choix].filter((id) => restantes.has(id))));
  }

  async function ajouter() {
    const choisis = await open({ multiple: true, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (choisis) await ajouterChemins(Array.isArray(choisis) ? choisis : [choisis]);
  }

  async function ajouterChemins(chemins: string[]) {
    const nouvellesSources = [...sources];
    const nouvelles: PageTravail[] = [];
    for (const chemin of chemins) {
      try {
        const formats = await pagesPdf(chemin);
        let source = nouvellesSources.findIndex((s) => s.chemin === chemin);
        if (source < 0) source = nouvellesSources.push({ chemin, nom: nomDe(chemin) }) - 1;
        formats.forEach((format, page) => nouvelles.push({ id: `p${++compteur.current}`, source, page, rotation: 0, format }));
      } catch (e) {
        signalerErreur(e);
      }
    }
    setSources(nouvellesSources);
    if (nouvelles.length > 0) modifier([...pages, ...nouvelles]);
  }

  useFichiersRecus("organiser", (fichiers) => void ajouterChemins(fichiers));

  function cliquer(id: string, evenement: MouseEvent) {
    if (evenement.shiftKey && ancre) {
      setSelection(new Set(plage(pages, ancre, id)));
      return;
    }
    if (evenement.ctrlKey || evenement.metaKey) {
      const nouvelle = new Set(selection);
      if (nouvelle.has(id)) nouvelle.delete(id);
      else nouvelle.add(id);
      setSelection(nouvelle);
    } else {
      setSelection(new Set([id]));
    }
    setAncre(id);
  }

  const supprimer = (ids: Set<string>) => {
    modifier(pages.filter((page) => !ids.has(page.id)));
    setSelection(new Set());
  };

  /** Une page blanche après la sélection (à la fin, sans sélection) ; elle devient la sélection. */
  function ajouterBlanche() {
    const id = `p${++compteur.current}`;
    modifier(insererBlanche(pages, selection, id));
    setSelection(new Set([id]));
    setAncre(id);
  }

  /** Le PDF d'où viendront les pages qui remplacent la sélection : ses pages se choisissent ensuite. */
  async function choisirRemplacement() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin !== "string") return;
    try {
      setRemplacement({ chemin, nom: nomDe(chemin), formats: await pagesPdf(chemin) });
    } catch (e) {
      signalerErreur(e);
    }
  }

  /** Les pages choisies (à partir de 0) du PDF de remplacement prennent la place de la sélection. */
  function remplacerPar(choisiesDuPdf: number[]) {
    if (!remplacement || choisiesDuPdf.length === 0) return;
    const nouvellesSources = [...sources];
    let source = nouvellesSources.findIndex((s) => s.chemin === remplacement.chemin);
    if (source < 0) source = nouvellesSources.push({ chemin: remplacement.chemin, nom: remplacement.nom }) - 1;
    const nouvelles = choisiesDuPdf.map((page): PageTravail => ({ id: `p${++compteur.current}`, source, page, rotation: 0, format: remplacement.formats[page] }));
    setSources(nouvellesSources);
    modifier(remplacer(pages, selection, nouvelles));
    setSelection(new Set(nouvelles.map((page) => page.id)));
    setAncre(nouvelles[0].id);
    setRemplacement(null);
  }

  function debutDeplacement({ active }: DragStartEvent) {
    const id = String(active.id);
    if (!selection.has(id)) {
      setSelection(new Set([id]));
      setAncre(id);
    }
    const groupe = selection.has(id) ? pages.filter((page) => selection.has(page.id)).map((page) => page.id) : [id];
    setTirees({ actif: id, groupe });
  }

  function finDeplacement({ active, over }: DragEndEvent) {
    if (over && tirees) modifier(deplacer(pages, tirees.groupe, String(active.id), String(over.id)));
    setTirees(null);
  }

  async function enregistrer(lesquelles: PageTravail[], nom: string) {
    // Proposé à côté du PDF de la première page qui vient d'un fichier.
    const premiere = lesquelles.find((page) => !page.blanche);
    const sortie = await save({ defaultPath: aCote((premiere ? sources[premiere.source] : sources[0])?.chemin, nom), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      await enregistrerPages(
        lesquelles.map((page) =>
          page.blanche ? { blanche: page.format, rotation: page.rotation } : { chemin: sources[page.source].chemin, page: page.page, rotation: page.rotation },
        ),
        sortie,
      );
      oublier(sortie);
      setCree({ titre: t.enregistre, chemin: sortie, details: [t.pages(lesquelles.length)] });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  /** Nom proposé pour la sélection extraite : d'après ses pages (« … - page 3.pdf »), si elles viennent toutes du même PDF. */
  function nomDeLExtrait(): string {
    const premiere = choisies[0];
    // Une page blanche n'a pas de source (-1) : avec elle, le nom ne dit plus quelles pages du PDF.
    if (!premiere || premiere.blanche || choisies.some((page) => page.source !== premiere.source)) return t.nomExtrait;
    return nomExtrait(
      sources[premiere.source].nom.replace(/\.pdf$/i, ""),
      choisies.map((page) => page.page),
    );
  }

  function clavier(evenement: KeyboardEvent) {
    const commande = evenement.ctrlKey || evenement.metaKey;
    if ((evenement.key === "Delete" || evenement.key === "Backspace") && selection.size > 0) supprimer(selection);
    else if (commande && evenement.key.toLowerCase() === "a") setSelection(new Set(pages.map((page) => page.id)));
    else if (commande && evenement.key.toLowerCase() === "z") annuler();
    else if (evenement.key === "Escape") setSelection(new Set());
    else return;
    evenement.preventDefault();
  }

  // Pendant un déplacement de groupe, les pages qui suivent la page tirée sont masquées.
  const visibles = tirees ? pages.filter((page) => !tirees.groupe.includes(page.id) || page.id === tirees.actif) : pages;
  const pageTiree = tirees && pages.find((page) => page.id === tirees.actif);

  return (
    <>
      <Stack gap="md" onKeyDown={clavier} tabIndex={-1} style={{ outline: "none" }} data-organiser>
        {/* Tant qu'il n'y a rien à organiser (ni à rétablir), seule la zone de dépôt s'affiche. */}
        {(pages.length > 0 || retours.length > 0) && (
          <Group justify="space-between">
            <Group gap="xs">
              <Button leftSection={<IconFilePlus size={18} />} variant="light" onClick={ajouter}>
                {t.ajouter}
              </Button>
              <Button variant="default" leftSection={<IconArrowBackUp size={18} />} disabled={retours.length === 0} onClick={annuler}>
                {t.annuler}
              </Button>
              <Button
                variant="subtle"
                color="gray"
                leftSection={<IconClearAll size={18} />}
                disabled={pages.length === 0}
                onClick={() => {
                  modifier([]);
                  setSelection(new Set());
                }}
              >
                {t.vider}
              </Button>
            </Group>
            <Group gap="sm">
              <SegmentedControl
                size="xs"
                aria-label={t.taille}
                value={taille}
                onChange={(valeur) => setTaille(valeur as Taille)}
                data={(Object.keys(TAILLES) as Taille[]).map((value) => ({ value, label: t.tailles[value] }))}
              />
              <Button size="md" leftSection={<IconDeviceFloppy size={18} />} disabled={pages.length === 0} loading={enCours} onClick={() => enregistrer(pages, t.nomFichier)}>
                {t.enregistrer}
              </Button>
            </Group>
          </Group>
        )}

        <Resultat cree={cree} onFermer={() => setCree(null)} />

        {pages.length === 0 ? (
          <ZoneDepot invite={textes.depot.pdfs} detail={t.deposerDetail} bouton={t.ajouter} onChoisir={() => void ajouter()} />
        ) : (
          <>
            <Paper withBorder p="sm" data-barre-organiser>
              <Group gap="xs">
                <Badge variant="light" size="lg">
                  {t.pages(pages.length)}
                </Badge>
                {selection.size > 0 && (
                  <Badge variant="outline" size="lg">
                    {t.selection(selection.size)}
                  </Badge>
                )}
                <Button
                  size="xs"
                  variant="default"
                  leftSection={<IconMaximize size={16} />}
                  disabled={selection.size !== 1}
                  onClick={() => setApercu(pages.findIndex((page) => selection.has(page.id)))}
                  data-agrandir-selection
                >
                  {t.agrandir}
                </Button>
                <Button size="xs" variant="default" leftSection={<IconRotate size={16} />} disabled={selection.size === 0} onClick={() => modifier(pivoter(pages, selection, -1))}>
                  {t.pivoterGauche}
                </Button>
                <Button size="xs" variant="default" leftSection={<IconRotateClockwise size={16} />} disabled={selection.size === 0} onClick={() => modifier(pivoter(pages, selection, 1))}>
                  {t.pivoterDroite}
                </Button>
                <Tooltip label={t.blancheAide} withArrow multiline maw={300} openDelay={300}>
                  <Button size="xs" variant="default" leftSection={<IconFile size={16} />} onClick={ajouterBlanche} data-page-blanche-ajouter>
                    {t.blanche}
                  </Button>
                </Tooltip>
                <Tooltip label={t.remplacerAide} withArrow multiline maw={300} openDelay={300} disabled={selection.size === 0}>
                  <Button size="xs" variant="default" leftSection={<IconReplace size={16} />} disabled={selection.size === 0} onClick={() => void choisirRemplacement()} data-remplacer>
                    {t.remplacer}
                  </Button>
                </Tooltip>
                <Button size="xs" variant="default" color="red" leftSection={<IconTrash size={16} />} disabled={selection.size === 0} onClick={() => supprimer(selection)}>
                  {t.supprimer}
                </Button>
                <Button size="xs" variant="default" leftSection={<IconFileExport size={16} />} disabled={selection.size === 0} loading={enCours} onClick={() => enregistrer(choisies, nomDeLExtrait())}>
                  {t.extraire}
                </Button>
                <Button
                  size="xs"
                  variant="subtle"
                  leftSection={<IconSelectAll size={16} />}
                  onClick={() => setSelection(selection.size === pages.length ? new Set() : new Set(pages.map((page) => page.id)))}
                >
                  {selection.size === pages.length ? t.deselectionner : t.toutSelectionner}
                </Button>
              </Group>
            </Paper>
            <Text size="sm" c="dimmed">
              {t.aide}
            </Text>

            <DndContext
              sensors={capteurs}
              collisionDetection={closestCenter}
              onDragStart={debutDeplacement}
              onDragEnd={finDeplacement}
              onDragCancel={() => setTirees(null)}
            >
              <SortableContext items={visibles.map((page) => page.id)} strategy={rectSortingStrategy}>
                <Box style={{ display: "grid", gridTemplateColumns: `repeat(auto-fill, minmax(${cote + 14}px, 1fr))`, gap: 12 }}>
                  {visibles.map((page) => {
                    const source = page.blanche ? null : sources[page.source];
                    const numero = pages.indexOf(page) + 1;
                    return (
                      <CartePage
                        key={page.id}
                        element={page}
                        numero={numero}
                        chemin={source?.chemin ?? ""}
                        page={page.page}
                        blanche={source ? undefined : page.format}
                        legende={source ? `${source.nom.replace(/\.pdf$/i, "")} · ${page.page + 1}` : t.blanche}
                        description={source ? t.origine(source.nom, page.page + 1) : t.blancheAjoutee}
                        couleur={source ? COULEURS[page.source % COULEURS.length] : "gray"}
                        cote={cote}
                        largeur={largeur}
                        choisie={selection.has(page.id)}
                        onClic={(evenement) => cliquer(page.id, evenement)}
                        onAgrandir={() => setApercu(numero - 1)}
                        onPivoter={(sens) => modifier(pivoter(pages, new Set([page.id]), sens))}
                        onSupprimer={() => supprimer(new Set([page.id]))}
                      />
                    );
                  })}
                </Box>
              </SortableContext>
              <DragOverlay>
                {pageTiree && tirees && (
                  <Paper withBorder shadow="md" p={6} radius="md" style={{ cursor: "grabbing", position: "relative" }}>
                    {pageTiree.blanche ? (
                      <VignetteBlanche format={pageTiree.format} rotation={pageTiree.rotation} taille={cote} alt="" />
                    ) : (
                      <Vignette chemin={sources[pageTiree.source].chemin} page={pageTiree.page} rotation={pageTiree.rotation} taille={cote} largeur={largeur} alt="" />
                    )}
                    {tirees.groupe.length > 1 && (
                      <Badge pos="absolute" top={-8} right={-8} size="lg" circle={false}>
                        {t.groupe(tirees.groupe.length)}
                      </Badge>
                    )}
                  </Paper>
                )}
              </DragOverlay>
            </DndContext>
          </>
        )}

        <ApercuPage pages={pages} index={apercu} source={(page) => sources[page.source]} onIndex={setApercu} />
      </Stack>
      {/* Hors de la pile qui écoute le clavier : la saisie des numéros (Retour arrière…) ne touche pas aux pages sélectionnées. */}
      <RemplacerPages
        remplacement={remplacement}
        positions={pages.flatMap((page, i) => (selection.has(page.id) ? [i + 1] : []))}
        onRemplacer={remplacerPar}
        onFermer={() => setRemplacement(null)}
      />
    </>
  );
}
