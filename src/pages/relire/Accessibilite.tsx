// Accessibilité (1.6.0) : ce qui manque à un PDF pour qu'un lecteur d'écran le lise et qu'on le
// parcoure au clavier, règle par règle (norme PDF/UA), rangé par catégorie : ce qui est à
// corriger, avec ses pages, ses exemples et comment le corriger ; ce qui est à vérifier soi-même.
// Puis le rendre accessible : le baliser d'après son contenu (ou compléter ses balises), décrire
// ses images, donner sa langue et son titre ; le PDF écrit est vérifié à son tour.
import { useEffect, useState, type ReactNode } from "react";
import { Alert, Box, Button, Checkbox, Group, Loader, Paper, Select, Stack, Switch, Text, TextInput, ThemeIcon, Title } from "@mantine/core";
import { IconAccessible, IconAlertTriangle, IconCircleCheck, IconCircleMinus, IconCircleX, IconEye } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  apercuZone,
  preparerAccessibilite,
  rendreAccessible,
  verifierAccessibilite,
  type EtatRegle,
  type ImageADecrire,
  type PreparationAccessibilite,
  type RegleAccessibilite,
  type VerificationAccessibilite,
} from "../../coeur";
import {
  descriptionsEnvoyees,
  details,
  detailsDuBilan,
  langueDeDepart,
  langues,
  langueValable,
  nomAccessible,
  nonDecrites,
  parCategorie,
  resume,
  type Saisie,
} from "../../donnees/accessibilite";
import { aCote, nomDe } from "../../donnees/chemins";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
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

/** L'aperçu d'une image à décrire : sa place sur sa page. */
function ApercuImage({ chemin, image }: { chemin: string; image: ImageADecrire }) {
  const [url, setUrl] = useState<string | null>(null);
  const { x, y, largeur, hauteur } = image.zone;
  useEffect(() => {
    let actuel = true;
    let cree: string | null = null;
    apercuZone(chemin, image.page, { x, y, largeur, hauteur }, 96).then(
      (octets) => {
        if (!actuel) return;
        cree = URL.createObjectURL(new Blob([octets], { type: "image/jpeg" }));
        setUrl(cree);
      },
      () => undefined,
    );
    return () => {
      actuel = false;
      if (cree) URL.revokeObjectURL(cree);
    };
  }, [chemin, image.page, x, y, largeur, hauteur]);
  return (
    <Box w={132} h={96} style={{ display: "flex", alignItems: "center", justifyContent: "center", flex: "none", borderRadius: 8, background: "var(--mantine-color-default-hover)" }}>
      {url ? <img src={url} alt="" style={{ maxWidth: 124, maxHeight: 88, objectFit: "contain", borderRadius: 4 }} /> : <Loader size="xs" color="gray" />}
    </Box>
  );
}

