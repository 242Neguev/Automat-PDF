// Créer un formulaire, dans le lecteur (1.0.0) : la barre (les sortes de champs, détecter les champs,
// annuler, enregistrer), sur chaque page la couche qui montre les champs à créer et reçoit les gestes
// (tracer, choisir, déplacer, agrandir), et le panneau des champs et de leurs réglages. Positions en
// points de la page affichée, converties en pixels par l'échelle du lecteur.
import { useEffect, useRef, useState, type PointerEvent as EvenementPointeur } from "react";
import { ActionIcon, Badge, Box, Button, Group, NumberInput, Paper, SegmentedControl, Select, Stack, Switch, Text, Textarea, TextInput, Title, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconArrowBackUp,
  IconArrowForwardUp,
  IconCircleDot,
  IconCursorText,
  IconDeviceFloppy,
  IconPlus,
  IconPointer,
  IconSelector,
  IconSignature,
  IconSparkles,
  IconSquareCheck,
  IconTrash,
} from "@tabler/icons-react";
import type { FormatPage } from "../../coeur";
import { versLaPage, type Rotation } from "../../donnees/affichage";
import { ordreDeLecture, type ChampNeuf, type GenreChamp, type Point, type ReglagesChamp, type Zone } from "../../donnees/annotations";
import { COTE_MIN, deplacer, erreurDuChamp, POIGNEES, redimensionner, zonePosee, type Poignee } from "../../donnees/champsNeufs";
import { textes } from "../../textes";

const t = textes.lecteur.champs;
const tp = t.panneau;

export type OutilChamp = "selection" | GenreChamp;

const ICONES: Record<OutilChamp, typeof IconPointer> = {
  selection: IconPointer,
  texte: IconCursorText,
  case: IconSquareCheck,
  radio: IconCircleDot,
  liste: IconSelector,
  signature: IconSignature,
};
const ORDRE: OutilChamp[] = ["selection", "texte", "case", "radio", "liste", "signature"];
const GENRES: GenreChamp[] = ["texte", "case", "radio", "liste", "signature"];

interface PropsBarre {
  outil: OutilChamp;
  onOutil: (outil: OutilChamp) => void;
  detection: boolean;
  onDetecter: () => void;
  peutAnnuler: boolean;
  peutRetablir: boolean;
  onAnnuler: () => void;
  onRetablir: () => void;
  selection: boolean;
  onSupprimer: () => void;
  nombre: number;
  enregistrement: boolean;
  onEnregistrer: () => void;
  onTerminer: () => void;
}

/** La barre du mode « Formulaire » : les sortes de champs, détecter les champs, annuler, enregistrer. */
export function BarreChamps(props: PropsBarre) {
  const { outil, onOutil } = props;
  return (
    <Box data-barre-champs>
      <Group justify="space-between" wrap="wrap" gap="xs" className="commandes-lecteur barre-annotations">
        <Group gap={6} wrap="wrap">
          <Group gap={2} wrap="nowrap" className="choix-outil" role="radiogroup" aria-label={t.bouton}>
            {ORDRE.map((cle) => {
              const Icone = ICONES[cle];
              return (
                <Tooltip key={cle} label={t.outils[cle].titre}>
                  <ActionIcon
                    variant={outil === cle ? "filled" : "subtle"}
                    color={outil === cle ? "eau" : "gray"}
                    size={32}
                    radius="xl"
                    role="radio"
                    aria-checked={outil === cle}
                    aria-label={t.outils[cle].titre}
                    onClick={() => onOutil(cle)}
                    data-outil-champ={cle}
                  >
                    <Icone size={18} stroke={1.8} />
                  </ActionIcon>
                </Tooltip>
              );
            })}
          </Group>
          <Tooltip label={t.detecterAide} multiline w={320}>
            <Button size="xs" radius="xl" variant="light" color="eau" leftSection={<IconSparkles size={16} />} loading={props.detection} onClick={props.onDetecter} data-detecter-champs>
              {t.detecter}
            </Button>
          </Tooltip>
          <Group gap={2} wrap="nowrap" pl={4}>
            <Tooltip label={textes.lecteur.annotation.annuler}>
              <ActionIcon variant="subtle" color="gray" onClick={props.onAnnuler} disabled={!props.peutAnnuler} aria-label={textes.lecteur.annotation.annuler}>
                <IconArrowBackUp size={19} stroke={1.7} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={textes.lecteur.annotation.retablir}>
              <ActionIcon variant="subtle" color="gray" onClick={props.onRetablir} disabled={!props.peutRetablir} aria-label={textes.lecteur.annotation.retablir}>
                <IconArrowForwardUp size={19} stroke={1.7} />
              </ActionIcon>
            </Tooltip>
            {props.selection && (
              <Tooltip label={tp.supprimer}>
                <ActionIcon variant="subtle" color="red" onClick={props.onSupprimer} aria-label={tp.supprimer}>
                  <IconTrash size={18} stroke={1.7} />
                </ActionIcon>
              </Tooltip>
            )}
          </Group>
        </Group>
        <Group gap={8} wrap="nowrap">
          <Text size="xs" c="dimmed" style={{ whiteSpace: "nowrap" }} data-nombre-champs>
            {t.nombre(props.nombre)}
          </Text>
          <Tooltip label={t.enregistrerAide} multiline w={280}>
            <Button size="xs" radius="xl" color="eau" leftSection={<IconDeviceFloppy size={16} />} onClick={props.onEnregistrer} disabled={props.nombre === 0} loading={props.enregistrement} data-enregistrer-formulaire>
              {t.enregistrer}
            </Button>
          </Tooltip>
          <Button size="xs" radius="xl" variant="default" onClick={props.onTerminer}>
            {t.terminer}
          </Button>
        </Group>
      </Group>
      <Text size="xs" c="dimmed" mt={4} px={10} data-aide-champ>
        {t.outils[outil].aide}
      </Text>
    </Box>
  );
}

