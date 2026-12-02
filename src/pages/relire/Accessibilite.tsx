// Accessibilité (1.6.0) : ce qui manque à un PDF pour qu'un lecteur d'écran le lise et qu'on le
// parcoure au clavier, règle par règle (norme PDF/UA), rangé par catégorie : ce qui est à
// corriger, avec ses pages, ses exemples et comment le corriger ; ce qui est à vérifier soi-même.
// Rien n'est modifié.
import { useState } from "react";
import { Alert, Box, Group, Loader, Paper, Stack, Switch, Text, ThemeIcon, Title } from "@mantine/core";
import { IconAlertTriangle, IconCircleCheck, IconCircleMinus, IconCircleX, IconEye } from "@tabler/icons-react";
import { open } from "@tauri-apps/plugin-dialog";
import { verifierAccessibilite, type EtatRegle, type RegleAccessibilite, type VerificationAccessibilite } from "../../coeur";
import { details, parCategorie, resume } from "../../donnees/accessibilite";
import { nomDe } from "../../donnees/chemins";
import { textes } from "../../textes";
import { useFichiersRecus } from "../commun/reception";
import { signalerErreur } from "../commun/signalerErreur";
import { ZoneFichier } from "../commun/ZoneFichier";

const t = textes.accessibilite;

/** L'icône et la couleur de chaque état. */
const ETATS: Record<EtatRegle, { icone: typeof IconCircleCheck; couleur: string }> = {
  reussi: { icone: IconCircleCheck, couleur: "teal" },
  echec: { icone: IconCircleX, couleur: "red" },
  manuel: { icone: IconEye, couleur: "orange" },
  sansObjet: { icone: IconCircleMinus, couleur: "gray" },
};

/** Une règle : son état, ce qu'elle vérifie ; en défaut, ses pages, ses exemples et comment la corriger. */
function LigneRegle({ regle }: { regle: RegleAccessibilite }) {
  const textesRegle = (t.regles as Record<string, { titre: string; aide: string; corriger: string } | undefined>)[regle.cle];
  const { icone: Icone, couleur } = ETATS[regle.etat];
  const conseil = regle.etat === "echec" || regle.etat === "manuel";
  return (
    <Group wrap="nowrap" align="flex-start" gap="sm" data-regle={regle.cle} data-etat={regle.etat}>
      <ThemeIcon variant="light" color={couleur} radius="xl" size={26} aria-hidden>
        <Icone size={17} />
      </ThemeIcon>
      <Box style={{ flex: 1, minWidth: 0 }}>
        <Group justify="space-between" gap="xs" wrap="nowrap" align="baseline">
          <Text size="sm" fw={600}>
            {textesRegle?.titre ?? regle.cle}
          </Text>
          <Text size="xs" fw={500} c={regle.etat === "sansObjet" ? "dimmed" : couleur} style={{ whiteSpace: "nowrap" }}>
            {t.etats[regle.etat]}
          </Text>
        </Group>
        <Text size="sm" c="dimmed">
          {textesRegle?.aide}
        </Text>
        {regle.etat === "echec" &&
          details(regle).map((ligne) => (
            <Text key={ligne} size="sm" mt={2} style={{ overflowWrap: "anywhere" }}>
              {ligne}
            </Text>
          ))}
        {conseil && textesRegle && (
          <Text size="sm" mt={4}>
            <Text span fw={600}>
              {regle.etat === "manuel" ? t.commentVerifier : t.corriger}
              {" : "}
            </Text>
            {textesRegle.corriger}
          </Text>
        )}
      </Box>
    </Group>
  );
}

/** Le rapport d'une vérification : le résumé, puis chaque catégorie et ses règles. */
function Rapport({ verification }: { verification: VerificationAccessibilite }) {
  const [sansObjet, setSansObjet] = useState(false);
  const compte = resume(verification);
  const titre = `${compte.aCorriger > 0 ? t.resume.aCorriger(compte.aCorriger) : t.resume.aucun}${compte.manuels > 0 ? ` ${t.resume.manuels(compte.manuels)}` : ""}`;
  return (
    <Stack gap="md" data-verification-accessibilite>
      <Paper withBorder p="md" data-resume-accessibilite>
        <Group wrap="nowrap" align="flex-start" gap="md">
          <ThemeIcon size={44} radius="xl" variant="light" color={compte.aCorriger > 0 ? "red" : "teal"} aria-hidden>
            {compte.aCorriger > 0 ? <IconAlertTriangle size={24} /> : <IconCircleCheck size={24} />}
          </ThemeIcon>
          <div>
            <Title order={4}>{titre}</Title>
            <Text size="sm" c="dimmed" mt={4}>
              {[t.resume.reussies(compte.reussies), t.resume.explication].filter(Boolean).join(" ")}
            </Text>
          </div>
        </Group>
      </Paper>
      {!verification.balise && (
        <Alert color="orange" icon={<IconAlertTriangle size={18} />} data-non-balise>
          <Text size="sm">{t.nonBalise}</Text>
        </Alert>
      )}
      {parCategorie(verification, sansObjet).map(({ categorie, regles }) => (
        <Paper key={categorie} withBorder p="md" data-categorie={categorie}>
          <Title order={5} mb="sm">
            {t.categories[categorie]}
          </Title>
          <Stack gap="md">
            {regles.map((regle) => (
              <LigneRegle key={regle.cle} regle={regle} />
            ))}
          </Stack>
        </Paper>
      ))}
      {compte.sansObjet > 0 && <Switch label={t.montrerSansObjet(compte.sansObjet)} checked={sansObjet} onChange={(e) => setSansObjet(e.currentTarget.checked)} data-montrer-sans-objet />}
    </Stack>
  );
}

export default function Accessibilite() {
  const [source, setSource] = useState<{ chemin: string; nom: string } | null>(null);
  const [verification, setVerification] = useState<VerificationAccessibilite | null>(null);
  const [lecture, setLecture] = useState(false);

  async function choisir() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin === "string") await verifier(chemin);
  }

  async function verifier(chemin: string) {
    setSource({ chemin, nom: nomDe(chemin) });
    setVerification(null);
    setLecture(true);
    try {
      setVerification(await verifierAccessibilite(chemin));
    } catch (e) {
      setSource(null);
      signalerErreur(e);
    } finally {
      setLecture(false);
    }
  }
  useFichiersRecus("accessibilite", (fichiers) => void verifier(fichiers[0]));

  return (
    <Stack gap="md" maw={820}>
      <ZoneFichier
        fichier={source ? { nom: source.nom, details: verification ? t.pages(verification.pages) : undefined } : null}
        invite={textes.depot.pdf}
        bouton={t.choisir}
        changer={t.autre}
        onChoisir={() => void choisir()}
      />
      {lecture && (
        <Group gap="xs">
          <Loader size="sm" />
          <Text size="sm">{t.lecture}</Text>
        </Group>
      )}
      {verification && <Rapport key={source?.chemin} verification={verification} />}
    </Stack>
  );
}
