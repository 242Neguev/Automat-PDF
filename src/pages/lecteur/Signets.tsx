import { useEffect, useMemo, useRef, useState } from "react";
import { ActionIcon, Button, Group, Popover, Stack, Text, TextInput, Tooltip, UnstyledButton } from "@mantine/core";
import {
  IconArrowDown,
  IconArrowUp,
  IconBookmarkPlus,
  IconChevronDown,
  IconChevronRight,
  IconCurrentLocation,
  IconExternalLink,
  IconIndentDecrease,
  IconIndentIncrease,
  IconListSearch,
  IconPencil,
  IconTrash,
} from "@tabler/icons-react";
import type { DestinationPdf } from "../../coeur";
import {
  aDesSousSignets,
  ajouterSignet,
  descendreSignet,
  desindenterSignet,
  enRetraitSignet,
  frereApres,
  frereAvant,
  menerSignet,
  monterSignet,
  nouvelleCle,
  parentDe,
  renommerSignet,
  signetCourant,
  signetsVisibles,
  supprimerSignet,
  type CibleSignet,
  type SignetModifiable,
} from "../../donnees/signets";
import { textes } from "../../textes";

const t = textes.lecteur;
const te = textes.lecteur.signetsEdition;

interface Props {
  signets: SignetModifiable[];
  /** La page lue, pour mettre en valeur son signet. */
  courante: number;
  onSuivre: (destination: DestinationPdf | null, adresse: string | null) => void;
  /** Mode Annoter (1.5.0) : les signets se modifient. */
  modifiable?: boolean;
  /** La nouvelle liste : une étape de l'historique. */
  onModifier?: (signets: SignetModifiable[]) => void;
  /** L'endroit affiché : la page lue, et la hauteur en haut de l'écran. */
  ici?: () => CibleSignet | null;
  /** Les signets tirés des titres du document (rien s'il n'y en a pas). */
  onTitres?: () => Promise<SignetModifiable[] | null>;
}

/**
 * Le sommaire du PDF : un clic mène à la page du signet ; ceux qui ont des sous-signets se déplient.
 * En mode Annoter (1.5.0), on ajoute un signet à l'endroit affiché, ou d'après les titres du
 * document ; le signet choisi se renomme, mène à l'endroit affiché, monte, descend, passe en retrait
 * ou en sort, ou se supprime (avec ses sous-signets).
 */
