// En-tête et pied de page : six zones (en haut et en bas, à gauche, au centre, à droite), chacune
// un texte avec ses champs (n° de page, total, date, nom du fichier, numéro Bates) ; et les réglages
// des numéros Bates quand une zone en a.
import { useState } from "react";
import { Badge, Box, Group, NumberInput, Paper, Stack, Switch, Text, TextInput, Title } from "@mantine/core";
import type { OptionsBates, Position } from "../../coeur";
import { CHAMPS, continueLaSuite, MODELES, numeroBates, utiliseBates, zonesRemplies, type SuiteBates, type Zones } from "../../donnees/marques";
import { textes } from "../../textes";
import ChampModele from "../commun/ChampModele";
import ChoixEmplacement from "./ChoixEmplacement";

const t = textes.marques;
const RANGEES: Position[][] = [
  ["haut-gauche", "haut-centre", "haut-droite"],
  ["bas-gauche", "bas-centre", "bas-droite"],
];

export interface ReglagesEnTete {
  taille: number;
  premier: number;
  margeMm: number;
}

interface Props {
  actif: boolean;
  onActif: (actif: boolean) => void;
  zones: Zones;
  onZones: (zones: Zones) => void;
  reglages: ReglagesEnTete;
  onReglages: (reglages: ReglagesEnTete) => void;
  bates: OptionsBates;
  onBates: (bates: OptionsBates) => void;
  /** La suite des numéros Bates gardée (dernier PDF numéroté), pour le dire. */
  suite: SuiteBates | null;
}

export default function EnTetePied({ actif, onActif, zones, onZones, reglages, onReglages, bates, onBates, suite }: Props) {
  // D'office, la zone du numéro de page (en bas au centre), ou la première écrite.
  const [zone, setZone] = useState<Position>(() => zonesRemplies(zones)[0] ?? "bas-centre");
  const ecrire = (texte: string) => onZones({ ...zones, [zone]: texte });
  const changerBates = (modification: Partial<OptionsBates>) => onBates({ ...bates, ...modification });

  return (
    <Paper withBorder p="md" data-en-tete>
      <Stack gap="sm">
        <Switch label={<Title order={5}>{t.enTete}</Title>} checked={actif} onChange={(e) => onActif(e.currentTarget.checked)} />
        {actif && (
          <>
            <Group align="flex-start" gap="lg" wrap="nowrap">
              <Stack gap={4}>
                <Text size="sm" fw={500}>
                  {t.zone}
                </Text>
                <ChoixEmplacement rangees={RANGEES} valeur={zone} remplies={new Set(zonesRemplies(zones))} libelles={t.positions} onValeur={setZone} />
              </Stack>
              <Stack gap="xs" style={{ flex: 1, minWidth: 0 }}>
                <ChampModele label={t.positions[zone]} description={t.zoneAide} valeur={zones[zone]} onValeur={ecrire} colonnes={CHAMPS} invite={t.inserer} />
                <Group gap={6} data-modeles-numeros>
                  <Text size="xs" c="dimmed">
                    {t.modeles}
                  </Text>
                  {MODELES.map(({ modele, exemple }) => (
                    <Badge
                      key={modele}
                      component="button"
                      type="button"
                      variant={zones[zone] === modele ? "filled" : "light"}
                      color="gray"
                      style={{ cursor: "pointer", textTransform: "none" }}
                      onClick={() => ecrire(modele)}
                    >
                      {exemple}
                    </Badge>
                  ))}
                  <Badge
                    component="button"
                    type="button"
                    variant={zones[zone] === "{{Bates}}" ? "filled" : "light"}
                    color="gray"
                    style={{ cursor: "pointer", textTransform: "none" }}
                    onClick={() => ecrire("{{Bates}}")}
                  >
                    {t.modeleBates}
                  </Badge>
                </Group>
              </Stack>
            </Group>
            <Group grow>
              <NumberInput label={t.taille} min={6} max={36} value={reglages.taille} onChange={(v) => typeof v === "number" && onReglages({ ...reglages, taille: v })} />
              <NumberInput label={t.premier} min={0} value={reglages.premier} onChange={(v) => typeof v === "number" && onReglages({ ...reglages, premier: v })} />
            </Group>
            {utiliseBates(zones) && (
              <Box p="sm" style={{ border: "1px solid var(--mantine-color-default-border)", borderRadius: "var(--mantine-radius-md)" }} data-bates>
                <Stack gap="xs">
                  <Text size="sm" fw={600}>
                    {t.bates}
                  </Text>
                  <Text size="xs" c="dimmed">
                    {t.batesAide}
                  </Text>
                  <Group gap="sm" align="flex-end" wrap="nowrap">
                    <TextInput label={t.prefixe} style={{ flex: 2, minWidth: 0 }} value={bates.prefixe} onChange={(e) => changerBates({ prefixe: e.currentTarget.value })} />
                    <NumberInput label={t.chiffres} w={84} min={1} max={12} value={bates.chiffres} onChange={(v) => typeof v === "number" && changerBates({ chiffres: v })} />
                    <TextInput label={t.suffixe} style={{ flex: 1, minWidth: 0 }} value={bates.suffixe} onChange={(e) => changerBates({ suffixe: e.currentTarget.value })} />
                    <NumberInput label={t.premierBates} w={110} min={0} value={bates.premier} onChange={(v) => typeof v === "number" && changerBates({ premier: v })} />
                  </Group>
                  <Text size="sm" data-exemple-bates>
                    {t.exempleBates(numeroBates(bates, bates.premier))}
                  </Text>
                  {suite && continueLaSuite(bates, suite) && (
                    <Text size="sm" c="dimmed" data-suite-bates>
                      {t.suiteBates(suite.fichier, suite.dernier)}
                    </Text>
                  )}
                </Stack>
              </Box>
            )}
          </>
        )}
      </Stack>
    </Paper>
  );
}
