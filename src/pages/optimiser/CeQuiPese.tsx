// Compresser (1.5.0) : ce qui pèse dans le PDF choisi, les réglages avancés, et ce que la
// compression a changé, sorte par sorte.
import { Alert, Box, Button, Checkbox, Group, Loader, Paper, Progress, Select, Slider, Stack, Table, Text, Title } from "@mantine/core";
import { IconAlertTriangle } from "@tabler/icons-react";
import type { PoidsPdf, ReglagesCompression, SortePoids } from "../../coeur";
import { comparaison, enPourcent, octetsDe, QUALITE_MAX, QUALITE_MIN, RESOLUTIONS } from "../../donnees/compression";
import { formaterTaille } from "../../donnees/tailles";
import { textes } from "../../textes";

const t = textes.compression;

/** Ce qui pèse dans le PDF : chaque sorte de contenu, sa place et sa part ; les images et les polices les plus lourdes. */
export function CeQuiPese({ poids }: { poids: PoidsPdf | null }) {
  if (!poids) {
    return (
      <Paper withBorder p="md">
        <Group gap="xs">
          <Loader size="xs" color="gray" />
          <Text size="sm" c="dimmed">
            {t.poids.calcul}
          </Text>
        </Group>
      </Paper>
    );
  }
  return (
    <Paper withBorder p="md" data-ce-qui-pese>
      <Stack gap="sm">
        <Group justify="space-between" align="baseline" gap="xs">
          <Title order={5}>{t.poids.titre}</Title>
          <Text size="sm" c="dimmed">
            {t.poids.total(formaterTaille(poids.total))}
          </Text>
        </Group>
        {poids.signe && (
          <Alert color="orange" icon={<IconAlertTriangle size={18} />} p="xs" data-poids-signe>
            <Text size="sm">{t.poids.signe}</Text>
          </Alert>
        )}
        <Stack gap={10}>
          {poids.parts.map((part) => {
            const nombre = t.poids.nombres[part.sorte]?.(part.nombre);
            return (
              <Box key={part.sorte} data-part-poids={part.sorte} title={part.sorte === "structure" ? t.poids.structureAide : undefined}>
                <Group justify="space-between" gap="xs" wrap="nowrap" mb={3}>
                  <Text size="sm">
                    {t.poids.sortes[part.sorte]}
                    {nombre && (
                      <Text span size="xs" c="dimmed">
                        {" · "}
                        {nombre}
                      </Text>
                    )}
                  </Text>
                  <Text size="sm" fw={500} style={{ whiteSpace: "nowrap" }}>
                    {formaterTaille(part.octets)}{" "}
                    <Text span size="xs" c="dimmed" fw={400}>
                      {enPourcent(part.octets, poids.total)}
                    </Text>
                  </Text>
                </Group>
                <Progress value={(part.octets / Math.max(1, poids.total)) * 100} size="sm" color={part.sorte === "structure" ? "gray" : "eau"} aria-hidden />
              </Box>
            );
          })}
        </Stack>
        {poids.versions > 1 && (
          <Text size="xs" c="dimmed">
            {t.poids.versions(poids.versions)}
          </Text>
        )}
        {poids.images.length > 0 && (
          <Stack gap={4} data-images-lourdes>
            <Text size="sm" fw={600} mt={4}>
              {t.poids.imagesLourdes}
            </Text>
            {poids.images.map((image, rang) => (
              <Group key={rang} justify="space-between" gap="xs" wrap="nowrap">
                <Text size="sm">
                  {[image.page !== null ? t.poids.page(image.page + 1) : null, t.poids.image(image.largeur, image.hauteur, t.poids.formats[image.format]), image.ppp !== null ? t.poids.ppp(image.ppp) : null]
                    .filter(Boolean)
                    .join(" · ")}
                </Text>
                <Text size="sm" style={{ whiteSpace: "nowrap" }}>
                  {formaterTaille(image.octets)}
                </Text>
              </Group>
            ))}
          </Stack>
        )}
        {poids.polices.length > 0 && (
          <Stack gap={4} data-polices-lourdes>
            <Text size="sm" fw={600} mt={4}>
              {t.poids.policesLourdes}
            </Text>
            {poids.polices.map((police) => (
              <Group key={police.nom} justify="space-between" gap="xs" wrap="nowrap">
                <Text size="sm">
                  {[police.nom, police.exemplaires > 1 ? t.poids.exemplaires(police.exemplaires) : null, police.partielle ? null : t.poids.entiere].filter(Boolean).join(" · ")}
                </Text>
                <Text size="sm" style={{ whiteSpace: "nowrap" }}>
                  {formaterTaille(police.octets)}
                </Text>
              </Group>
            ))}
          </Stack>
        )}
      </Stack>
    </Paper>
  );
}

interface PropsReglages {
  reglages: ReglagesCompression;
  onChange: (reglages: ReglagesCompression) => void;
  /** Ce qui pèse dans le PDF choisi (un seul) : la place de ce que l'on peut retirer. */
  poids: PoidsPdf | null;
  /** Les réglages ne sont plus ceux du niveau : on peut y revenir. */
  modifies: boolean;
  onRetablir: () => void;
}