/** Un champ du PDF déjà là : sa place, montrée sans y toucher. */
export interface ChampExistant {
  nom: string;
  zone: Zone;
}

interface PropsCouche {
  page: number;
  format: FormatPage;
  echelle: number;
  rotation: Rotation;
  /** Les champs à créer de cette page. */
  champs: ChampNeuf[];
  existants: ChampExistant[];
  /** Mode « Formulaire » : les gestes posent, choisissent, déplacent ; sinon les champs se montrent seulement. */
  actif: boolean;
  outil: OutilChamp;
  selection: string | null;
  onSelection: (id: string | null) => void;
  /** Un champ de la sorte de l'outil, posé à cette place. */
  onPoser: (page: number, zone: Zone) => void;
  onModifier: (champ: ChampNeuf) => void;
}

type Geste =
  | { sorte: "trace"; debut: Point; courant: Point }
  | { sorte: "deplacer"; champ: ChampNeuf; depart: Point; zone: Zone }
  | { sorte: "taille"; champ: ChampNeuf; poignee: Poignee; zone: Zone };

/** Ce que montre un champ à créer, à l'intérieur de son cadre : le signe de sa sorte. */
function Signe({ genre }: { genre: GenreChamp }) {
  if (genre === "case") return <IconSquareCheck className="champ-neuf__signe" stroke={1.6} />;
  if (genre === "radio") return <IconCircleDot className="champ-neuf__signe" stroke={1.6} />;
  if (genre === "liste") return <IconSelector className="champ-neuf__signe champ-neuf__signe--droite" stroke={1.6} />;
  if (genre === "signature") return <IconSignature className="champ-neuf__signe champ-neuf__signe--gauche" stroke={1.6} />;
  return null;
}

/**
 * Sur une page, les champs à créer : un cadre teinté, leur nom au-dessus. En mode « Formulaire »,
 * un outil de champ trace le cadre d'un nouveau champ (un clic : sa taille ordinaire) ; un clic sur
 * un champ le choisit, un glisser le déplace, ses poignées changent sa taille.
 */
