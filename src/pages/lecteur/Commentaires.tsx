// Liste des commentaires du document ouvert, à la place des outils pendant l'annotation (comme le
// volet « Commentaires » d'Acrobat) : ceux déjà présents dans le PDF reçu (auteur, date, texte) et
// ceux ajoutés ici, page après page dans l'ordre de lecture. Un clic mène au commentaire ; on peut
// changer le texte d'un commentaire du PDF, ou le supprimer (le PDF annoté enregistré le gardera).
// Chaque commentaire du PDF ouvre un fil (1.2.0) : ses réponses, celles du PDF puis celles écrites
// ici ; « Répondre » ; son statut (Accepté, Refusé, Terminé, Annulé), que les autres lecteurs de PDF
// lisent aussi.
import { Fragment, useEffect, useMemo, useRef, useState } from "react";
import { ActionIcon, Badge, Button, Group, Menu, Stack, Text, Textarea, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconArrowBackUp,
  IconCheck,
  IconCircle,
  IconCursorText,
  IconFlag,
  IconHighlight,
  IconLine,
  IconMessageCircle,
  IconPaperclip,
  IconPencil,
  IconRectangle,
  IconRubberStamp,
  IconScribble,
  IconShape,
  IconStrikethrough,
  IconTrash,
  IconTypography,
  IconUnderline,
} from "@tabler/icons-react";
import type { CommentairePdf, EtatRevue } from "../../coeur";
import { estChampNeuf, estRetouche, TAMPONS, zoneDe, type Annotation, type Zone } from "../../donnees/annotations";
import { dateLisible, ETATS, fils as filsDe, garderAuteur, lireAuteur, type Fil, type ReponseIci, type StatutFil } from "../../donnees/fils";
import { textes } from "../../textes";
import { couleur, iconeDe } from "./Annotations";
import { libelleCible } from "./FenetreLien";

const t = textes.lecteur.commentaires;
const ta = textes.lecteur.annotation;

/** L'icône d'un commentaire du PDF, d'après sa sorte. */
const ICONES_PDF: Record<string, typeof IconMessageCircle> = {
  Text: IconMessageCircle,
  Highlight: IconHighlight,
  Underline: IconUnderline,
  Squiggly: IconUnderline,
  StrikeOut: IconStrikethrough,
  FreeText: IconTypography,
  Square: IconRectangle,
  Circle: IconCircle,
  Line: IconLine,
  Polygon: IconShape,
  PolyLine: IconShape,
  Ink: IconScribble,
  Stamp: IconRubberStamp,
  Caret: IconCursorText,
  FileAttachment: IconPaperclip,
};

/** Ce que la liste dit d'une annotation ajoutée ici : sa sorte, et son texte s'il en a un. */
function resume(annotation: Annotation): { titre: string; detail: string | null } {
  switch (annotation.sorte) {
    case "surlignage":
    case "soulignage":
    case "barre":
      return { titre: t.sortes[annotation.sorte], detail: annotation.extrait ? `« ${annotation.extrait} »` : null };
    case "note":
    case "texte":
      return { titre: t.sortes[annotation.sorte], detail: annotation.texte.trim() || null };
    case "correction":
      return { titre: t.sortes.correction, detail: `« ${annotation.ancien} » → « ${annotation.texte} »` };
    case "forme":
      return { titre: ta.formes[annotation.forme], detail: null };
    case "tampon":
      return { titre: `${t.sortes.tampon} ${TAMPONS[annotation.mot].texte}`, detail: annotation.date };
    case "image":
    case "blanc":
    case "dessin":
      return { titre: t.sortes[annotation.sorte], detail: null };
    case "signature":
      return { titre: annotation.initiales ? t.sortes.initiales : t.sortes.signature, detail: null };
    case "lien":
      return { titre: t.sortes.lien, detail: libelleCible(annotation) };
    case "suppression":
    case "retouche":
    case "champ":
    case "reponse":
    case "statut":
    case "imagePdf":
    case "signets":
    case "lienPdf":
    case "nouveauChamp":
      return { titre: "", detail: null };
  }
}

