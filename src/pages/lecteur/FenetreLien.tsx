// Éditeur de PDF (1.5.0) : où mène un lien, à choisir pour un nouveau lien ou à changer pour un
// lien existant (créé ici, ou du PDF) : une page du document, un site ou une adresse e-mail.
import { useState, type KeyboardEvent } from "react";
import { Button, Group, NumberInput, Popover, SegmentedControl, Stack, Text, TextInput } from "@mantine/core";
import { IconTrash } from "@tabler/icons-react";
import { cibleDe, memeSaisie, saisieDe, type CibleLien, type GenreCible, type SaisieCible } from "../../donnees/liens";
import { textes } from "../../textes";

const t = textes.lecteur.annotation.lien;

/** Ce que montre un lien : « Page 3 », l'adresse du site, ou l'adresse e-mail. */
export function libelleCible(cible: CibleLien): string {
  if (cible.destination) return t.versPage(cible.destination.page + 1);
  return cible.adresse?.replace(/^mailto:/iu, "") ?? "";
}

interface Props {
  /** La zone du lien, en pixels dans la couche de sa page : la fenêtre s'ouvre dessous. */
  place: { left: number; top: number; width: number; height: number };
  /** Sa cible actuelle ; null pour un nouveau lien. */
  initiale: CibleLien | null;
  /** Pour un nouveau lien : la cible que propose son texte (une adresse e-mail ou web). */
  proposee?: CibleLien | null;
  /** La page proposée à un nouveau lien (à partir de 1). */
  pageProposee: number;
  nombrePages: number;
  onValider: (cible: CibleLien) => void;
  /** Un lien existant se supprime aussi. */
  onSupprimer?: () => void;
  onFermer: () => void;
}

/** La fenêtre d'un lien : Entrée ou OK la valide ; Échap, Annuler ou un clic ailleurs la ferment sans rien changer. */
export function FenetreLien({ place, initiale, proposee = null, pageProposee, nombrePages, onValider, onSupprimer, onFermer }: Props) {
  const [depart] = useState(() => saisieDe(initiale ?? proposee, pageProposee));
  const [saisie, setSaisie] = useState<SaisieCible>(depart);
  const cible = cibleDe(saisie, nombrePages);
  // Un lien existant gardé tel quel (sa hauteur visée comprise) : rien à changer.
  const inchange = initiale !== null && memeSaisie(saisie, depart);
  const changer = (partiel: Partial<SaisieCible>) => setSaisie((avant) => ({ ...avant, ...partiel }));

  function valider() {
    if (!inchange && cible) onValider(cible);
    if (inchange || cible) onFermer();
  }
  const entree = (evenement: KeyboardEvent<HTMLElement>) => {
    if (evenement.key !== "Enter") return;
    evenement.preventDefault();
    valider();
  };
  // Une adresse commencée, incorrecte : dite sous son champ.
  const incorrecte = !cible && ((saisie.genre === "site" && saisie.site.trim() !== "") || (saisie.genre === "email" && saisie.email.trim() !== ""));
  const erreur = incorrecte ? (saisie.genre === "site" ? t.siteIncorrect : t.emailIncorrect) : null;

  return (
    <Popover opened onClose={onFermer} position="bottom-start" withArrow shadow="md" trapFocus>
      <Popover.Target>
        <span className="cible-lien" style={place} />
      </Popover.Target>
      <Popover.Dropdown onPointerDown={(evenement) => evenement.stopPropagation()} data-fenetre-lien>
        <Stack gap="xs" w={300}>
          <Text size="sm" fw={600}>
            {initiale ? t.modifier : t.nouveau}
          </Text>
          <SegmentedControl
            size="xs"
            fullWidth
            value={saisie.genre}
            onChange={(valeur) => changer({ genre: valeur as GenreCible })}
            aria-label={t.mene}
            data={[
              { value: "page", label: t.genres.page },
              { value: "site", label: t.genres.site },
              { value: "email", label: t.genres.email },
            ]}
            data-genre-lien
          />
          {saisie.genre === "page" ? (
            <NumberInput
              key="page"
              size="xs"
              label={t.page}
              description={t.surPages(nombrePages)}
              min={1}
              max={nombrePages}
              allowDecimal={false}
              value={saisie.page}
              onChange={(valeur) => changer({ page: typeof valeur === "number" ? valeur : Number(valeur) || 0 })}
              onKeyDown={entree}
              data-autofocus
              data-page-lien
            />
          ) : saisie.genre === "site" ? (
            <TextInput
              key="site"
              size="xs"
              label={t.site}
              placeholder="https://exemple.com"
              value={saisie.site}
              onChange={(evenement) => changer({ site: evenement.currentTarget.value })}
              onKeyDown={entree}
              error={erreur}
              autoFocus
              data-autofocus
              data-site-lien
            />
          ) : (
            <TextInput
              key="email"
              size="xs"
              label={t.email}
              placeholder="nom@exemple.com"
              value={saisie.email}
              onChange={(evenement) => changer({ email: evenement.currentTarget.value })}
              onKeyDown={entree}
              error={erreur}
              autoFocus
              data-autofocus
              data-email-lien
            />
          )}
          <Group justify="space-between" gap="xs" wrap="nowrap">
            {onSupprimer ? (
              <Button
                size="xs"
                variant="subtle"
                color="red"
                px={6}
                leftSection={<IconTrash size={14} />}
                onClick={() => {
                  onSupprimer();
                  onFermer();
                }}
                data-supprimer-lien
              >
                {t.supprimer}
              </Button>
            ) : (
              <span />
            )}
            <Group gap="xs" wrap="nowrap">
              <Button size="xs" variant="default" onClick={onFermer}>
                {t.annuler}
              </Button>
              <Button size="xs" color="eau" onClick={valider} disabled={!inchange && !cible} data-valider-lien>
                OK
              </Button>
            </Group>
          </Group>
        </Stack>
      </Popover.Dropdown>
    </Popover>
  );
}
