import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { Alert, Badge, Box, Button, Group, Loader, Paper, PasswordInput, SegmentedControl, Select, Stack, Switch, Text, TextInput, Title } from "@mantine/core";
import { IconAlertTriangle, IconCertificate, IconFileCertificate, IconKey, IconRefresh } from "@tabler/icons-react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { certificatsSysteme, formulairePdf, lireCertificat, pagesPdf, signaturesGardees, signerAvecCertificat, signerLot, type CertificatChoisi, type CertificatSysteme, type FormatPage, type InfosCertificat, type OptionsSignature } from "../../coeur";
import type { Trace } from "../../donnees/annotations";
import { nomCertifie, nomSigne } from "../../donnees/annotations";
import { agrandir, dateAffichee, dateCourte, deplacer, libelleCertificat, PLACE_PAR_DEFAUT, type Place } from "../../donnees/certificat";
import { aCote, nomDe } from "../../donnees/chemins";
import { ajouter } from "../../donnees/lot";
import { chemin as cheminTrait, lireSignatures } from "../../donnees/signature";
import { textes } from "../../textes";
import Action from "../commun/Action";
import BarreAction from "../commun/BarreAction";
import ChoixPdf from "../commun/ChoixPdf";
import { SuiviLot, useLot } from "../commun/Lot";
import { useFichiersRecus } from "../commun/reception";
import Resultat, { type Cree } from "../commun/Resultat";
import { signalerErreur } from "../commun/signalerErreur";
import { imagePage } from "../commun/vignettes";

const t = textes.certificat;
/** Le dernier certificat choisi (son fichier, jamais son mot de passe). */
const CLE_CERTIFICAT = "automat-pdf.certificat";
/** D'où vient le certificat (« systeme » ou « fichier »), et le dernier certificat de l'ordinateur choisi (son empreinte). */
const CLE_SOURCE = "automat-pdf.certificat-source";
const CLE_EMPREINTE = "automat-pdf.certificat-systeme";
const LARGEUR = 380;

function lireLocal(cle: string): string | null {
  try {
    return localStorage.getItem(cle);
  } catch {
    return null;
  }
}

function ecrireLocal(cle: string, valeur: string) {
  try {
    localStorage.setItem(cle, valeur);
  } catch {
    // gardé pour cette fois seulement
  }
}

/** Une longueur en points du PDF bornée, comme le cœur (signer.rs, `apparence`), en pixels de l'aperçu. */
const borneePx = (points: number, min: number, max: number, echelle: number) => Math.min(Math.max(points, min), max) * echelle;

/**
 * La signature visible comme le cœur la dessine (signer.rs, `apparence`) : la signature manuscrite
 * (ou le nom) dans la partie gauche, les lignes de détails à droite. `echelle` : pixels par point.
 */
function ApercuSignature({ l, h, echelle, nom, trace, details }: { l: number; h: number; echelle: number; nom: string; trace: Trace | null; details: string[] }) {
  const marge = borneePx((h / echelle) * 0.08, 1, 6, echelle);
  const gauche = l * 0.42;
  const zone = { l: Math.max(gauche - 2 * marge, 1), h: Math.max(h - 2 * marge, 1) };
  const taille = borneePx((zone.h / echelle) / (1.2 * Math.max(details.length, 1)), 3, 10, echelle);
  const mots = nom.split(/\s+/).filter(Boolean);
  const lignesNom = mots.length >= 2 && nom.length * 0.5 * (zone.h * 0.32) > zone.l ? [mots.slice(0, Math.ceil(mots.length / 2)).join(" "), mots.slice(Math.ceil(mots.length / 2)).join(" ")] : [nom];
  const plusLongue = Math.max(...lignesNom.map((ligne) => ligne.length), 1);
  const tailleNom = Math.min(zone.l / (plusLongue * 0.5), zone.h / (1.15 * lignesNom.length), 28 * echelle);
  return (
    <>
      {trace ? (
        <svg className="place-signature__dessin" style={{ left: marge, top: marge, width: zone.l, height: zone.h }} viewBox={`0 0 ${trace.proportion} 1`} preserveAspectRatio="xMidYMid meet" aria-hidden>
          {trace.traits.map((trait, rang) => (
            <path key={rang} d={cheminTrait(trait, trace.proportion, 1)} stroke="#142e73" strokeWidth={trace.epaisseur} strokeLinecap="round" strokeLinejoin="round" fill="none" />
          ))}
        </svg>
      ) : (
        <span className="place-signature__nom" style={{ left: marge, width: zone.l, fontSize: tailleNom }}>
          {lignesNom.map((ligne, rang) => (
            <span key={rang}>{ligne}</span>
          ))}
        </span>
      )}
      <span className="place-signature__texte" style={{ left: gauche + marge, top: marge, right: marge, fontSize: taille }}>
        {details.map((ligne, rang) => (
          <span key={rang}>{ligne}</span>
        ))}
      </span>
    </>
  );
}