/** Rendre accessible : le titre, la langue, la description des images ; puis le PDF écrit, vérifié. */
function RendreAccessible({ chemin, nom, onFait }: { chemin: string; nom: string; onFait: (chemin: string, verification: VerificationAccessibilite) => void }) {
  const r = t.rendre;
  const [preparation, setPreparation] = useState<PreparationAccessibilite | null>(null);
  const [titre, setTitre] = useState("");
  const [langue, setLangue] = useState("fr-FR");
  const [saisies, setSaisies] = useState<Record<string, Saisie>>({});
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const [apres, setApres] = useState<{ chemin: string; verification: VerificationAccessibilite } | null>(null);

  useEffect(() => {
    let actuel = true;
    setPreparation(null);
    setCree(null);
    setApres(null);
    preparerAccessibilite(chemin).then(
      (lue) => {
        if (!actuel) return;
        setPreparation(lue);
        setTitre(lue.titre);
        setLangue(langueDeDepart(lue.langue));
        setSaisies(Object.fromEntries(lue.images.map((image) => [image.id, { texte: image.alt ?? "", decorative: false }])));
      },
      (e) => actuel && signalerErreur(e),
    );
    return () => {
      actuel = false;
    };
  }, [chemin]);

  if (!preparation) {
    return (
      <Group gap="xs">
        <Loader size="sm" />
        <Text size="sm">{r.lecture}</Text>
      </Group>
    );
  }
  const bloque = preparation.signe ? r.signe : preparation.protege ? r.protege : null;
  const descriptions = descriptionsEnvoyees(preparation.images, saisies, preparation.balise);
  const manquantes = nonDecrites(descriptions);
  const raison = bloque ?? (!titre.trim() ? r.raisonTitre : !langueValable(langue) ? r.raisonLangue : null);
  const saisir = (id: string, modification: Partial<Saisie>) =>
    setSaisies((actuelles) => ({ ...actuelles, [id]: { ...(actuelles[id] ?? { texte: "", decorative: false }), ...modification } }));

  async function rendre() {
    const sortie = await save({ defaultPath: aCote(chemin, nomAccessible(nom)), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    setApres(null);
    try {
      const { bilan, verification } = await rendreAccessible(chemin, { titre: titre.trim(), langue, images: descriptions }, sortie);
      const { details: lignes, attention } = detailsDuBilan(bilan, verification);
      setCree({ titre: r.cree, chemin: sortie, details: lignes, attention });
      setApres({ chemin: sortie, verification });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Paper withBorder p="md" data-rendre-accessible>
      <Stack gap="sm">
        <Title order={4}>{r.titre}</Title>
        {bloque ? (
          <Alert color="orange" icon={<IconAlertTriangle size={18} />} data-rendre-bloque>
            <Text size="sm">{bloque}</Text>
          </Alert>
        ) : (
          <>
            <Text size="sm" c="dimmed">
              {preparation.balise ? r.dejaBalise : r.aBaliser} {r.commun}
            </Text>
            <Group grow align="flex-start" wrap="wrap" gap="md">
              <TextInput label={r.titreDocument} description={r.titreAide} value={titre} onChange={(e) => setTitre(e.currentTarget.value)} miw={240} data-titre-accessible />
              <Select
                label={r.langue}
                description={r.langueAide}
                data={langues(preparation.langue)}
                value={langue}
                onChange={(valeur) => valeur && setLangue(valeur)}
                allowDeselect={false}
                searchable
                miw={220}
                data-langue-accessible
              />
            </Group>
            {preparation.images.length > 0 && (
              <Stack gap="sm" data-images-a-decrire>
                <div>
                  <Text size="sm" fw={600} mt={4}>
                    {r.images(preparation.images.length)}
                  </Text>
                  <Text size="sm" c="dimmed">
                    {r.imagesAide}
                  </Text>
                </div>
                {preparation.images.map((image) => {
                  const saisie = saisies[image.id] ?? { texte: "", decorative: false };
                  return (
                    <Group key={image.id} align="flex-start" wrap="nowrap" gap="md" data-image-a-decrire={image.id}>
                      <ApercuImage chemin={chemin} image={image} />
                      <Stack gap={6} style={{ flex: 1, minWidth: 0 }}>
                        <TextInput
                          label={`${r.description} · ${r.page(image.page + 1)}`}
                          value={saisie.texte}
                          disabled={saisie.decorative}
                          onChange={(e) => saisir(image.id, { texte: e.currentTarget.value })}
                          data-description-image
                        />
                        {!preparation.balise && (
                          <Checkbox label={r.decorative} checked={saisie.decorative} onChange={(e) => saisir(image.id, { decorative: e.currentTarget.checked })} data-decorative />
                        )}
                      </Stack>
                    </Group>
                  );
                })}
                {manquantes > 0 && (
                  <Text size="sm" c="orange" data-non-decrites>
                    {r.nonDecrites(manquantes)}
                  </Text>
                )}
              </Stack>
            )}
            <BarreAction>
              <Action icone={IconAccessible} enCours={enCours} raison={raison} onClick={() => void rendre()}>
                {r.bouton}
              </Action>
            </BarreAction>
          </>
        )}
        <Resultat cree={cree} onFermer={() => setCree(null)} />
        {cree && apres && (
          <Group>
            <Button variant="light" onClick={() => onFait(apres.chemin, apres.verification)} data-voir-rapport>
              {r.voirRapport}
            </Button>
          </Group>
        )}
      </Stack>
    </Paper>
  );
}

/** Le rapport d'une vérification : le résumé, puis chaque catégorie et ses règles. */
function Rapport({ verification, apresResume }: { verification: VerificationAccessibilite; apresResume?: ReactNode }) {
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
      {apresResume}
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
      {verification && source && (
        <Rapport
          key={source.chemin}
          verification={verification}
          apresResume={
            <RendreAccessible
              chemin={source.chemin}
              nom={source.nom}
              onFait={(chemin, nouvelle) => {
                setSource({ chemin, nom: nomDe(chemin) });
                setVerification(nouvelle);
              }}
            />
          }
        />
      )}
    </Stack>
  );
}