/** La couleur de l'icône : celle de l'annotation sur la page. */
function teinteDe(annotation: Annotation): string | undefined {
  switch (annotation.sorte) {
    case "surlignage":
    case "soulignage":
    case "barre":
    case "texte":
    case "forme":
    case "dessin":
    case "signature":
      return couleur(annotation.teinte);
    case "tampon":
      return `rgb(${TAMPONS[annotation.mot].rvb.join(", ")})`;
    case "note":
      return "#b8860b";
    default:
      return undefined;
  }
}

type Entree =
  | { genre: "ici"; cle: string; page: number; zone: Zone; annotation: Annotation }
  | { genre: "fil"; cle: string; page: number; zone: Zone; fil: Fil };

/** Dans l'ordre de lecture : page après page, de haut en bas, puis de gauche à droite. */
function avant(a: Entree, b: Entree): number {
  return a.page - b.page || (Math.abs(a.zone.y - b.zone.y) > 4 ? a.zone.y - b.zone.y : a.zone.x - b.zone.x);
}

/** La teinte du statut d'un commentaire. */
const COULEURS_ETAT: Record<EtatRevue, string> = { Accepted: "green", Rejected: "red", Completed: "blue", Cancelled: "gray", None: "gray" };

interface Props {
  /** Les annotations ajoutées ici (retouches des commentaires du PDF comprises, non listées). */
  annotations: Annotation[];
  /** Les commentaires déjà présents dans le PDF, d'après son contenu d'origine. */
  existants: CommentairePdf[];
  /** Retouches en cours des commentaires du PDF : supprimés, et nouveau texte. */
  supprimes: string[];
  textesChanges: [string, string][];
  selection: string | null;
  /** Le commentaire du PDF choisi dans la liste. */
  choisiPdf: string | null;
  onChoisir: (annotation: Annotation) => void;
  onSupprimer: (id: string) => void;
  onAllerPdf: (commentaire: CommentairePdf) => void;
  onSupprimerPdf: (commentaire: CommentairePdf) => void;
  onModifierPdf: (commentaire: CommentairePdf, texte: string) => void;
  /** Répondre à un commentaire du PDF, lui donner un statut, changer une réponse écrite ici (1.2.0). */
  onRepondre: (commentaire: CommentairePdf, texte: string, auteur: string) => void;
  onStatut: (commentaire: CommentairePdf, etat: EtatRevue, auteur: string) => void;
  onModifierReponse: (reponse: ReponseIci, texte: string) => void;
}