/** La page, et la place de la signature visible : glisser pour la déplacer, la poignée pour sa taille, les flèches. */
function PlacementSignature({
  chemin: fichier,
  page,
  largeurPage,
  place,
  nom,
  trace,
  details,
  onPlace,
}: {
  chemin: string;
  page: number;
  /** La largeur de la page, en points du PDF. */
  largeurPage: number;
  place: Place;
  nom: string;
  trace: Trace | null;
  details: string[];
  onPlace: (place: Place) => void;
}) {
  const [fond, setFond] = useState<string | null>(null);
  const [hauteur, setHauteur] = useState<number | null>(null);
  const geste = useRef<{ sorte: "deplacer" | "taille"; x: number; y: number; depart: Place } | null>(null);

  useEffect(() => {
    let actuel = true;
    setFond(null);
    imagePage(fichier, page, LARGEUR * 2).then((adresse) => actuel && setFond(adresse), signalerErreur);
    return () => {
      actuel = false;
    };
  }, [fichier, page]);

  function debut(sorte: "deplacer" | "taille", evenement: PointerEvent) {
    evenement.preventDefault();
    evenement.stopPropagation();
    (evenement.currentTarget as Element).setPointerCapture(evenement.pointerId);
    geste.current = { sorte, x: evenement.clientX, y: evenement.clientY, depart: place };
  }

  function mouvement(evenement: PointerEvent) {
    const enCours = geste.current;
    if (!enCours || !hauteur) return;
    const dx = (evenement.clientX - enCours.x) / LARGEUR;
    const dy = (evenement.clientY - enCours.y) / hauteur;
    onPlace(enCours.sorte === "deplacer" ? deplacer(enCours.depart, dx, dy) : agrandir(enCours.depart, dx, dy));
  }

  function clavier(evenement: KeyboardEvent) {
    const pas = evenement.shiftKey ? 0.02 : 0.005;
    const decalages: Record<string, [number, number]> = { ArrowLeft: [-pas, 0], ArrowRight: [pas, 0], ArrowUp: [0, -pas], ArrowDown: [0, pas] };
    const decalage = decalages[evenement.key];
    if (!decalage) return;
    evenement.preventDefault();
    onPlace(deplacer(place, decalage[0], decalage[1]));
  }

  return (
    <Box pos="relative" w={LARGEUR} h={hauteur ?? LARGEUR * 1.414} style={{ boxShadow: "var(--automat-ombre-page)", background: "white", flexShrink: 0 }}>
      {fond ? (
        <img src={fond} width={LARGEUR} alt="" draggable={false} onLoad={(e) => setHauteur((LARGEUR * e.currentTarget.naturalHeight) / e.currentTarget.naturalWidth)} style={{ display: "block" }} />
      ) : (
        <Loader size="sm" color="gray" pos="absolute" top="45%" left="47%" />
      )}
      {hauteur && (
        <Box
          className="place-signature"
          data-place-signature
          tabIndex={0}
          aria-label={t.placer}
          pos="absolute"
          left={place.x * LARGEUR}
          top={place.y * hauteur}
          w={place.largeur * LARGEUR}
          h={place.hauteur * hauteur}
          onPointerDown={(e) => debut("deplacer", e)}
          onPointerMove={mouvement}
          onPointerUp={() => (geste.current = null)}
          onKeyDown={clavier}
        >
          <ApercuSignature l={place.largeur * LARGEUR} h={place.hauteur * hauteur} echelle={LARGEUR / Math.max(largeurPage, 1)} nom={nom} trace={trace} details={details} />
          <Box
            className="place-signature__poignee"
            data-poignee
            aria-label={t.redimensionner}
            onPointerDown={(e) => debut("taille", e)}
            onPointerMove={mouvement}
            onPointerUp={() => (geste.current = null)}
          />
        </Box>
      )}
    </Box>
  );
}