export function CoucheChamps({ page, format, echelle, rotation, champs, existants, actif, outil, selection, onSelection, onPoser, onModifier }: PropsCouche) {
  const couche = useRef<HTMLDivElement>(null);
  const [geste, setGeste] = useState<Geste | null>(null);
  const [apercu, setApercu] = useState<Zone | null>(null);

  const point = (evenement: { clientX: number; clientY: number }): Point => {
    const element = couche.current!;
    const rect = element.getBoundingClientRect();
    const ici = versLaPage(evenement.clientX - rect.left, evenement.clientY - rect.top, element.offsetWidth, element.offsetHeight, rotation);
    return { x: ici.x / echelle, y: ici.y / echelle };
  };
  const saisir = (evenement: EvenementPointeur<HTMLElement>) => {
    evenement.preventDefault();
    evenement.stopPropagation();
    couche.current?.setPointerCapture(evenement.pointerId);
  };

  function zoneDuGeste(courant: Point): Zone | null {
    if (!geste) return null;
    switch (geste.sorte) {
      case "trace":
        return outil === "selection" ? null : zonePosee(outil, geste.debut, courant, format);
      case "deplacer":
        return deplacer(geste.zone, courant.x - geste.depart.x, courant.y - geste.depart.y, format);
      case "taille":
        return redimensionner(geste.zone, geste.poignee, courant, COTE_MIN[geste.champ.champ.genre], format);
    }
  }

  return (
    <div
      ref={couche}
      className="couche-champs"
      data-couche-champs={page + 1}
      data-actif={actif || undefined}
      data-outil={actif ? outil : undefined}
      onPointerDown={(evenement) => {
        if (!actif || evenement.button !== 0) return;
        saisir(evenement);
        if (outil === "selection") {
          onSelection(null);
          return;
        }
        const ici = point(evenement);
        setGeste({ sorte: "trace", debut: ici, courant: ici });
        setApercu(null);
      }}
      onPointerMove={(evenement) => {
        if (!geste) return;
        const ici = point(evenement);
        if (geste.sorte === "trace") setGeste({ ...geste, courant: ici });
        setApercu(zoneDuGeste(ici));
      }}
      onPointerUp={(evenement) => {
        if (!geste) return;
        const ici = point(evenement);
        const zone = zoneDuGeste(ici);
        if (geste.sorte === "trace" && zone) onPoser(page, zone);
        else if (geste.sorte !== "trace" && zone) {
          const bouge = Math.abs(zone.x - geste.zone.x) + Math.abs(zone.y - geste.zone.y) + Math.abs(zone.largeur - geste.zone.largeur) + Math.abs(zone.hauteur - geste.zone.hauteur) > 0.25;
          if (bouge) onModifier({ ...geste.champ, zone });
        }
        setGeste(null);
        setApercu(null);
      }}
      onPointerCancel={() => {
        setGeste(null);
        setApercu(null);
      }}
    >
      {existants.map((existant, rang) => (
        <div
          key={`existant-${rang}`}
          className="champ-existant"
          title={existant.nom}
          style={{ left: existant.zone.x * echelle, top: existant.zone.y * echelle, width: existant.zone.largeur * echelle, height: existant.zone.hauteur * echelle }}
        />
      ))}
      {champs.map((champ) => {
        const enCours = geste && geste.sorte !== "trace" && geste.champ.id === champ.id && apercu ? apercu : champ.zone;
        const choisi = champ.id === selection;
        const nom = champ.champ.genre === "radio" ? `${champ.champ.nom} : ${champ.champ.valeur}` : champ.champ.nom;
        // Le nom dans le cadre, s'il y a la place (sinon au survol) : la page reste lisible autour.
        const nomVisible = enCours.largeur * echelle >= 36 && enCours.hauteur * echelle >= 13;
        return (
          <div
            key={champ.id}
            className="champ-neuf"
            title={nom}
            data-champ-neuf={champ.champ.nom}
            data-genre={champ.champ.genre}
            data-choisi={choisi || undefined}
            style={{ left: enCours.x * echelle, top: enCours.y * echelle, width: enCours.largeur * echelle, height: enCours.hauteur * echelle }}
            onPointerDown={(evenement) => {
              if (!actif || evenement.button !== 0) return;
              saisir(evenement);
              onSelection(champ.id);
              setGeste({ sorte: "deplacer", champ, depart: point(evenement), zone: champ.zone });
            }}
          >
            {nomVisible && <span className="champ-neuf__nom">{nom}</span>}
            <Signe genre={champ.champ.genre} />
            {actif &&
              choisi &&
              POIGNEES.map((poignee) => (
                <span
                  key={poignee}
                  className="poignee-champ"
                  data-poignee={poignee}
                  onPointerDown={(evenement) => {
                    if (evenement.button !== 0) return;
                    saisir(evenement);
                    setGeste({ sorte: "taille", champ, poignee, zone: champ.zone });
                  }}
                />
              ))}
          </div>
        );
      })}
      {geste?.sorte === "trace" && apercu && (
        <div className="champ-neuf champ-neuf--trace" style={{ left: apercu.x * echelle, top: apercu.y * echelle, width: apercu.largeur * echelle, height: apercu.hauteur * echelle }} />
      )}
    </div>
  );
}

