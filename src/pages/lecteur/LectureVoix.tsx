// Lire à voix haute (1.2.0) : la voix de l'ordinateur lit la page, ou jusqu'à la fin du document ;
// le mot prononcé est surligné sur la page, qui suit. Seules les voix de l'ordinateur sont
// proposées : le texte n'est envoyé nulle part. Une page numérisée se lit une fois son texte
// reconnu (le lecteur garde ce texte en mémoire).
import { useCallback, useEffect, useRef, useState } from "react";
import { ActionIcon, Button, Group, Paper, Popover, SegmentedControl, Select, Stack, Text, Tooltip } from "@mantine/core";
import { notifications } from "@mantine/notifications";
import { IconPlayerPause, IconPlayerPlay, IconPlayerStop, IconPlayerTrackNext, IconVolume } from "@tabler/icons-react";
import type { Mot } from "../../coeur";
import { decouper, libelleVoix, motAuCaractere, voixParDefaut, voixProposees, type Phrase } from "../../donnees/lecture";
import { textes } from "../../textes";
import { motsDe } from "./textes";

const t = textes.lecteur.voix;
const CLE_VOIX = "automat-pdf.voix";
const CLE_VITESSE = "automat-pdf.vitesse-voix";
const VITESSES = { lente: 0.8, normale: 1, rapide: 1.3 } as const;
type Vitesse = keyof typeof VITESSES;

/** La lecture en cours : sa page (à partir de 0), le mot prononcé (son rang dans la page), en pause ou non. */
export interface Lecture {
  page: number;
  mot: number | null;
  pause: boolean;
}

/** Une seule voix à la fois, pour tous les onglets : la lecture la plus récente l'emporte. */
let sessionGlobale = 0;
/** Les phrases en train d'être dites : gardées, pour que le navigateur ne les oublie pas en route. */
const enCours = new Set<SpeechSynthesisUtterance>();

function lireReglage(cle: string): string | null {
  try {
    return localStorage.getItem(cle);
  } catch {
    return null;
  }
}

function garderReglage(cle: string, valeur: string) {
  try {
    localStorage.setItem(cle, valeur);
  } catch {
    // Sans stockage : le réglage vaut pour cette fois.
  }
}

const synthese = (): SpeechSynthesis | null => (typeof window !== "undefined" && "speechSynthesis" in window ? window.speechSynthesis : null);

/** Les voix de l'ordinateur, quand le système les donne (parfois un peu après l'ouverture). */
function useVoix(): SpeechSynthesisVoice[] {
  const [voix, setVoix] = useState<SpeechSynthesisVoice[]>(() => voixProposees(synthese()?.getVoices() ?? []));
  useEffect(() => {
    const s = synthese();
    if (!s) return;
    const relire = () => setVoix(voixProposees(s.getVoices()));
    relire();
    s.addEventListener("voiceschanged", relire);
    return () => s.removeEventListener("voiceschanged", relire);
  }, []);
  return voix;
}

/** Dit une phrase ; `onMot` à chaque mot prononcé. Se résout quand elle est dite, ou interrompue. */
function dire(s: SpeechSynthesis, phrase: Phrase, voix: SpeechSynthesisVoice, vitesse: number, onMot: (mot: number) => void): Promise<void> {
  return new Promise((resolve) => {
    const enonce = new SpeechSynthesisUtterance(phrase.texte);
    enonce.voice = voix;
    enonce.lang = voix.lang;
    enonce.rate = vitesse;
    const fin = () => {
      enCours.delete(enonce);
      resolve();
    };
    enonce.onstart = () => {
      const premier = phrase.reperes[0]?.mot;
      if (premier !== undefined) onMot(premier);
    };
    enonce.onboundary = (evenement) => {
      if (evenement.name && evenement.name !== "word") return;
      const mot = motAuCaractere(phrase, evenement.charIndex);
      if (mot !== null) onMot(mot);
    };
    enonce.onend = fin;
    enonce.onerror = fin;
    enCours.add(enonce);
    s.speak(enonce);
  });
}