/** Ce que dit le certificat ouvert : son titulaire, son autorité, sa validité. */
function CarteCertificat({ infos }: { infos: InfosCertificat }) {
  return (
    <Stack gap={4} data-certificat-ouvert>
      <Group gap="xs">
        <IconCertificate size={18} stroke={1.8} />
        <Text fw={700}>{infos.nom}</Text>
        {infos.organisation && (
          <Text size="sm" c="dimmed">
            {infos.organisation}
          </Text>
        )}
      </Group>
      <Text size="sm" c="dimmed">
        {t.emisPar(infos.emetteur ?? "?")} · {t.valable(dateCourte(infos.debut), dateCourte(infos.fin))} · {infos.cle}
      </Text>
      {infos.expire && (
        <Badge color="red" variant="light">
          {t.expire}
        </Badge>
      )}
      {infos.pasEncoreValable && (
        <Badge color="orange" variant="light">
          {t.pasEncore}
        </Badge>
      )}
      {infos.autosigne && (
        <Text size="xs" c="orange" data-autosigne>
          {t.autosigne}
        </Text>
      )}
    </Stack>
  );
}

/**
 * Signer avec un certificat (1.0.0) : une signature numérique (PAdES), visible ou non, que
 * vérifient tous les lecteurs de PDF ; un PDF, ou plusieurs d'un coup (des bulletins de paie).
 */
