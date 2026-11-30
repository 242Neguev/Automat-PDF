import { useEffect, useState } from "react";
import { Paper, PasswordInput, SegmentedControl, Stack, Switch, Text, Title } from "@mantine/core";
import { IconLock, IconLockOpen } from "@tabler/icons-react";
import { save } from "@tauri-apps/plugin-dialog";
import { deverrouillerLot, deverrouillerPdf, protegerLot, protegerPdf } from "../../coeur";
import { aCote, nomDe } from "../../donnees/chemins";
import { ajouter } from "../../donnees/lot";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import ChoixPdf from "../commun/ChoixPdf";
import { SuiviLot, useLot } from "../commun/Lot";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";

const t = textes.motDePasse;
const tl = textes.lot;

/**
 * Mot de passe : protéger un PDF (chiffrement AES-256, droits choisis), ou retirer son mot de
 * passe ; à plusieurs PDF, le même travail sur chacun (traitement par lot).
 */
export default function MotDePasse() {
  const [mode, setMode] = useState<"proteger" | "retirer">("proteger");
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [motDePasse, setMotDePasse] = useState("");
  const [confirmation, setConfirmation] = useState("");
  const [proprietaire, setProprietaire] = useState("");
  const [droits, setDroits] = useState({ impression: true, copie: false, modification: false });
  const [actuel, setActuel] = useState("");
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const lot = useLot();
  const seul = fichiers.length === 1 ? fichiers[0] : null;
  const plusieurs = fichiers.length > 1;
  const differents = confirmation !== "" && confirmation !== motDePasse;
  const base = seul ? nomDe(seul).replace(/\.pdf$/i, "") : "";
  const raison = !motDePasse ? t.raisons.motDePasse : !confirmation ? t.raisons.confirmation : differents ? t.raisons.differents : null;
  const options = { motDePasse, proprietaire, ...droits };

  useEffect(() => setCree(null), [seul]);
  useFichiersRecus("motDePasse", (recus) => setFichiers(ajouter([], recus)));

  async function enregistrer(nom: string, action: (sortie: string) => Promise<void>, titre: string) {
    if (!seul) return;
    const sortie = await save({ defaultPath: aCote(seul, nom), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      await action(sortie);
      setCree({ titre, chemin: sortie });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  function proteger() {
    if (plusieurs) void lot.lancer(fichiers, (dossier) => protegerLot(fichiers, options, dossier), (fait) => ({ titre: tl.proteger.cree(fait.crees.length) }));
    else if (seul) void enregistrer(t.nomProtege(base), (sortie) => protegerPdf(seul, options, sortie), t.protege);
  }

  function retirer() {
    if (plusieurs) void lot.lancer(fichiers, (dossier) => deverrouillerLot(fichiers, actuel, dossier), (fait) => ({ titre: tl.liberer.cree(fait.crees.length) }));
    else if (seul) void enregistrer(t.nomLibre(base), (sortie) => deverrouillerPdf(seul, actuel, sortie), t.libere);
  }

  return (
    <Stack gap="md" maw={720}>
      <SegmentedControl value={mode} onChange={(v) => setMode(v as typeof mode)} data={(["proteger", "retirer"] as const).map((value) => ({ value, label: t.modes[value] }))} />
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} bouton={t.choisir} changer={t.autre} />

      {fichiers.length > 0 && mode === "proteger" && (
        <Paper withBorder p="md">
          <Stack gap="sm">
            <PasswordInput label={t.motDePasse} description={plusieurs ? tl.proteger.aide : t.motDePasseAide} value={motDePasse} onChange={(e) => setMotDePasse(e.currentTarget.value)} />
            <PasswordInput label={t.confirmation} value={confirmation} onChange={(e) => setConfirmation(e.currentTarget.value)} error={differents ? t.differents : undefined} />
            <Title order={6} mt="xs">
              {t.droits}
            </Title>
            <Switch label={t.impression} checked={droits.impression} onChange={(e) => setDroits({ ...droits, impression: e.currentTarget.checked })} />
            <Switch label={t.copie} checked={droits.copie} onChange={(e) => setDroits({ ...droits, copie: e.currentTarget.checked })} />
            <Switch label={t.modification} checked={droits.modification} onChange={(e) => setDroits({ ...droits, modification: e.currentTarget.checked })} />
            <PasswordInput label={t.proprietaire} description={t.proprietaireAide} value={proprietaire} onChange={(e) => setProprietaire(e.currentTarget.value)} mt="xs" />
            <BarreAction>
              <Action icone={IconLock} enCours={plusieurs ? lot.enCours : enCours} raison={raison} onClick={proteger}>
                {plusieurs ? tl.proteger.action(fichiers.length) : t.proteger}
              </Action>
            </BarreAction>
          </Stack>
        </Paper>
      )}

      {fichiers.length > 0 && mode === "retirer" && (
        <Paper withBorder p="md">
          <Stack gap="sm">
            <PasswordInput label={t.motDePasseActuel} value={actuel} onChange={(e) => setActuel(e.currentTarget.value)} />
            <Text size="sm" c="dimmed">
              {plusieurs ? tl.liberer.aide : t.retirerAide}
            </Text>
            <BarreAction>
              <Action icone={IconLockOpen} enCours={plusieurs ? lot.enCours : enCours} onClick={retirer}>
                {plusieurs ? tl.liberer.action(fichiers.length) : t.retirer}
              </Action>
            </BarreAction>
          </Stack>
        </Paper>
      )}
      {plusieurs ? <SuiviLot lot={lot} /> : <Resultat cree={cree} onFermer={() => setCree(null)} />}
    </Stack>
  );
}