/** Ce que les commandes et le lecteur savent de la lecture à voix haute. */
export interface ControleVoix {
  voix: SpeechSynthesisVoice[];
  choisie: SpeechSynthesisVoice | null;
  choisirVoix: (nom: string) => void;
  vitesse: Vitesse;
  choisirVitesse: (vitesse: Vitesse) => void;
  lecture: Lecture | null;
  /** Le panneau du bouton (la voix, la vitesse, lire) est ouvert. */
  panneau: boolean;
  ouvrirPanneau: (ouvert: boolean) => void;
  lire: (depart: number, jusquALaFin: boolean) => Promise<void>;
  basculerPause: () => void;
  arreter: () => void;
}

/**
 * La lecture à voix haute d'un document de `nombrePages` pages ; `montrer(page, mot)` fait suivre la
 * page, puis le mot prononcé (null : la page qui commence).
 */
export function useLectureVoix(chemin: string | null, nombrePages: number, montrer: (page: number, mot: Mot | null) => void): ControleVoix {
  const voix = useVoix();
  const [nomVoix, setNomVoix] = useState<string | null>(() => lireReglage(CLE_VOIX));
  const [vitesse, setVitesse] = useState<Vitesse>(() => {
    const gardee = lireReglage(CLE_VITESSE);
    return gardee && gardee in VITESSES ? (gardee as Vitesse) : "normale";
  });
  const [lecture, setLecture] = useState<Lecture | null>(null);
  const [panneau, ouvrirPanneau] = useState(false);
  const session = useRef(-1);
  const montrer_ = useRef(montrer);
  montrer_.current = montrer;
  const choisie = voixParDefaut(voix, nomVoix);

  const arreter = useCallback(() => {
    const s = synthese();
    if (s && session.current >= 0 && session.current === sessionGlobale) {
      sessionGlobale++;
      s.cancel();
      // Arrêtée en pause : la voix reste prête pour la prochaine lecture.
      s.resume();
    }
    session.current = -1;
    setLecture(null);
  }, []);

  // Un autre document, ou le lecteur fermé : la voix se tait.
  useEffect(() => arreter, [chemin, arreter]);

  async function lire(depart: number, jusquALaFin: boolean) {
    const s = synthese();
    if (!s || !chemin || !choisie) return;
    s.cancel();
    s.resume();
    const ma = ++sessionGlobale;
    session.current = ma;
    const encore = () => session.current === ma && sessionGlobale === ma;
    for (let page = depart; page < nombrePages && encore(); page++) {
      setLecture({ page, mot: null, pause: false });
      montrer_.current(page, null);
      let mots: Mot[] = [];
      try {
        mots = await motsDe(chemin, page);
      } catch {
        mots = [];
      }
      const phrases = decouper(mots);
      if (!encore()) return;
      if (phrases.length === 0) notifications.show({ color: "gray", message: t.sansTexte(page + 1), autoClose: 6000 });
      for (const phrase of phrases) {
        if (!encore()) return;
        await dire(s, phrase, choisie, VITESSES[vitesse], (mot) => {
          if (!encore()) return;
          setLecture((avant) => (avant ? { ...avant, mot } : avant));
          montrer_.current(page, mots[mot] ?? null);
        });
      }
      if (!jusquALaFin) break;
    }
    if (encore()) {
      session.current = -1;
      setLecture(null);
    }
  }

  function basculerPause() {
    const s = synthese();
    if (!s || !lecture) return;
    if (lecture.pause) s.resume();
    else s.pause();
    setLecture({ ...lecture, pause: !lecture.pause });
  }

  return {
    voix,
    choisie,
    choisirVoix: (nom) => {
      setNomVoix(nom);
      garderReglage(CLE_VOIX, nom);
    },
    vitesse,
    choisirVitesse: (choix) => {
      setVitesse(choix);
      garderReglage(CLE_VITESSE, choix);
    },
    lecture,
    panneau,
    ouvrirPanneau,
    lire,
    basculerPause,
    arreter,
  };
}

/**
 * Le bouton « Lire à voix haute » de la barre du lecteur : la voix, la vitesse, lire la page ou
 * jusqu'à la fin. Pendant la lecture, il reste allumé ; pause et arrêt sont dans la barre flottante.
 */
