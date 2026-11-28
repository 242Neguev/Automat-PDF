// Informations cachées : ce qu'un PDF garde en plus de ce que montrent ses pages (auteur, logiciel,
// pièces jointes, scripts, calques masqués, anciennes versions…), montré, puis retiré avant de
// l'envoyer. Le PDF nettoyé est enregistré à côté ; l'original n'est pas modifié.
import { useState } from "react";
import { Alert, Box, Checkbox, Group, List, Loader, Paper, Stack, Text, Title } from "@mantine/core";
import { IconAlertTriangle, IconHistory, IconSpyOff } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { inventaireInformations, retirerInformations, type ChoixInformations, type InventaireInformations } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { aFaire, bilan, choixDeDepart, nombre, nomNettoye, presentes, type Sorte } from "../../donnees/informations";
import { formaterTaille } from "../../donnees/tailles";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { ZoneFichier } from "../commun/ZoneFichier";

const t = textes.informationsCachees;
/** Lignes de détail montrées au plus, par sorte. */
const DETAILS_MAX = 12;
/** Les sortes dont on montre le nombre : les autres se lisent dans leur détail. */
const COMPTEES: ReadonlySet<Sorte> = new Set<Sorte>(["piecesJointes", "scripts", "calquesMasques", "commentaires", "liensInternet", "signets"]);

/** Le détail d'une sorte : les champs des informations, les pièces jointes, les noms des calques. */
function Details({ inventaire, sorte }: { inventaire: InventaireInformations; sorte: Sorte }) {
  const lignes =
    sorte === "informations"
      ? [
          ...inventaire.informations.map((information) => `${information.champ} : ${information.valeur}`),
          ...(inventaire.auteursCommentaires.length > 0 ? [t.auteursCommentaires(inventaire.auteursCommentaires)] : []),
          ...(inventaire.metadonnees > 0 ? [t.metadonnees(inventaire.metadonnees)] : []),
        ]
      : sorte === "piecesJointes"
        ? inventaire.piecesJointes.map((piece) => (piece.taille === null ? piece.nom : `${piece.nom} · ${formaterTaille(piece.taille)}`))
        : sorte === "calquesMasques"
          ? inventaire.calquesMasques
          : [];
  if (lignes.length === 0) return null;
  return (
    <List size="sm" spacing={2} c="dimmed" mt={4} data-details={sorte}>
      {lignes.slice(0, DETAILS_MAX).map((ligne, i) => (
        <List.Item key={i} style={{ overflowWrap: "anywhere" }}>
          {ligne}
        </List.Item>
      ))}
      {lignes.length > DETAILS_MAX && <List.Item>{t.etAutres(lignes.length - DETAILS_MAX)}</List.Item>}
    </List>
  );
}

/** Informations cachées : les voir, puis les retirer. */
export default function InformationsCachees() {
  const [source, setSource] = useState<{ chemin: string; nom: string } | null>(null);
  const [inventaire, setInventaire] = useState<InventaireInformations | null>(null);
  const [choix, setChoix] = useState<ChoixInformations | null>(null);
  const [lecture, setLecture] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const sortes = inventaire ? presentes(inventaire) : [];
  const raison = inventaire && choix && !aFaire(inventaire, choix) ? (sortes.length === 0 ? t.rienAFaire : t.raison) : null;

  async function choisir() {
    const chemin = await open({ multiple: false, directory: false, filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (typeof chemin === "string") await ouvrir(chemin);
  }

  async function ouvrir(chemin: string) {
    setSource({ chemin, nom: nomDe(chemin) });
    setInventaire(null);
    setChoix(null);
    setCree(null);
    setLecture(true);
    try {
      const lu = await inventaireInformations(chemin);
      setInventaire(lu);
      setChoix(choixDeDepart(lu));
    } catch (e) {
      setSource(null);
      signalerErreur(e);
    } finally {
      setLecture(false);
    }
  }
  useFichiersRecus("informationsCachees", (fichiers) => void ouvrir(fichiers[0]));

  async function creer() {
    if (!source || !inventaire || !choix) return;
    const sortie = await save({ defaultPath: aCote(source.chemin, nomNettoye(source.nom)), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      const { apres, calquesRestants } = await retirerInformations(source.chemin, choix, sortie);
      const { retirees, restantes, versions } = bilan(inventaire, apres, choix);
      // Un calque mêlé au texte reste (et le dit) ; une autre sorte choisie qui resterait est signalée.
      const autresRestantes = restantes.filter((restante) => restante.sorte !== "calquesMasques");
      const details = [
        ...retirees.map((retiree) => t.retirees[retiree.sorte](retiree.nombre)),
        ...(versions > 0 ? [t.versionsEffacees(versions)] : []),
        ...(calquesRestants.length > 0 ? [t.calquesRestants(calquesRestants)] : []),
        ...(autresRestantes.length > 0 ? [t.restes(autresRestantes.map((restante) => t.sortes[restante.sorte].nom).join(", "))] : []),
      ];
      setCree({
        titre: t.cree,
        chemin: sortie,
        details: details.length > 0 ? details : [t.reecrit],
        attention: calquesRestants.length > 0 || autresRestantes.length > 0,
      });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  return (
    <Stack gap="md" maw={720}>
      <ZoneFichier fichier={source} invite={textes.depot.pdf} bouton={t.choisir} changer={t.autre} onChoisir={() => void choisir()} />

      {lecture && (
        <Group gap="xs">
          <Loader size="sm" />
          <Text size="sm">{t.lecture}</Text>
        </Group>
      )}

      {inventaire && choix && (
        <>
          <Paper withBorder p="md" data-informations-cachees>
            <Stack gap="sm">
              <Title order={5}>{t.titre}</Title>
              <Text size="sm" c={sortes.length === 0 ? undefined : "dimmed"}>
                {sortes.length === 0 ? t.rien : t.aide}
              </Text>
              {sortes.map((sorte) => (
                <Box key={sorte}>
                  <Checkbox
                    label={COMPTEES.has(sorte) ? t.compte(t.sortes[sorte].nom, nombre(inventaire, sorte)) : t.sortes[sorte].nom}
                    description={t.sortes[sorte].aide}
                    checked={choix[sorte]}
                    onChange={(e) => setChoix({ ...choix, [sorte]: e.currentTarget.checked })}
                    data-sorte={sorte}
                  />
                  <Box pl={32}>
                    <Details inventaire={inventaire} sorte={sorte} />
                  </Box>
                </Box>
              ))}
              {inventaire.versions > 1 && (
                <Alert color="blue" variant="light" icon={<IconHistory size={18} />} p="xs" data-versions>
                  <Text size="sm">{t.versions(inventaire.versions)}</Text>
                </Alert>
              )}
              {inventaire.signe && (
                <Alert color="yellow" variant="light" icon={<IconAlertTriangle size={18} />} p="xs" data-signe>
                  <Text size="sm">{t.signe}</Text>
                </Alert>
              )}
            </Stack>
          </Paper>
          <BarreAction>
            <Action icone={IconSpyOff} enCours={enCours} raison={raison} onClick={() => void creer()}>
              {t.creer}
            </Action>
          </BarreAction>
          <Resultat cree={cree} onFermer={() => setCree(null)} />
        </>
      )}
    </Stack>
  );
}