/** Ce que l'on retire, la place que cela prend dans le PDF choisi, et l'aide. */
const RETIRABLES: { cle: "vignettes" | "donneesPrivees" | "metadonnees" | "piecesJointes" | "balises"; sorte: SortePoids }[] = [
  { cle: "vignettes", sorte: "vignettes" },
  { cle: "donneesPrivees", sorte: "donneesPrivees" },
  { cle: "metadonnees", sorte: "metadonnees" },
  { cle: "piecesJointes", sorte: "piecesJointes" },
  { cle: "balises", sorte: "balises" },
];

/** Les réglages avancés : les images (résolution, qualité), et ce qu'il faut retirer en plus. */
export function ReglagesAvances({ reglages, onChange, poids, modifies, onRetablir }: PropsReglages) {
  const changer = (partiel: Partial<ReglagesCompression>) => onChange({ ...reglages, ...partiel });
  const aides: Record<(typeof RETIRABLES)[number]["cle"], string> = {
    vignettes: t.avance.vignettesAide,
    donneesPrivees: t.avance.donneesPriveesAide,
    metadonnees: t.avance.metadonneesAide,
    piecesJointes: t.avance.piecesJointesAide,
    balises: t.avance.balisesAide,
  };
  return (
    <Stack gap="sm" data-reglages-avances>
      <Checkbox label={t.avance.images} description={t.avance.imagesAide} checked={reglages.images} onChange={(evenement) => changer({ images: evenement.currentTarget.checked })} data-alleger-images />
      {reglages.images && (
        <Group grow align="flex-start" gap="lg" pl={32} wrap="wrap">
          <Select
            label={t.avance.ppp}
            description={t.avance.pppAide}
            data={RESOLUTIONS.map((ppp) => ({ value: String(ppp), label: t.avance.resolution(ppp) }))}
            value={String(reglages.ppp)}
            onChange={(valeur) => valeur && changer({ ppp: Number(valeur) })}
            allowDeselect={false}
            miw={200}
            data-resolution
          />
          <Box miw={200}>
            <Text size="sm" fw={500}>
              {t.avance.qualite}
            </Text>
            <Text size="xs" c="dimmed" mb={6}>
              {t.avance.qualiteAide}
            </Text>
            <Slider
              min={QUALITE_MIN}
              max={QUALITE_MAX}
              value={reglages.qualite}
              onChange={(qualite) => changer({ qualite })}
              marks={[
                { value: 25, label: t.avance.qualites.basse },
                { value: 60, label: t.avance.qualites.moyenne },
                { value: 90, label: t.avance.qualites.haute },
              ]}
              label={(valeur) => `${valeur}`}
              color="eau"
              mb="lg"
              aria-label={t.avance.qualite}
              data-qualite
            />
          </Box>
        </Group>
      )}
      <Text size="sm" fw={600} mt={4}>
        {t.avance.retirer}
      </Text>
      {RETIRABLES.map(({ cle, sorte }) => {
        const octets = poids ? octetsDe(poids, sorte) : 0;
        return (
          <Box key={cle}>
            <Checkbox
              label={
                <>
                  {t.avance[cle]}
                  {octets > 0 && (
                    <Text span size="xs" c="dimmed">
                      {" · "}
                      {formaterTaille(octets)}
                    </Text>
                  )}
                </>
              }
              description={aides[cle]}
              checked={reglages[cle]}
              onChange={(evenement) => changer({ [cle]: evenement.currentTarget.checked })}
              data-retirer={cle}
            />
            {cle === "metadonnees" && reglages.metadonnees && poids?.pdfa && (
              <Text size="xs" c="orange" pl={32} mt={2} data-perte-pdfa>
                {t.avance.metadonneesPdfa(poids.pdfa)}
              </Text>
            )}
          </Box>
        );
      })}
      {modifies && (
        <Group>
          <Button variant="subtle" size="xs" onClick={onRetablir} data-retablir-reglages>
            {t.avance.retablir}
          </Button>
        </Group>
      )}
    </Stack>
  );
}

/** Ce que la compression a changé, sorte par sorte. */
export function AvantApres({ avant, apres }: { avant: PoidsPdf; apres: PoidsPdf }) {
  const lignes = comparaison(avant, apres);
  if (lignes.length === 0) return null;
  return (
    <Paper withBorder p="md" data-avant-apres>
      <Title order={6} mb="xs">
        {t.avantApres.titre}
      </Title>
      <Table verticalSpacing={4} fz="sm">
        <Table.Thead>
          <Table.Tr>
            <Table.Th />
            <Table.Th ta="right">{t.avantApres.avant}</Table.Th>
            <Table.Th ta="right">{t.avantApres.apres}</Table.Th>
          </Table.Tr>
        </Table.Thead>
        <Table.Tbody>
          {lignes.map((ligne) => (
            <Table.Tr key={ligne.sorte} data-ligne-avant-apres={ligne.sorte}>
              <Table.Td>{t.poids.sortes[ligne.sorte]}</Table.Td>
              <Table.Td ta="right" style={{ whiteSpace: "nowrap" }}>
                {formaterTaille(ligne.avant)}
              </Table.Td>
              <Table.Td ta="right" style={{ whiteSpace: "nowrap" }}>
                {ligne.apres === 0 ? t.avantApres.retire : formaterTaille(ligne.apres)}
              </Table.Td>
            </Table.Tr>
          ))}
        </Table.Tbody>
      </Table>
    </Paper>
  );
}