/** Un texte qui ne change le champ qu'une fois écrit (en quittant la case, ou par Entrée) : une seule étape à annuler. */
function SaisieDiffere({ valeur, onValeur, multiligne = false, ...autres }: { valeur: string; onValeur: (valeur: string) => void; multiligne?: boolean; label: string; description?: string; error?: string | null; placeholder?: string; "data-reglage"?: string }) {
  const [texte, setTexte] = useState(valeur);
  useEffect(() => setTexte(valeur), [valeur]);
  const valider = () => texte !== valeur && onValeur(texte);
  const communs = { ...autres, error: autres.error ?? undefined, size: "xs" as const, value: texte, onBlur: valider };
  return multiligne ? (
    <Textarea {...communs} autosize minRows={3} maxRows={8} onChange={(evenement) => setTexte(evenement.currentTarget.value)} />
  ) : (
    <TextInput {...communs} onChange={(evenement) => setTexte(evenement.currentTarget.value)} onKeyDown={(evenement) => evenement.key === "Enter" && valider()} />
  );
}

interface PropsPanneau {
  /** Tous les champs à créer, de toutes les pages. */
  champs: ChampNeuf[];
  /** Les noms des champs que le PDF a déjà. */
  existants: string[];
  selection: string | null;
  onSelection: (champ: ChampNeuf) => void;
  onModifier: (champ: ChampNeuf) => void;
  onSupprimer: (id: string) => void;
  onAjouterBouton: (radio: ChampNeuf) => void;
}

/** Les réglages qui changent avec la sorte d'un champ : ceux qui n'ont plus de sens sont remis à zéro. */
function changerDeGenre(champ: ReglagesChamp, genre: GenreChamp): ReglagesChamp {
  return {
    ...champ,
    genre,
    multiligne: genre === "texte" && champ.multiligne,
    peigne: genre === "texte" && champ.peigne,
    longueurMax: genre === "texte" ? champ.longueurMax : null,
    saisieLibre: genre === "liste" && champ.saisieLibre,
    valeur: genre === "radio" ? champ.valeur || "Option 1" : "",
  };
}

