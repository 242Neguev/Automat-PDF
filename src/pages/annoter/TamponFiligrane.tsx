// Tampon ou filigrane : un texte (« COPIE »…) ou une image (un logo), à l'emplacement, l'inclinaison,
// la taille et l'intensité voulus ; un filigrane peut passer sous le texte de la page.
import { Badge, Button, Group, Paper, SegmentedControl, Slider, Stack, Switch, Text, TextInput, Title } from "@mantine/core";
import { IconPhoto } from "@tabler/icons-react";
import { open } from "@tauri-apps/plugin-dialog";
import type { Emplacement, OptionsTampon } from "../../coeur";
import { nomDe } from "../../donnees/chemins";
import { DEPART, EMPLACEMENTS } from "../../donnees/marques";
import { textes } from "../../textes";
import ChoixEmplacement from "./ChoixEmplacement";

const t = textes.marques;
type Inclinaison = keyof typeof t.inclinaisons;

interface Props {
  actif: boolean;
  onActif: (actif: boolean) => void;
  tampon: OptionsTampon;
  onTampon: (modification: Partial<OptionsTampon>) => void;
  /** Une image plutôt qu'un texte. */
  enImage: boolean;
  onEnImage: (enImage: boolean) => void;
}

/** Les trois façons d'incliner : la diagonale de la page, droit, ou un angle choisi. */
function inclinaisonDe(angle: number | null): Inclinaison {
  return angle === null ? "diagonale" : angle === 0 ? "droite" : "autre";
}

export default function TamponFiligrane({ actif, onActif, tampon, onTampon, enImage, onEnImage }: Props) {
  const encadre = !enImage && tampon.style === "tampon";

  async function choisirImage() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: t.filtreImage, extensions: ["png", "jpg", "jpeg"] }] });
    if (typeof chemin === "string") onTampon({ image: chemin });
  }

  function changerSource(image: boolean) {
    onEnImage(image);
    onTampon({ ...DEPART[image ? "image" : tampon.style], dessous: false });
    if (image && !tampon.image) void choisirImage();
  }

  function changerInclinaison(inclinaison: Inclinaison) {
    onTampon({ angle: inclinaison === "diagonale" ? null : inclinaison === "droite" ? 0 : encadre ? 8 : 45 });
  }

  return (
    <Paper withBorder p="md" data-tampon>
      <Stack gap="sm">
        <Switch label={<Title order={5}>{t.tampon}</Title>} checked={actif} onChange={(e) => onActif(e.currentTarget.checked)} />
        {actif && (
          <>
            <SegmentedControl
              value={enImage ? "image" : "texte"}
              onChange={(source) => changerSource(source === "image")}
              data={(["texte", "image"] as const).map((value) => ({ value, label: t.sources[value] }))}
              data-source-tampon
            />
            {enImage ? (
              <Stack gap={4}>
                <Group gap="sm">
                  <Button variant="default" leftSection={<IconPhoto size={18} />} onClick={() => void choisirImage()} data-choisir-image-filigrane>
                    {tampon.image ? t.autreImage : t.choisirImage}
                  </Button>
                  {tampon.image && (
                    <Text size="sm" fw={500} style={{ overflowWrap: "anywhere" }}>
                      {nomDe(tampon.image)}
                    </Text>
                  )}
                </Group>
                <Text size="xs" c="dimmed">
                  {t.imageAide}
                </Text>
              </Stack>
            ) : (
              <>
                <TextInput label={t.texte} value={tampon.texte} onChange={(e) => onTampon({ texte: e.currentTarget.value })} />
                <Group gap={6}>
                  {t.suggestions.map((suggestion) => (
                    <Badge key={suggestion} variant={suggestion === tampon.texte ? "filled" : "light"} style={{ cursor: "pointer" }} onClick={() => onTampon({ texte: suggestion })}>
                      {suggestion}
                    </Badge>
                  ))}
                </Group>
                <SegmentedControl
                  value={tampon.style}
                  onChange={(style) => onTampon({ style: style as OptionsTampon["style"], ...DEPART[style as OptionsTampon["style"]], dessous: false })}
                  data={(["filigrane", "tampon"] as const).map((value) => ({ value, label: t.styles[value] }))}
                />
              </>
            )}
            <Group align="flex-start" gap="lg" wrap="nowrap">
              <Stack gap={4}>
                <Text size="sm" fw={500}>
                  {t.emplacement}
                </Text>
                <ChoixEmplacement<Emplacement> rangees={EMPLACEMENTS} valeur={tampon.emplacement} libelles={t.emplacements} onValeur={(emplacement) => onTampon({ emplacement })} />
              </Stack>
              <Stack gap="sm" style={{ flex: 1, minWidth: 0 }}>
                <Stack gap={4}>
                  <Text size="sm" fw={500}>
                    {inclinaisonDe(tampon.angle) === "autre" ? t.valeur(t.inclinaison, t.degres(tampon.angle ?? 0)) : t.inclinaison}
                  </Text>
                  <SegmentedControl
                    size="xs"
                    value={inclinaisonDe(tampon.angle)}
                    onChange={(valeur) => changerInclinaison(valeur as Inclinaison)}
                    data={(Object.keys(t.inclinaisons) as Inclinaison[]).map((value) => ({ value, label: t.inclinaisons[value] }))}
                    data-inclinaison
                  />
                  {inclinaisonDe(tampon.angle) === "autre" && (
                    <Slider
                      min={-90}
                      max={90}
                      step={1}
                      value={tampon.angle ?? 0}
                      onChange={(angle) => onTampon({ angle: angle === 0 ? 1 : angle })}
                      label={t.degres}
                      marks={[{ value: -45 }, { value: 0 }, { value: 45 }]}
                      mt={6}
                      data-angle
                    />
                  )}
                </Stack>
                <Stack gap={4}>
                  <Text size="sm" fw={500}>
                    {t.valeur(t.tailleTampon, t.pourcent(Math.round(tampon.taille * 100)))}
                  </Text>
                  <Slider min={5} max={100} step={5} value={Math.round(tampon.taille * 100)} onChange={(v) => onTampon({ taille: v / 100 })} label={t.pourcent} data-taille-tampon />
                </Stack>
                <Stack gap={4}>
                  <Text size="sm" fw={500}>
                    {t.valeur(t.opacite, t.pourcent(Math.round(tampon.opacite * 100)))}
                  </Text>
                  <Slider min={10} max={100} step={5} value={Math.round(tampon.opacite * 100)} onChange={(v) => onTampon({ opacite: v / 100 })} label={t.pourcent} />
                </Stack>
              </Stack>
            </Group>
            {!enImage && (
              <Stack gap={4}>
                <Text size="sm" fw={500}>
                  {t.couleur}
                </Text>
                <SegmentedControl
                  size="xs"
                  value={tampon.couleur}
                  onChange={(couleur) => onTampon({ couleur: couleur as OptionsTampon["couleur"] })}
                  data={(["gris", "noir", "rouge", "bleu", "vert"] as const).map((value) => ({ value, label: t.couleurs[value] }))}
                />
              </Stack>
            )}
            {!encadre && (
              <Switch label={t.dessous} description={t.dessousAide} checked={tampon.dessous} onChange={(e) => onTampon({ dessous: e.currentTarget.checked })} data-dessous />
            )}
          </>
        )}
      </Stack>
    </Paper>
  );
}