export default function ListeCommentaires(props: Props) {
  const { annotations, existants, supprimes, textesChanges, selection, choisiPdf, onChoisir, onSupprimer } = props;
  /** Commentaire (du PDF : « pdf:… » ; réponse écrite ici : « ici:… ») dont on change le texte. */
  const [edition, setEdition] = useState<{ cle: string; texte: string } | null>(null);
  /** Le nom montré avec vos réponses et vos statuts (vide : pas encore donné). */
  const [auteur, setAuteur] = useState(lireAuteur);
  /** La réponse en cours d'écriture, dans le fil du commentaire `racine`. */
  const [reponse, setReponse] = useState<{ racine: string; texte: string; nom: string; changerNom: boolean } | null>(null);
  /** Un statut choisi avant que l'on ait donné son nom : demandé d'abord. */
  const [statutEnAttente, setStatutEnAttente] = useState<{ racine: CommentairePdf; etat: EtatRevue; nom: string } | null>(null);
  const changes = useMemo(() => new Map(textesChanges), [textesChanges]);
  const entrees = useMemo(() => {
    const liste: Entree[] = [
      ...filsDe(existants, annotations, new Set(supprimes)).map((fil): Entree => ({ genre: "fil", cle: `pdf:${fil.racine.id}`, page: fil.racine.page, zone: fil.racine, fil })),
      ...annotations
        .filter((annotation) => !estRetouche(annotation) && !estChampNeuf(annotation))
        .map((annotation): Entree => ({ genre: "ici", cle: annotation.id, page: annotation.page, zone: zoneDe(annotation), annotation })),
    ];
    return liste.sort(avant);
  }, [annotations, existants, supprimes]);
  const elements = useRef<Record<string, HTMLDivElement | null>>({});
  // Le commentaire choisi reste visible dans la liste.
  useEffect(() => {
    const cle = selection ?? (choisiPdf ? `pdf:${choisiPdf}` : null);
    if (cle) elements.current[cle]?.scrollIntoView({ block: "nearest" });
  }, [selection, choisiPdf]);
  const nombrePdf = entrees.reduce((n, entree) => (entree.genre === "fil" ? n + 1 + entree.fil.reponses.filter((r) => r.genre === "pdf").length : n), 0);
  const garder = (cle: string) => (element: HTMLDivElement | null) => {
    elements.current[cle] = element;
  };

  /** Garde le nouveau texte, s'il a changé. */
  function valider(actuel: string, changer: (texte: string) => void) {
    if (edition && edition.texte.trim() !== actuel.trim() && edition.texte.trim() !== "") changer(edition.texte.trim());
    setEdition(null);
  }

  /** Le champ où l'on change un texte, sous son commentaire. */
  function champEdition(actuel: string, changer: (texte: string) => void) {
    if (!edition) return null;
    return (
      <div className="commentaire__edition">
        <Textarea
          autoFocus
          autosize
          minRows={2}
          maxRows={8}
          size="xs"
          value={edition.texte}
          onChange={(evenement) => setEdition({ cle: edition.cle, texte: evenement.currentTarget.value })}
          onKeyDown={(evenement) => {
            if (evenement.key === "Escape") setEdition(null);
            else if (evenement.key === "Enter" && (evenement.metaKey || evenement.ctrlKey)) valider(actuel, changer);
          }}
          aria-label={t.modifier}
          data-edition-commentaire
        />
        <Group justify="flex-end" gap={6} mt={6}>
          <Button size="compact-xs" variant="default" onClick={() => setEdition(null)}>
            {t.annulerEdition}
          </Button>
          <Button size="compact-xs" color="eau" onClick={() => valider(actuel, changer)}>
            {t.validerEdition}
          </Button>
        </Group>
      </div>
    );
  }

  /** Le nom à montrer : celui gardé, ou celui que l'on vient d'écrire (gardé à son tour). */
  function nommer(nom: string): string {
    const propre = nom.trim();
    if (propre !== auteur) {
      garderAuteur(propre);
      setAuteur(propre);
    }
    return propre;
  }

  function envoyer(racine: CommentairePdf) {
    if (!reponse) return;
    const nom = auteur === "" || reponse.changerNom ? reponse.nom : auteur;
    if (reponse.texte.trim() === "" || nom.trim() === "") return;
    props.onRepondre(racine, reponse.texte.trim(), nommer(nom));
    setReponse(null);
  }

  function choisirStatut(racine: CommentairePdf, etat: EtatRevue, actuel: EtatRevue) {
    if (etat === actuel) return;
    if (auteur === "") setStatutEnAttente({ racine, etat, nom: "" });
    else props.onStatut(racine, etat, auteur);
  }

  /** Un commentaire du PDF : celui qui ouvre un fil (avec son statut), ou une réponse. */
  function cartePdf(commentaire: CommentairePdf, statut: StatutFil | null, enReponse: boolean) {
    const cle = `pdf:${commentaire.id}`;
    const texte = changes.get(commentaire.id) ?? commentaire.texte;
    const Icone = ICONES_PDF[commentaire.sorte] ?? IconMessageCircle;
    const titre = t.sortesPdf[commentaire.sorte] ?? t.autre;
    const auteurEtDate = [commentaire.auteur, commentaire.date].filter(Boolean).join(" · ");
    const enEdition = edition?.cle === cle;
    return (
      <Fragment key={cle}>
        <div ref={garder(cle)} className="commentaire" data-choisi={choisiPdf === commentaire.id || undefined} data-commentaire-pdf={commentaire.sorte} data-reponse-pdf={enReponse || undefined}>
          <UnstyledButton className="commentaire__corps" onClick={() => props.onAllerPdf(commentaire)} aria-current={choisiPdf === commentaire.id || undefined}>
            {enReponse ? (
              <IconArrowBackUp size={15} stroke={1.8} className="commentaire__icone commentaire__icone--reponse" />
            ) : (
              <Icone size={17} stroke={1.8} className="commentaire__icone" style={{ color: commentaire.couleur ? `rgb(${commentaire.couleur.join(", ")})` : undefined }} />
            )}
            <div style={{ minWidth: 0 }}>
              <Text size="sm" fw={600} lh={1.3}>
                {enReponse ? commentaire.auteur || t.reponseSansAuteur : commentaire.reponse ? `${titre} · ${t.reponse}` : titre}
              </Text>
              <Text size="xs" c="dimmed">
                {(enReponse ? commentaire.date : auteurEtDate) || t.dansLePdf}
              </Text>
              {texte && !enEdition && (
                <Text size="xs" lineClamp={4} style={{ overflowWrap: "anywhere", whiteSpace: "pre-line" }} data-texte-commentaire>
                  {texte}
                </Text>
              )}
              {statut && (
                <Group gap={6} mt={4} wrap="nowrap">
                  <Badge size="sm" variant="light" color={COULEURS_ETAT[statut.etat]} style={{ flexShrink: 0 }} data-statut-commentaire={statut.etat}>
                    {t.statuts[statut.etat]}
                  </Badge>
                  <Text size="xs" c="dimmed" truncate="end">
                    {[statut.auteur, statut.date].filter(Boolean).join(" · ")}
                  </Text>
                </Group>
              )}
            </div>
          </UnstyledButton>
          <Stack gap={0} mt={4}>
            {commentaire.modifiable && (
              <Tooltip label={t.modifier} withArrow openDelay={300}>
                <ActionIcon variant="subtle" color="gray" size={28} onClick={() => setEdition({ cle, texte })} aria-label={t.modifier} data-modifier-commentaire>
                  <IconPencil size={15} stroke={1.7} />
                </ActionIcon>
              </Tooltip>
            )}
            <Tooltip label={t.supprimerPdf} withArrow openDelay={300}>
              <ActionIcon variant="subtle" color="gray" size={28} onClick={() => props.onSupprimerPdf(commentaire)} aria-label={t.supprimerPdf} data-supprimer-commentaire>
                <IconTrash size={15} stroke={1.7} />
              </ActionIcon>
            </Tooltip>
          </Stack>
        </div>
        {enEdition && champEdition(texte, (nouveau) => props.onModifierPdf(commentaire, nouveau))}
      </Fragment>
    );
  }

  /** Une réponse écrite ici, pas encore enregistrée dans un PDF. */
  function carteIci(reponseIci: ReponseIci, racine: CommentairePdf) {
    const cle = `ici:${reponseIci.id}`;
    const enEdition = edition?.cle === cle;
    return (
      <Fragment key={cle}>
        <div ref={garder(cle)} className="commentaire" data-reponse-ici>
          <UnstyledButton className="commentaire__corps" onClick={() => props.onAllerPdf(racine)}>
            <IconArrowBackUp size={15} stroke={1.8} className="commentaire__icone commentaire__icone--reponse" />
            <div style={{ minWidth: 0 }}>
              <Text size="sm" fw={600} lh={1.3}>
                {reponseIci.auteur}
              </Text>
              <Text size="xs" c="dimmed">
                {[dateLisible(reponseIci.date), t.pasEnregistree].filter(Boolean).join(" · ")}
              </Text>
              {!enEdition && (
                <Text size="xs" lineClamp={4} style={{ overflowWrap: "anywhere", whiteSpace: "pre-line" }} data-texte-commentaire>
                  {reponseIci.texte}
                </Text>
              )}
            </div>
          </UnstyledButton>
          <Stack gap={0} mt={4}>
            <Tooltip label={t.modifierReponse} withArrow openDelay={300}>
              <ActionIcon variant="subtle" color="gray" size={28} onClick={() => setEdition({ cle, texte: reponseIci.texte })} aria-label={t.modifierReponse}>
                <IconPencil size={15} stroke={1.7} />
              </ActionIcon>
            </Tooltip>
            <Tooltip label={t.supprimerReponse} withArrow openDelay={300}>
              <ActionIcon variant="subtle" color="gray" size={28} onClick={() => onSupprimer(reponseIci.id)} aria-label={t.supprimerReponse} data-supprimer-reponse>
                <IconTrash size={15} stroke={1.7} />
              </ActionIcon>
            </Tooltip>
          </Stack>
        </div>
        {enEdition && champEdition(reponseIci.texte, (nouveau) => props.onModifierReponse(reponseIci, nouveau))}
      </Fragment>
    );
  }

  /** Sous un fil : « Répondre » et le statut ; la réponse en cours, ou le nom demandé pour un statut. */
  function pied(fil: Fil) {
    const { racine } = fil;
    const actuel = fil.statut?.etat ?? "None";
    const enCours = reponse?.racine === racine.id ? reponse : null;
    const nomAEcrire = enCours && (auteur === "" || enCours.changerNom);
    const enAttente = statutEnAttente?.racine.id === racine.id ? statutEnAttente : null;
    return (
      <>
        {!enCours && (
          <Group gap={2} className="fil__pied">
            <Button
              size="compact-xs"
              variant="subtle"
              color="gray"
              leftSection={<IconArrowBackUp size={14} stroke={1.8} />}
              onClick={() => {
                setStatutEnAttente(null);
                setReponse({ racine: racine.id, texte: "", nom: "", changerNom: false });
              }}
              data-repondre
            >
              {t.repondre}
            </Button>
            <Menu position="bottom-start" shadow="md" width={200}>
              <Menu.Target>
                <Button size="compact-xs" variant="subtle" color="gray" leftSection={<IconFlag size={14} stroke={1.8} />} data-statut>
                  {t.statut}
                </Button>
              </Menu.Target>
              <Menu.Dropdown data-menu-statut>
                {ETATS.map((etat) => (
                  <Menu.Item key={etat} leftSection={actuel === etat ? <IconCheck size={14} /> : <span style={{ width: 14 }} />} onClick={() => choisirStatut(racine, etat, actuel)} data-etat={etat}>
                    {t.statuts[etat]}
                  </Menu.Item>
                ))}
              </Menu.Dropdown>
            </Menu>
          </Group>
        )}
        {enCours && (
          <div className="commentaire__edition" data-reponse-en-cours>
            {nomAEcrire ? (
              <TextInput
                size="xs"
                mb={6}
                label={t.auteur}
                description={t.auteurAide}
                value={enCours.nom}
                onChange={(evenement) => setReponse({ ...enCours, nom: evenement.currentTarget.value })}
                data-auteur
              />
            ) : (
              <Group gap={4} mb={4} wrap="nowrap">
                <Text size="xs" c="dimmed" truncate="end">
                  {t.enTantQue(auteur)}
                </Text>
                <Button size="compact-xs" variant="subtle" onClick={() => setReponse({ ...enCours, changerNom: true, nom: auteur })}>
                  {t.changerNom}
                </Button>
              </Group>
            )}
            <Textarea
              autoFocus
              autosize
              minRows={2}
              maxRows={8}
              size="xs"
              placeholder={t.votreReponse}
              value={enCours.texte}
              onChange={(evenement) => setReponse({ ...enCours, texte: evenement.currentTarget.value })}
              onKeyDown={(evenement) => {
                if (evenement.key === "Escape") setReponse(null);
                else if (evenement.key === "Enter" && (evenement.metaKey || evenement.ctrlKey)) envoyer(racine);
              }}
              aria-label={t.votreReponse}
              data-reponse-texte
            />
            <Group justify="flex-end" gap={6} mt={6}>
              <Button size="compact-xs" variant="default" onClick={() => setReponse(null)}>
                {t.annulerEdition}
              </Button>
              <Button size="compact-xs" color="eau" disabled={enCours.texte.trim() === "" || (nomAEcrire ? enCours.nom : auteur).trim() === ""} onClick={() => envoyer(racine)} data-envoyer-reponse>
                {t.envoyer}
              </Button>
            </Group>
          </div>
        )}
        {enAttente && (
          <div className="commentaire__edition" data-nom-statut>
            <TextInput
              autoFocus
              size="xs"
              label={t.auteur}
              description={t.auteurAide}
              value={enAttente.nom}
              onChange={(evenement) => setStatutEnAttente({ ...enAttente, nom: evenement.currentTarget.value })}
              onKeyDown={(evenement) => {
                if (evenement.key === "Escape") setStatutEnAttente(null);
                else if (evenement.key === "Enter" && enAttente.nom.trim() !== "") {
                  props.onStatut(racine, enAttente.etat, nommer(enAttente.nom));
                  setStatutEnAttente(null);
                }
              }}
              data-auteur
            />
            <Group justify="flex-end" gap={6} mt={6}>
              <Button size="compact-xs" variant="default" onClick={() => setStatutEnAttente(null)}>
                {t.annulerEdition}
              </Button>
              <Button
                size="compact-xs"
                color="eau"
                disabled={enAttente.nom.trim() === ""}
                onClick={() => {
                  props.onStatut(racine, enAttente.etat, nommer(enAttente.nom));
                  setStatutEnAttente(null);
                }}
                data-valider-nom
              >
                {t.validerEdition}
              </Button>
            </Group>
          </div>
        )}
      </>
    );
  }

  return (
    <Stack gap={6} w={272} style={{ overflow: "auto", flexShrink: 0 }} data-commentaires>
      <div>
        <Text fw={750} size="lg">
          {t.titre}
        </Text>
        <Text size="xs" c="dimmed">
          {entrees.length === 0 ? t.vide : t.aide}
        </Text>
        {nombrePdf > 0 && (
          <Text size="xs" c="dimmed" mt={2}>
            {t.dejaDansLePdf(nombrePdf)}
          </Text>
        )}
      </div>
      {entrees.map((entree, rang) => {
        const nouvellePage = rang === 0 || entrees[rang - 1].page !== entree.page;
        const enTete = nouvellePage && (
          <Text size="xs" c="dimmed" className="liste-commentaires__page">
            {t.page(entree.page + 1)}
          </Text>
        );
        if (entree.genre === "ici") {
          const { annotation } = entree;
          const Icone = iconeDe(annotation);
          const { titre, detail } = resume(annotation);
          return (
            <Fragment key={entree.cle}>
              {enTete}
              <div ref={garder(entree.cle)} className="commentaire" data-choisi={selection === annotation.id || undefined} data-commentaire={annotation.sorte}>
                <UnstyledButton className="commentaire__corps" onClick={() => onChoisir(annotation)} aria-current={selection === annotation.id || undefined}>
                  <Icone size={17} stroke={1.8} className="commentaire__icone" style={{ color: teinteDe(annotation) }} />
                  <div style={{ minWidth: 0 }}>
                    <Text size="sm" fw={600} lh={1.3}>
                      {titre}
                    </Text>
                    {detail && (
                      <Text size="xs" c="dimmed" lineClamp={3} style={{ overflowWrap: "anywhere", whiteSpace: "pre-line" }}>
                        {detail}
                      </Text>
                    )}
                  </div>
                </UnstyledButton>
                <Tooltip label={t.supprimer} withArrow openDelay={300}>
                  <ActionIcon variant="subtle" color="gray" size={28} mt={4} onClick={() => onSupprimer(annotation.id)} aria-label={t.supprimer}>
                    <IconTrash size={15} stroke={1.7} />
                  </ActionIcon>
                </Tooltip>
              </div>
            </Fragment>
          );
        }
        const { fil } = entree;
        return (
          <Fragment key={entree.cle}>
            {enTete}
            <div className="fil" data-fil={fil.racine.id}>
              {cartePdf(fil.racine, fil.statut, false)}
              {fil.reponses.length > 0 && (
                <div className="fil__reponses">
                  {fil.reponses.map((suite) => (suite.genre === "pdf" ? cartePdf(suite.commentaire, null, true) : carteIci(suite.reponse, fil.racine)))}
                </div>
              )}
              {fil.racine.repondable && pied(fil)}
            </div>
          </Fragment>
        );
      })}
    </Stack>
  );
}