export function CommandesVoix({ controle, courante, nombrePages, desactive }: { controle: ControleVoix; courante: number; nombrePages: number; desactive: boolean }) {
  const { lecture, panneau, ouvrirPanneau } = controle;
  const lancer = (jusquALaFin: boolean) => {
    ouvrirPanneau(false);
    void controle.lire(courante, jusquALaFin);
  };
  return (
    <Popover opened={panneau && !desactive} onChange={ouvrirPanneau} position="bottom-end" width={330} withArrow shadow="md">
      <Popover.Target>
        <Tooltip label={lecture ? t.enCours(lecture.page + 1, nombrePages) : t.titre}>
          <ActionIcon
            className="bouton-verre"
            variant={lecture ? "light" : "subtle"}
            color={lecture ? "teal" : "gray"}
            size={36}
            radius="md"
            onClick={() => ouvrirPanneau(!panneau)}
            disabled={desactive}
            aria-label={t.titre}
            data-lire-voix
          >
            <IconVolume size={18} stroke={1.8} />
          </ActionIcon>
        </Tooltip>
      </Popover.Target>
      <Popover.Dropdown data-panneau-voix>
        <Stack gap="sm">
          <Text fw={600} size="sm">
            {t.titre}
          </Text>
          {controle.voix.length === 0 ? (
            <Text size="sm" c="dimmed">
              {t.aucuneVoix}
            </Text>
          ) : (
            <>
              <Select
                label={t.voix}
                data={controle.voix.map((v) => ({ value: v.name, label: libelleVoix(v) }))}
                value={controle.choisie?.name ?? null}
                onChange={(nom) => nom && controle.choisirVoix(nom)}
                allowDeselect={false}
                comboboxProps={{ withinPortal: false }}
                data-voix
              />
              <div>
                <Text size="sm" fw={500} mb={4}>
                  {t.vitesse}
                </Text>
                <SegmentedControl
                  fullWidth
                  size="xs"
                  value={controle.vitesse}
                  onChange={(choix) => controle.choisirVitesse(choix as Vitesse)}
                  data={(["lente", "normale", "rapide"] as const).map((v) => ({ value: v, label: t.vitesses[v] }))}
                />
              </div>
              <Group gap="xs" grow>
                <Button size="xs" leftSection={<IconPlayerPlay size={14} />} onClick={() => lancer(false)} data-lire-page>
                  {t.lirePage}
                </Button>
                <Button size="xs" variant="light" leftSection={<IconPlayerTrackNext size={14} />} onClick={() => lancer(true)} data-lire-fin>
                  {t.lireFin}
                </Button>
              </Group>
            </>
          )}
          <Text size="xs" c="dimmed">
            {t.aide}
          </Text>
        </Stack>
      </Popover.Dropdown>
    </Popover>
  );
}

/**
 * Pendant la lecture : une barre flottante, collée en bas de la zone des pages, quel que soit le
 * défilement — la page lue, pause ou reprise, arrêt.
 */
export function BarreLecture({ controle, nombrePages }: { controle: ControleVoix; nombrePages: number }) {
  const { lecture } = controle;
  if (!lecture) return null;
  return (
    <div className="barre-voix-ancre">
      <Paper withBorder radius="xl" shadow="md" pl="md" pr={6} py={6} className="barre-voix" data-barre-voix>
        <Group gap={8} wrap="nowrap">
          <IconVolume size={18} stroke={1.8} className="barre-voix__icone" />
          <Text size="sm" fw={500} style={{ whiteSpace: "nowrap" }}>
            {t.enCours(lecture.page + 1, nombrePages)}
          </Text>
          <Tooltip label={lecture.pause ? t.reprendre : t.pause}>
            <ActionIcon variant="light" color="teal" radius="xl" size={32} onClick={controle.basculerPause} aria-label={lecture.pause ? t.reprendre : t.pause} data-pause-voix>
              {lecture.pause ? <IconPlayerPlay size={16} stroke={1.8} /> : <IconPlayerPause size={16} stroke={1.8} />}
            </ActionIcon>
          </Tooltip>
          <Tooltip label={t.arreter}>
            <ActionIcon variant="subtle" color="gray" radius="xl" size={32} onClick={controle.arreter} aria-label={t.arreter} data-arreter-voix>
              <IconPlayerStop size={16} stroke={1.8} />
            </ActionIcon>
          </Tooltip>
        </Group>
      </Paper>
    </div>
  );
}
