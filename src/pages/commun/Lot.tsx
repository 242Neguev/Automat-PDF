// Traitement par lot (1.0.0) : le dossier où écrire les PDF, l'avancement PDF par PDF, puis le
// compte rendu : où sont les PDF écrits, ce qu'il faut en savoir, et ceux qui n'ont pas pu l'être.
import { useEffect, useRef, useState } from "react";
import { Alert, List, Progress, Stack, Text } from "@mantine/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import type { Conversions } from "../../coeur";
import { partFaite, type Avancement } from "../../donnees/avancement";
import { dossierDe, nomDe } from "../../donnees/chemins";
import { textes } from "../../textes";
import Resultat, { type Cree } from "./Resultat";
import { signalerErreur } from "./signalerErreur";

const t = textes.lot;

/** Le compte rendu d'un lot : les PDF écrits (le seul, ou leur dossier), et ceux en échec (« nom : raison »). */
interface CompteRendu {
  cree: Cree | null;
  echecs: string[];
}

/** Ce qu'on dit d'un lot fait : son titre, ce qu'il faut en savoir, et s'il faut y regarder de près. */
export interface Bilan {
  titre: string;
  details?: string[];
  attention?: boolean;
}

/** Un traitement par lot : le lancer, suivre son avancement, lire son compte rendu. */
export function useLot() {
  const [enCours, setEnCours] = useState(false);
  const [avancement, setAvancement] = useState<Avancement | null>(null);
  const [compteRendu, setCompteRendu] = useState<CompteRendu | null>(null);
  // Les conversions annoncent leur avancement par le même événement : seul le lot en cours l'écoute.
  const actif = useRef(false);

  useEffect(() => {
    const arret = listen<Avancement>("progression-conversion", (evenement) => {
      if (actif.current) setAvancement(evenement.payload);
    }).catch(() => () => {});
    return () => void arret.then((arreter) => arreter());
  }, []);

  /**
   * Demande le dossier où écrire les PDF (celui du premier, d'office), fait le travail, puis en
   * donne le compte rendu ; rend ce qu'il a fait (null : abandonné, ou en erreur).
   */
  async function lancer<T extends Conversions>(fichiers: string[], travail: (dossier: string) => Promise<T>, bilan: (fait: T) => Bilan): Promise<T | null> {
    const dossier = await open({ directory: true, multiple: false, title: t.dossierSortie, defaultPath: dossierDe(fichiers[0] ?? "") || undefined });
    if (typeof dossier !== "string") return null;
    actif.current = true;
    setEnCours(true);
    setAvancement(null);
    setCompteRendu(null);
    try {
      const fait = await travail(dossier);
      const { titre, details, attention } = bilan(fait);
      const cree: Cree | null =
        fait.crees.length === 0
          ? null
          : fait.crees.length === 1
            ? { titre, chemin: fait.crees[0], details, attention }
            : { titre, chemin: dossier, dossier: true, details, attention };
      setCompteRendu({ cree, echecs: fait.echecs.map((echec) => t.echec(nomDe(fichiers[echec.rang] ?? ""), echec.message)) });
      return fait;
    } catch (e) {
      signalerErreur(e);
      return null;
    } finally {
      actif.current = false;
      setEnCours(false);
      setAvancement(null);
    }
  }

  return { enCours, avancement, compteRendu, oublier: () => setCompteRendu(null), lancer };
}

/** L'avancement d'un lot, puis son compte rendu. */
export function SuiviLot({ lot }: { lot: ReturnType<typeof useLot> }) {
  const { enCours, avancement, compteRendu } = lot;
  return (
    <Stack gap="sm">
      {enCours && avancement && (
        <div data-avancement-lot>
          <Progress value={100 * partFaite(avancement)} />
          <Text size="sm" c="dimmed" mt={4}>
            {t.avancement(avancement[0], avancement[1])}
          </Text>
        </div>
      )}
      {compteRendu?.cree && <Resultat cree={compteRendu.cree} onFermer={lot.oublier} />}
      {compteRendu && compteRendu.echecs.length > 0 && (
        <Alert color="red" title={t.echecs(compteRendu.echecs.length)} data-echecs-lot>
          <List size="sm" spacing={2}>
            {compteRendu.echecs.map((ligne, rang) => (
              <List.Item key={rang} style={{ overflowWrap: "anywhere" }}>
                {ligne}
              </List.Item>
            ))}
          </List>
        </Alert>
      )}
    </Stack>
  );
}