export default function ColonneSignets({ signets, courante, onSuivre, modifiable = false, onModifier, ici, onTitres }: Props) {
  // Ce que l'on a déplié ou replié, par clé ; sinon, comme le PDF le dit.
  const [choix, setChoix] = useState<Map<string, boolean>>(() => new Map());
  const [choisi, setChoisi] = useState<string | null>(null);
  const [edition, setEdition] = useState<{ cle: string; titre: string } | null>(null);
  // La saisie en cours, lue une seule fois : Entrée, puis la perte du focus, ne la valident pas deux fois.
  const saisie = useRef<{ cle: string; titre: string } | null>(null);
  const [confirmer, setConfirmer] = useState(false);
  const [recherche, setRecherche] = useState(false);
  const deplies = useMemo(() => new Set(signets.flatMap((signet, rang) => ((choix.get(signet.cle) ?? signet.ouvert) ? [rang] : []))), [signets, choix]);
  const visibles = useMemo(() => signetsVisibles(signets, deplies), [signets, deplies]);
  const actuel = useMemo(() => signetCourant(signets, courante), [signets, courante]);
  const elements = useRef<Record<string, HTMLDivElement | null>>({});
  const cleActuelle = actuel === null ? null : signets[actuel]?.cle;
  useEffect(() => {
    if (cleActuelle) elements.current[cleActuelle]?.scrollIntoView({ block: "nearest" });
  }, [cleActuelle]);
  // Hors du mode Annoter, rien n'est choisi ni en cours de saisie.
  useEffect(() => {
    if (!modifiable) {
      setChoisi(null);
      abandonner();
    }
  }, [modifiable]);

  const rangChoisi = choisi === null ? -1 : signets.findIndex((signet) => signet.cle === choisi);
  const modifier = (liste: SignetModifiable[]) => onModifier?.(liste);

  function basculer(signet: SignetModifiable, deplie: boolean) {
    setChoix((avant) => new Map(avant).set(signet.cle, !deplie));
  }

  /** Un nouveau signet vers l'endroit affiché, après le signet choisi : son titre se saisit aussitôt. */
  function ajouter() {
    const nouveau = { cle: nouvelleCle(), titre: te.nouveau, destination: ici?.() ?? null, adresse: null, ouvert: true, origine: null };
    modifier(ajouterSignet(signets, rangChoisi >= 0 ? rangChoisi : null, nouveau).signets);
    setChoisi(nouveau.cle);
    saisir(nouveau.cle, nouveau.titre);
  }

  async function depuisLesTitres() {
    setConfirmer(false);
    if (!onTitres) return;
    setRecherche(true);
    try {
      const liste = await onTitres();
      if (liste) {
        modifier(liste);
        setChoisi(null);
        setChoix(new Map());
      }
    } finally {
      setRecherche(false);
    }
  }

  function saisir(cle: string, titre: string) {
    saisie.current = { cle, titre };
    setEdition({ cle, titre });
  }

  function abandonner() {
    saisie.current = null;
    setEdition(null);
  }

  function valider() {
    const enCours = saisie.current;
    abandonner();
    if (!enCours) return;
    const rang = signets.findIndex((signet) => signet.cle === enCours.cle);
    const titre = enCours.titre.trim();
    if (rang >= 0 && titre !== "" && titre !== signets[rang].titre) modifier(renommerSignet(signets, rang, titre));
  }

  /** Les gestes du signet choisi. */
  function actions(rang: number) {
    const signet = signets[rang];
    const gestes = [
      { cle: "renommer", Icone: IconPencil, nom: te.renommer, faire: () => saisir(signet.cle, signet.titre) },
      {
        cle: "mener",
        Icone: IconCurrentLocation,
        nom: te.mener,
        inactif: !ici,
        faire: () => {
          const cible = ici?.();
          if (cible) modifier(menerSignet(signets, rang, cible));
        },
      },
      {
        cle: "monter",
        Icone: IconArrowUp,
        nom: te.monter,
        inactif: frereAvant(signets, rang) === null,
        faire: () => {
          const resultat = monterSignet(signets, rang);
          if (resultat) modifier(resultat.signets);
        },
      },
      {
        cle: "descendre",
        Icone: IconArrowDown,
        nom: te.descendre,
        inactif: frereApres(signets, rang) === null,
        faire: () => {
          const resultat = descendreSignet(signets, rang);
          if (resultat) modifier(resultat.signets);
        },
      },
      {
        cle: "retrait",
        Icone: IconIndentIncrease,
        nom: te.retrait,
        inactif: frereAvant(signets, rang) === null,
        faire: () => {
          const resultat = enRetraitSignet(signets, rang);
          if (!resultat) return;
          // Le nouveau parent se déplie : le signet reste à l'écran.
          setChoix((avant) => new Map(avant).set(signets[resultat.parent].cle, true));
          modifier(resultat.signets);
        },
      },
      {
        cle: "desindenter",
        Icone: IconIndentDecrease,
        nom: te.desindenter,
        inactif: parentDe(signets, rang) === null,
        faire: () => {
          const resultat = desindenterSignet(signets, rang);
          if (resultat) modifier(resultat.signets);
        },
      },
      {
        cle: "supprimer",
        Icone: IconTrash,
        nom: te.supprimer,
        couleur: "red",
        faire: () => {
          modifier(supprimerSignet(signets, rang));
          setChoisi(null);
        },
      },
    ];
    return (
      // Un retrait plafonné : à tous les niveaux, les sept gestes tiennent sur une ligne du panneau.
      <Group gap={2} wrap="wrap" className="signet__actions" style={{ paddingLeft: Math.min(signet.niveau * 12, 12) + 8 }} data-actions-signet>
        {gestes.map(({ cle, Icone, nom, faire, inactif, couleur }) => (
          <Tooltip key={cle} label={nom} withArrow openDelay={300}>
            <ActionIcon variant="subtle" color={couleur ?? "gray"} size={24} onClick={faire} disabled={inactif} aria-label={nom} data-action-signet={cle}>
              <Icone size={15} stroke={1.8} />
            </ActionIcon>
          </Tooltip>
        ))}
      </Group>
    );
  }

  if (modifiable && signets.length === 0) {
    return (
      <div className="colonne-signets" data-signets-lecteur aria-label={t.signetsAide}>
        <Stack gap={8} className="signets__vide" data-signets-vide>
          <Text size="xs" fw={600}>
            {te.aucun}
          </Text>
          <Text size="xs" c="dimmed" lh={1.4}>
            {te.aucunAide}
          </Text>
          <Button size="compact-sm" variant="light" leftSection={<IconBookmarkPlus size={15} />} onClick={ajouter} data-ajouter-signet>
            {te.ajouter}
          </Button>
          <Button size="compact-sm" variant="light" leftSection={<IconListSearch size={15} />} loading={recherche} onClick={() => void depuisLesTitres()} data-titres-signets>
            {te.titres}
          </Button>
        </Stack>
      </div>
    );
  }

  return (
    <div className="colonne-signets" data-signets-lecteur data-modifiable={modifiable || undefined} aria-label={t.signetsAide}>
      {modifiable && (
        <Group gap={4} wrap="nowrap" className="signets__outils">
          <Tooltip label={te.ajouterAide} withArrow openDelay={300}>
            <Button size="compact-xs" variant="light" leftSection={<IconBookmarkPlus size={14} />} onClick={ajouter} data-ajouter-signet>
              {te.ajouter}
            </Button>
          </Tooltip>
          <Popover opened={confirmer} onChange={setConfirmer} withArrow position="bottom" width={210} shadow="md">
            <Popover.Target>
              <Tooltip label={te.titresAide} withArrow openDelay={300}>
                <ActionIcon variant="light" size={22} loading={recherche} onClick={() => setConfirmer(true)} aria-label={te.titres} data-titres-signets>
                  <IconListSearch size={14} />
                </ActionIcon>
              </Tooltip>
            </Popover.Target>
            <Popover.Dropdown>
              <Text size="xs" lh={1.4}>
                {te.remplacer(signets.length)}
              </Text>
              <Group gap={6} mt={8} justify="flex-end">
                <Button size="compact-xs" variant="default" onClick={() => setConfirmer(false)}>
                  {te.annuler}
                </Button>
                <Button size="compact-xs" color="orange" onClick={() => void depuisLesTitres()} data-remplacer-signets>
                  {te.remplacerOui}
                </Button>
              </Group>
            </Popover.Dropdown>
          </Popover>
        </Group>
      )}
      {visibles.map((rang) => {
        const signet = signets[rang];
        const parent = aDesSousSignets(signets, rang);
        const deplie = deplies.has(rang);
        const estChoisi = modifiable && signet.cle === choisi;
        const enSaisie = edition?.cle === signet.cle;
        return (
          <div
            key={signet.cle}
            ref={(element) => {
              elements.current[signet.cle] = element;
            }}
            data-choisi={estChoisi || undefined}
          >
            <div className="signet" data-courant={rang === actuel || undefined} data-choisi={estChoisi || undefined} style={{ paddingLeft: signet.niveau * 12 }}>
              {parent ? (
                <ActionIcon variant="subtle" color="gray" size={22} onClick={() => basculer(signet, deplie)} aria-label={deplie ? t.replier : t.deplier} aria-expanded={deplie}>
                  {deplie ? <IconChevronDown size={14} /> : <IconChevronRight size={14} />}
                </ActionIcon>
              ) : (
                <span className="signet__vide" />
              )}
              {enSaisie ? (
                <TextInput
                  size="xs"
                  className="signet__champ"
                  value={edition.titre}
                  autoFocus
                  onFocus={(evenement) => evenement.currentTarget.select()}
                  onChange={(evenement) => saisir(signet.cle, evenement.currentTarget.value)}
                  onKeyDown={(evenement) => {
                    if (evenement.key === "Enter") valider();
                    if (evenement.key === "Escape") {
                      evenement.stopPropagation();
                      abandonner();
                    }
                  }}
                  onBlur={valider}
                  aria-label={te.titreChamp}
                  data-titre-signet
                />
              ) : (
                <UnstyledButton
                  className="signet__titre"
                  onClick={() => {
                    if (modifiable) setChoisi(signet.cle);
                    onSuivre(signet.destination, signet.adresse);
                  }}
                  onDoubleClick={() => modifiable && saisir(signet.cle, signet.titre)}
                  disabled={!modifiable && !signet.destination && !signet.adresse}
                  data-signet={signet.titre}
                >
                  <Text size="xs" lh={1.35} span>
                    {signet.titre || "—"}
                  </Text>
                  {signet.adresse && (
                    <Tooltip label={signet.adresse} withArrow openDelay={400}>
                      <IconExternalLink size={12} className="signet__externe" />
                    </Tooltip>
                  )}
                </UnstyledButton>
              )}
            </div>
            {estChoisi && !enSaisie && actions(rang)}
          </div>
        );
      })}
      {modifiable && (
        <Text size="xs" c="dimmed" lh={1.4} mt={10} className="signets__aide">
          {te.aide}
        </Text>
      )}
    </div>
  );
}