/** Le panneau du mode « Formulaire » : la liste des champs à créer, et les réglages de celui qui est choisi. */
export function PanneauChamps({ champs, existants, selection, onSelection, onModifier, onSupprimer, onAjouterBouton }: PropsPanneau) {
  const choisi = champs.find((champ) => champ.id === selection) ?? null;
  // Un champ choisi (ici ou sur la page) : ses réglages, en tête du panneau, viennent en vue.
  const racine = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (selection) racine.current?.scrollTo({ top: 0 });
  }, [selection]);
  const dansLOrdre = ordreDeLecture(champs) as ChampNeuf[];
  const changer = (reglages: Partial<ReglagesChamp>) => choisi && onModifier({ ...choisi, champ: { ...choisi.champ, ...reglages } });
  const erreur = choisi ? erreurDuChamp(choisi, champs, existants) : null;
  const reglages = choisi?.champ;
  return (
    <Stack ref={racine} gap="sm" className="panneau-champs" data-panneau-champs>
      <Group justify="space-between" wrap="nowrap">
        <Title order={5}>{tp.titre}</Title>
        <Badge variant="light" color="eau">
          {champs.length}
        </Badge>
      </Group>
      {existants.length > 0 && (
        <Text size="xs" c="dimmed">
          {tp.existants(existants.length)}
        </Text>
      )}
      {choisi && reglages ? (
        <Paper withBorder radius="md" p="sm" data-reglages-champ>
          <Stack gap="xs">
            <Select
              size="xs"
              label={tp.genre}
              value={reglages.genre}
              allowDeselect={false}
              onChange={(valeur) => valeur && onModifier({ ...choisi, champ: changerDeGenre(reglages, valeur as GenreChamp) })}
              data={GENRES.map((genre) => ({ value: genre, label: tp.genres[genre] }))}
            />
            <SaisieDiffere
              label={reglages.genre === "radio" ? tp.groupe : tp.nom}
              description={reglages.genre === "radio" ? tp.groupeAide : tp.nomAide}
              valeur={reglages.nom}
              onValeur={(nom) => changer({ nom })}
              error={erreur === "nomVide" || erreur === "nomPris" ? t.erreurs[erreur] : null}
              data-reglage="nom"
            />
            {reglages.genre === "radio" && (
              <>
                <SaisieDiffere label={tp.valeur} valeur={reglages.valeur} onValeur={(valeur) => changer({ valeur })} error={erreur === "valeurPrise" ? t.erreurs.valeurPrise : null} data-reglage="valeur" />
                <Button size="xs" variant="light" color="eau" leftSection={<IconPlus size={15} />} onClick={() => onAjouterBouton(choisi)} data-ajouter-bouton>
                  {tp.ajouterBouton}
                </Button>
              </>
            )}
            {reglages.genre === "liste" && (
              <>
                <SaisieDiffere
                  multiligne
                  label={tp.options}
                  description={tp.optionsAide}
                  valeur={reglages.options.join("\n")}
                  onValeur={(texte) => changer({ options: texte.split("\n").map((option) => option.trim()).filter(Boolean) })}
                  error={erreur === "sansOptions" ? t.erreurs.sansOptions : null}
                  data-reglage="options"
                />
                <Switch size="xs" label={tp.saisieLibre} checked={reglages.saisieLibre} onChange={(evenement) => changer({ saisieLibre: evenement.currentTarget.checked })} />
              </>
            )}
            {reglages.genre === "texte" && (
              <>
                <Switch size="xs" label={tp.multiligne} checked={reglages.multiligne} onChange={(evenement) => changer({ multiligne: evenement.currentTarget.checked, peigne: false })} />
                <NumberInput
                  size="xs"
                  label={tp.longueur}
                  description={tp.longueurAide}
                  min={1}
                  max={1000}
                  allowDecimal={false}
                  value={reglages.longueurMax ?? ""}
                  onChange={(valeur) => changer({ longueurMax: typeof valeur === "number" && valeur > 0 ? valeur : null, peigne: typeof valeur === "number" && valeur > 0 && reglages.peigne })}
                />
                <Switch size="xs" label={tp.peigne} disabled={!reglages.longueurMax || reglages.multiligne} checked={reglages.peigne} onChange={(evenement) => changer({ peigne: evenement.currentTarget.checked })} />
              </>
            )}
            {(reglages.genre === "texte" || reglages.genre === "liste") && (
              <>
                <Switch size="xs" label={tp.obligatoire} checked={reglages.obligatoire} onChange={(evenement) => changer({ obligatoire: evenement.currentTarget.checked })} />
                <Group gap="xs" grow>
                  <Select
                    size="xs"
                    label={tp.taille}
                    value={String(reglages.taille)}
                    allowDeselect={false}
                    onChange={(valeur) => valeur && changer({ taille: Number(valeur) })}
                    data={[{ value: "0", label: tp.tailleAuto }, ...[8, 9, 10, 11, 12, 14, 16].map((taille) => ({ value: String(taille), label: `${taille} pt` }))]}
                  />
                  <Box>
                    <Text size="xs" fw={500} mb={4}>
                      {tp.alignement}
                    </Text>
                    <SegmentedControl
                      size="xs"
                      fullWidth
                      value={String(reglages.alignement)}
                      onChange={(valeur) => changer({ alignement: Number(valeur) as 0 | 1 | 2 })}
                      data={tp.alignements.map((label, rang) => ({ value: String(rang), label }))}
                    />
                  </Box>
                </Group>
              </>
            )}
            <Switch size="xs" label={tp.bordure} description={tp.bordureAide} checked={reglages.bordure} onChange={(evenement) => changer({ bordure: evenement.currentTarget.checked })} data-reglage="bordure" />
            <Button size="xs" variant="subtle" color="red" leftSection={<IconTrash size={15} />} onClick={() => onSupprimer(choisi.id)}>
              {tp.supprimer}
            </Button>
          </Stack>
        </Paper>
      ) : (
        champs.length > 0 && (
          <Text size="xs" c="dimmed">
            {tp.choisir}
          </Text>
        )
      )}
      {champs.length === 0 ? (
        <Text size="sm" c="dimmed">
          {tp.vide}
        </Text>
      ) : (
        <Stack gap={2} className="liste-champs" data-liste-champs>
          {dansLOrdre.map((champ) => {
            const Icone = ICONES[champ.champ.genre];
            const enErreur = erreurDuChamp(champ, champs, existants) !== null;
            return (
              <UnstyledButton key={champ.id} className="ligne-champ" data-ligne-champ={champ.champ.nom} data-choisi={champ.id === selection || undefined} data-erreur={enErreur || undefined} onClick={() => onSelection(champ)}>
                <Group gap={8} wrap="nowrap">
                  <Icone size={16} stroke={1.7} />
                  <Text size="sm" truncate style={{ flex: 1 }}>
                    {champ.champ.genre === "radio" ? `${champ.champ.nom} : ${champ.champ.valeur}` : champ.champ.nom}
                  </Text>
                  <Text size="xs" c="dimmed" style={{ whiteSpace: "nowrap" }}>
                    {tp.page(champ.page + 1)}
                  </Text>
                </Group>
              </UnstyledButton>
            );
          })}
        </Stack>
      )}
    </Stack>
  );
}