export default function SignerCertificat() {
  const [fichiers, setFichiers] = useState<string[]>([]);
  const [source, setSource] = useState<"systeme" | "fichier">(() => (lireLocal(CLE_SOURCE) === "systeme" ? "systeme" : "fichier"));
  const [systeme, setSysteme] = useState<CertificatSysteme[] | null>(null);
  const [erreurSysteme, setErreurSysteme] = useState<string | null>(null);
  const [empreinte, setEmpreinte] = useState<string | null>(() => lireLocal(CLE_EMPREINTE));
  const [chemin, setChemin] = useState<string | null>(() => lireLocal(CLE_CERTIFICAT));
  const [motDePasse, setMotDePasse] = useState("");
  const [infosFichier, setInfosFichier] = useState<InfosCertificat | null>(null);
  const [ouverture, setOuverture] = useState(false);
  const [erreur, setErreur] = useState<string | null>(null);
  const [mode, setMode] = useState<"visible" | "invisible" | "champ">("visible");
  const [derniere, setDerniere] = useState(true);
  const [place, setPlace] = useState<Place>(PLACE_PAR_DEFAUT);
  const [formats, setFormats] = useState<FormatPage[]>([]);
  const [champs, setChamps] = useState<string[]>([]);
  const [champ, setChamp] = useState<string | null>(null);
  const [motif, setMotif] = useState("");
  const [lieu, setLieu] = useState("");
  const [trace, setTrace] = useState<Trace | null>(null);
  const [manuscrite, setManuscrite] = useState(true);
  const [horodatage, setHorodatage] = useState(false);
  const [ltv, setLtv] = useState(false);
  const [certifier, setCertifier] = useState(false);
  const [niveau, setNiveau] = useState<1 | 2 | 3>(2);
  const [dejaSigne, setDejaSigne] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const [cree, setCree] = useState<Cree | null>(null);
  const lot = useLot();
  const premier = fichiers[0] ?? null;
  const plusieurs = fichiers.length > 1;
  // Une certification n'est que la première signature : pas sur un PDF déjà signé (en lot, chaque PDF le dit).
  const certificationPossible = !(dejaSigne && !plusieurs);

  useFichiersRecus("certificat", (recus) => setFichiers(ajouter([], recus)));
  // Les certificats de l'ordinateur (1.1.0) : la première fois, ils sont proposés s'il y en a.
  useEffect(() => {
    void chercherSysteme(lireLocal(CLE_SOURCE) === null);
  }, []);
  useEffect(() => setCree(null), [premier]);
  // La signature manuscrite gardée (0.7.0), à montrer dans la signature visible.
  useEffect(() => {
    signaturesGardees().then(
      (contenu) => setTrace(lireSignatures(contenu).signature?.trace ?? null),
      () => setTrace(null),
    );
  }, []);
  // Le premier PDF : ses pages (l'aperçu), et ses champs de signature vides.
  useEffect(() => {
    setChamps([]);
    setFormats([]);
    if (!premier) return;
    let actuel = true;
    pagesPdf(premier).then(
      (lus) => actuel && setFormats(lus),
      () => undefined,
    );
    formulairePdf(premier).then(
      (formulaire) => {
        if (!actuel) return;
        const vides = formulaire.champs.filter((c) => c.sorte === "signature" && !c.signe).map((c) => c.nom);
        setChamps(vides);
        setDejaSigne(formulaire.champs.some((c) => c.sorte === "signature" && c.signe));
        setChamp(vides[0] ?? null);
        setMode((avant) => (vides.length > 0 ? "champ" : avant === "champ" ? "visible" : avant));
      },
      () => undefined,
    );
    return () => {
      actuel = false;
    };
  }, [premier]);

  async function chercherSysteme(proposer = false) {
    setSysteme(null);
    setErreurSysteme(null);
    try {
      const liste = await certificatsSysteme();
      setSysteme(liste);
      if (liste.length === 1) setEmpreinte(liste[0].empreinte);
      if (proposer && liste.length > 0) setSource("systeme");
    } catch (e) {
      setSysteme([]);
      setErreurSysteme((e as { message?: string })?.message ?? String(e));
    }
  }

  function changerSource(valeur: string) {
    const choisie = valeur === "systeme" ? "systeme" : "fichier";
    setSource(choisie);
    ecrireLocal(CLE_SOURCE, choisie);
  }

  function choisirSysteme(valeur: string | null) {
    setEmpreinte(valeur);
    if (valeur) ecrireLocal(CLE_EMPREINTE, valeur);
  }

  async function choisirCertificat() {
    const choisi = await open({ multiple: false, directory: false, filters: [{ name: t.filtre, extensions: ["p12", "pfx"] }] });
    if (typeof choisi !== "string") return;
    setChemin(choisi);
    ecrireLocal(CLE_CERTIFICAT, choisi);
    setInfosFichier(null);
    setMotDePasse("");
    setErreur(null);
  }

  async function ouvrirCertificat() {
    if (!chemin) return;
    setOuverture(true);
    setErreur(null);
    try {
      setInfosFichier(await lireCertificat(chemin, motDePasse));
    } catch (e) {
      setInfosFichier(null);
      setErreur((e as { message?: string })?.message ?? String(e));
    } finally {
      setOuverture(false);
    }
  }

  const choisiSysteme = systeme?.find((c) => c.empreinte === empreinte) ?? null;
  const infos: InfosCertificat | null = source === "systeme" ? choisiSysteme : infosFichier;
  const certificat = (): CertificatChoisi | null =>
    source === "systeme" ? (choisiSysteme ? { source: "systeme", empreinte: choisiSysteme.empreinte } : null) : chemin ? { source: "fichier", chemin, motDePasse } : null;
  // La validation à long terme (1.1.0) : si le certificat dit où vérifier sa révocation ; elle demande l'horodatage.
  const ltvPossible = infos?.revocation === true;
  const ltvActif = ltv && ltvPossible;
  const horodate = horodatage || ltvActif;
  const options = (): OptionsSignature => ({
    place: mode === "visible" ? { page: derniere ? -1 : 0, ...place } : null,
    champ: mode === "champ" ? champ : null,
    motif,
    lieu,
    trace: manuscrite ? trace : null,
    dateAffichee: dateAffichee(new Date()),
    horodatage: horodate,
    certification: certifier && certificationPossible ? niveau : null,
    ltv: ltvActif,
  });

  async function signer() {
    const choisi = certificat();
    if (!choisi || !premier) return;
    const certifie = certifier && certificationPossible;
    if (plusieurs) {
      void lot.lancer(fichiers, (dossier) => signerLot(fichiers, choisi, options(), dossier), (fait) => ({ titre: (certifie ? t.lotCertifie : t.lot)(fait.crees.length) }));
      return;
    }
    const sortie = await save({ defaultPath: aCote(premier, (certifie ? nomCertifie : nomSigne)(nomDe(premier))), filters: [{ name: textes.pdf.filtre, extensions: ["pdf"] }] });
    if (!sortie) return;
    setEnCours(true);
    setCree(null);
    try {
      await signerAvecCertificat(premier, sortie, choisi, options());
      setCree({ titre: certifie ? t.certifie : t.signe, chemin: sortie, details: [certifie ? t.certifieDetail : ltvActif ? t.signeLtv : horodate ? t.signeHorodate : t.signeDetail] });
    } catch (e) {
      signalerErreur(e);
    } finally {
      setEnCours(false);
    }
  }

  const raison = !infos ? (source === "systeme" ? t.raisons.systeme : t.raisons.certificat) : infos.expire ? t.raisons.expire : infos.pasEncoreValable ? t.raisons.pasEncore : mode === "champ" && !champ ? t.raisons.champ : null;
  const pagePreview = derniere ? Math.max(0, formats.length - 1) : 0;
  const nomSignataire = infos?.nom ?? t.signataire;
  const details = [certifier && certificationPossible ? t.apercuCertifie : t.apercu, nomSignataire, t.apercuDate(dateAffichee(new Date())), ...(motif.trim() ? [t.apercuMotif(motif.trim())] : []), ...(lieu.trim() ? [t.apercuLieu(lieu.trim())] : [])];

  return (
    <Stack gap="md" maw={980}>
      <ChoixPdf fichiers={fichiers} onFichiers={setFichiers} bouton={t.choisirPdf} changer={t.autrePdf} />
      {fichiers.length > 0 && (
        <>
          <Paper withBorder p="md">
            <Stack gap="sm">
              <Title order={5}>{t.certificat}</Title>
              <SegmentedControl
                value={source}
                onChange={changerSource}
                data={[
                  { value: "systeme", label: t.sources.systeme(systeme?.length ?? null) },
                  { value: "fichier", label: t.sources.fichier },
                ]}
                data-source-certificat
              />
              {source === "systeme" ? (
                <>
                  {systeme === null ? (
                    <Group gap="xs">
                      <Loader size="xs" />
                      <Text size="sm" c="dimmed">
                        {t.recherche}
                      </Text>
                    </Group>
                  ) : systeme.length === 0 ? (
                    <Text size="sm" c="dimmed" data-aucun-certificat>
                      {erreurSysteme ?? t.aucunSysteme}
                    </Text>
                  ) : (
                    <Select
                      label={t.certificatSysteme}
                      placeholder={t.choisirDansLaListe}
                      data={systeme.map((c) => ({ value: c.empreinte, label: libelleCertificat(c) }))}
                      value={choisiSysteme?.empreinte ?? null}
                      onChange={choisirSysteme}
                      allowDeselect={false}
                      data-liste-certificats
                    />
                  )}
                  <Group gap="sm" wrap="nowrap" align="flex-start">
                    <Button variant="subtle" size="xs" leftSection={<IconRefresh size={14} />} onClick={() => void chercherSysteme()} data-actualiser-certificats>
                      {t.actualiser}
                    </Button>
                    <Text size="xs" c="dimmed" pt={4}>
                      {t.systemeAide}
                    </Text>
                  </Group>
                  {choisiSysteme && <CarteCertificat infos={choisiSysteme} />}
                </>
              ) : (
                <>
                  <Group gap="sm" align="flex-end" wrap="wrap">
                    <Button variant="light" leftSection={<IconFileCertificate size={17} />} onClick={() => void choisirCertificat()} data-choisir-certificat>
                      {chemin ? t.autreCertificat : t.choisirCertificat}
                    </Button>
                    {chemin && (
                      <Text size="sm" style={{ overflowWrap: "anywhere" }} data-fichier-certificat>
                        {nomDe(chemin)}
                      </Text>
                    )}
                  </Group>
                  {chemin && !infosFichier && (
                    <Group gap="sm" align="flex-end" wrap="nowrap">
                      <PasswordInput
                        label={t.motDePasse}
                        description={t.motDePasseAide}
                        value={motDePasse}
                        onChange={(e) => setMotDePasse(e.currentTarget.value)}
                        onKeyDown={(e) => e.key === "Enter" && void ouvrirCertificat()}
                        error={erreur ?? undefined}
                        style={{ flex: 1 }}
                        data-mot-de-passe-certificat
                      />
                      <Button leftSection={<IconKey size={16} />} loading={ouverture} onClick={() => void ouvrirCertificat()} data-ouvrir-certificat>
                        {t.ouvrir}
                      </Button>
                    </Group>
                  )}
                  {infosFichier && <CarteCertificat infos={infosFichier} />}
                  {!chemin && (
                    <Text size="sm" c="dimmed">
                      {t.sansCertificat}
                    </Text>
                  )}
                </>
              )}
            </Stack>
          </Paper>

          <Paper withBorder p="md">
            <Group align="flex-start" gap="lg" wrap="wrap">
              <Stack gap="sm" style={{ flex: "1 1 320px", minWidth: 280 }}>
                <Title order={5}>{t.signature}</Title>
                <SegmentedControl
                  value={mode}
                  onChange={(valeur) => setMode(valeur as typeof mode)}
                  data={[
                    { value: "visible", label: t.modes.visible },
                    ...(champs.length > 0 ? [{ value: "champ", label: t.modes.champ }] : []),
                    { value: "invisible", label: t.modes.invisible },
                  ]}
                />
                {mode === "visible" && (
                  <>
                    <SegmentedControl
                      size="xs"
                      value={derniere ? "derniere" : "premiere"}
                      onChange={(valeur) => setDerniere(valeur === "derniere")}
                      data={[
                        { value: "premiere", label: t.premierePage },
                        { value: "derniere", label: t.dernierePage },
                      ]}
                    />
                    <Text size="xs" c="dimmed">
                      {plusieurs ? t.placeLot : t.placeAide}
                    </Text>
                    <Switch label={t.manuscrite} description={trace ? t.manuscriteAide : t.sansManuscrite} disabled={!trace} checked={manuscrite && trace !== null} onChange={(e) => setManuscrite(e.currentTarget.checked)} />
                  </>
                )}
                {mode === "champ" && (
                  <Select label={t.champ} value={champ} onChange={setChamp} data={champs} allowDeselect={false} description={plusieurs ? t.champLot : undefined} />
                )}
                {mode === "invisible" && (
                  <Text size="sm" c="dimmed">
                    {t.invisibleAide}
                  </Text>
                )}
                <TextInput label={t.motif} placeholder={t.motifExemple} value={motif} onChange={(e) => setMotif(e.currentTarget.value)} />
                <TextInput label={t.lieu} placeholder={t.lieuExemple} value={lieu} onChange={(e) => setLieu(e.currentTarget.value)} />
                <Switch
                  label={t.horodatage}
                  description={ltvActif ? t.horodatageLtv : t.horodatageAide}
                  checked={horodate}
                  disabled={ltvActif}
                  onChange={(e) => setHorodatage(e.currentTarget.checked)}
                  data-horodatage
                />
                <Switch
                  label={t.ltv}
                  description={!infos || ltvPossible ? t.ltvAide : t.ltvImpossible}
                  checked={ltvActif}
                  disabled={!ltvPossible}
                  onChange={(e) => setLtv(e.currentTarget.checked)}
                  data-ltv
                />
                <Switch
                  label={t.certifier}
                  description={certificationPossible ? t.certifierAide : t.certifierDejaSigne}
                  disabled={!certificationPossible}
                  checked={certifier && certificationPossible}
                  onChange={(e) => setCertifier(e.currentTarget.checked)}
                  data-certifier
                />
                {certifier && certificationPossible && (
                  <Select
                    label={t.permis}
                    description={t.niveauxAide[niveau]}
                    value={String(niveau)}
                    onChange={(valeur) => valeur && setNiveau(Number(valeur) as 1 | 2 | 3)}
                    data={[
                      { value: "1", label: t.niveaux[1] },
                      { value: "2", label: t.niveaux[2] },
                      { value: "3", label: t.niveaux[3] },
                    ]}
                    allowDeselect={false}
                    data-niveau-certification
                  />
                )}
              </Stack>
              {mode === "visible" && premier && formats.length > 0 && (
                <PlacementSignature
                  chemin={premier}
                  page={pagePreview}
                  largeurPage={formats[pagePreview]?.largeur ?? 595}
                  place={place}
                  nom={nomSignataire}
                  trace={manuscrite ? trace : null}
                  details={details}
                  onPlace={setPlace}
                />
              )}
            </Group>
          </Paper>

          {infos?.autosigne && (
            <Alert color="orange" icon={<IconAlertTriangle size={18} />} data-alerte-autosigne>
              {t.autosigneDetail}
            </Alert>
          )}
          <BarreAction>
            <Action icone={IconCertificate} enCours={plusieurs ? lot.enCours : enCours} raison={raison} onClick={() => void signer()}>
              {plusieurs ? t.signerLot(fichiers.length) : t.signer}
            </Action>
          </BarreAction>
        </>
      )}
      {plusieurs ? <SuiviLot lot={lot} /> : <Resultat cree={cree} onFermer={() => setCree(null)} />}
    </Stack>
  );
}
