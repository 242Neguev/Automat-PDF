// Accès typé aux commandes du cœur Rust (voir src-tauri/src/commandes.rs).
import { invoke } from "@tauri-apps/api/core";
import type { pourLeCoeur, Trace, ValeurChamp } from "./donnees/annotations";

export interface Erreur {
  message: string;
  details: string[];
  /** Ce que l'interface peut en faire : `MOT_DE_PASSE`, le PDF demande son mot de passe d'ouverture. */
  motif?: string;
}

/** Motif d'une erreur du cœur : le PDF ne s'ouvre qu'avec son mot de passe. */
export const MOT_DE_PASSE = "mot_de_passe";

/** Contenu brut d'une liste (Excel, CSV, ODS), décodée ensuite dans l'interface. */
export const lireListe = (chemin: string) => invoke<ArrayBuffer>("lire_liste", { chemin });

/** Nombre de pages d'un PDF. */
export const infosPdf = (chemin: string) => invoke<number>("infos_pdf", { chemin });

/** Fusionne des PDF, dans l'ordre donné, dans le fichier `sortie`. */
export const fusionnerPdf = (chemins: string[], sortie: string) => invoke<void>("fusionner_pdf", { chemins, sortie });

/** Sépare un PDF en fichiers de `pagesParFichier` pages, nommés d'après `noms` ; renvoie le dossier créé. */
export const separerPdf = (chemin: string, pagesParFichier: number, noms: string[], dossier: string, sousDossier: string) =>
  invoke<string>("separer_pdf", { chemin, pagesParFichier, noms, dossier, sousDossier });

/** Taille d'une page telle qu'elle s'affiche (points, rotation comprise). */
export interface FormatPage {
  largeur: number;
  hauteur: number;
}

/**
 * Une page à reprendre : un PDF, sa page (à partir de 0) et la rotation ajoutée (degrés, sens
 * horaire) ; ou une page blanche ajoutée, de la taille donnée (points).
 */
export type PageChoisie = { chemin: string; page: number; rotation: number } | { blanche: FormatPage; rotation: number };

/** Taille de chaque page d'un PDF. */
export const pagesPdf = (chemin: string) => invoke<FormatPage[]>("pages_pdf", { chemin });

/** Image JPEG d'une page, large de `largeur` pixels. */
export const vignettePdf = (chemin: string, page: number, largeur: number) => invoke<ArrayBuffer>("vignette_pdf", { chemin, page, largeur });

/** Enregistre dans `sortie` un PDF fait des pages choisies, dans l'ordre. */
export const enregistrerPages = (pages: PageChoisie[], sortie: string) => invoke<void>("enregistrer_pages", { pages, sortie });

/** Un PDF par page choisie (à partir de 0), dans le dossier `sousDossier` créé dans `dossier` ; renvoie son chemin. */
export const extrairePages = (chemin: string, pages: number[], dossier: string, sousDossier: string) =>
  invoke<string>("extraire_pages", { chemin, pages, dossier, sousDossier });

/** Zone d'une page, en fractions de la page affichée, depuis son coin en haut à gauche. */
export interface ZoneFractions {
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}

/** Copie dans le presse-papiers l'image d'une zone de la page `page` (à partir de 0), à `dpi` points par pouce. */
export const copierZone = (chemin: string, page: number, zone: ZoneFractions, dpi: number) => invoke<void>("copier_zone", { chemin, page, zone, dpi });

/** Enregistre l'image d'une zone : PNG ou JPG, d'après l'extension de `sortie`. */
export const enregistrerZoneImage = (chemin: string, page: number, zone: ZoneFractions, dpi: number, sortie: string) =>
  invoke<void>("enregistrer_zone_image", { chemin, page, zone, dpi, sortie });

/** Enregistre un PDF qui ne garde que la zone ; `true` : elle y a été reprise en image. */
export const enregistrerZonePdf = (chemin: string, page: number, zone: ZoneFractions, sortie: string) =>
  invoke<boolean>("enregistrer_zone_pdf", { chemin, page, zone, sortie });

/**
 * Recadre les pages choisies (vide : toutes) sur la zone (fractions de chaque page) ; sans zone, chaque
 * page sur son contenu. Ce qui est hors du cadre est retiré ; les pages blanches restent telles quelles.
 */
export const recadrerPdf = (chemin: string, pages: number[], zone: ZoneFractions | null, sortie: string) =>
  invoke<{ pagesCachees: number[]; pagesBlanches: number[] }>("recadrer_pdf", { chemin, pages, zone, sortie });

/** Le cadre de ce qui est dessiné sur une page (pour en retirer les marges) ; null : page blanche. */
export const bordsDuContenu = (chemin: string, page: number) => invoke<ZoneFractions | null>("bords_du_contenu", { chemin, page });

/** Copie un texte dans le presse-papiers du système. */
export const copierTexte = (texte: string) => invoke<void>("copier_texte", { texte });

/**
 * Une image d'une page : sa place sur la page affichée (points, depuis le coin haut gauche), sa clé
 * (la même image, ailleurs, a la même), son format et sa définition en pixels.
 */
export interface PlaceImage {
  cle: string;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  format: "jpeg" | "png";
  pixels: [number, number];
}

/** La place des images de la page `page` (à partir de 0) ; la dernière est dessinée au-dessus. */
export const placesImages = (chemin: string, page: number) => invoke<PlaceImage[]>("places_images", { chemin, page });

/** Enregistre une image d'une page dans sa qualité d'origine (JPG ou PNG, d'après l'extension de `sortie`). */
export const enregistrerImagePdf = (chemin: string, page: number, cle: string, sortie: string) =>
  invoke<void>("enregistrer_image_pdf", { chemin, page, cle, sortie });

/** Copie dans le presse-papiers une image d'une page, dans sa qualité d'origine. */
export const copierImagePdf = (chemin: string, page: number, cle: string) => invoke<void>("copier_image_pdf", { chemin, page, cle });

/** Les images de chaque PDF dans un dossier « … - images extraites » de `dossier` ; avancement par « progression-conversion ». */
export const extraireImages = (fichiers: string[], dossier: string, ignorerPetites: boolean) =>
  invoke<Conversions>("extraire_images", { fichiers, dossier, ignorerPetites });

/** Vignette JPEG d'une image (redressée), large de `largeur` pixels au plus. */
export const vignetteImage = (chemin: string, largeur: number) => invoke<ArrayBuffer>("vignette_image", { chemin, largeur });

/** Une image à mettre en PDF : son fichier et la rotation ajoutée (degrés, sens horaire). */
export interface ImageChoisie {
  chemin: string;
  rotation: number;
}

export interface OptionsImages {
  format: "a4" | "ajustee";
  margeMm: number;
}

/** Enregistre dans `sortie` un PDF fait des images, une par page. */
export const imagesEnPdf = (images: ImageChoisie[], options: OptionsImages, sortie: string) => invoke<void>("images_en_pdf", { images, options, sortie });

/** Pages d'un PDF (numéros à partir de 0, toutes si la liste est vide) en images ; renvoie le dossier créé. */
export const pdfEnImages = (chemin: string, pages: number[], format: "png" | "jpeg", dpi: number, dossier: string) =>
  invoke<string>("pdf_en_images", { chemin, pages, format, dpi, dossier });

export type Disposition = "deux-par-feuille" | "quatre-par-feuille" | "livret" | "format-a4";

/** Enregistre dans `sortie` le PDF mis en page ; avec `repeter` (2 ou 4 par feuille), chaque page est répétée sur sa propre feuille. */
export const imposerPdf = (chemin: string, disposition: Disposition, repeter: boolean, sortie: string) =>
  invoke<void>("imposer_pdf", { chemin, disposition, repeter, sortie });

/** Contenu brut d'une image, pour l'afficher telle quelle. */
export const lireImage = (chemin: string) => invoke<ArrayBuffer>("lire_image", { chemin });

/** Zone de l'en-tête ou du pied de page. */
export type Position = "haut-gauche" | "haut-centre" | "haut-droite" | "bas-gauche" | "bas-centre" | "bas-droite";

/** Emplacement d'un tampon ou d'un filigrane : le centre de la page, ou l'un de ses bords. */
export type Emplacement = "haut-gauche" | "haut-centre" | "haut-droite" | "milieu-gauche" | "centre" | "milieu-droite" | "bas-gauche" | "bas-centre" | "bas-droite";

/** Numéros Bates : préfixe, numéro sur un nombre fixe de chiffres, suffixe (« DOSSIER-000123 »). */
export interface OptionsBates {
  prefixe: string;
  chiffres: number;
  suffixe: string;
  premier: number;
}

/** En-tête et pied de page : le texte de chaque zone, avec ses champs {{Page}}, {{Total}}, {{Date}}, {{Fichier}}, {{Bates}}. */
export interface OptionsEnTete {
  zones: { position: Position; texte: string }[];
  taille: number;
  premier: number;
  margeMm: number;
  /** Ce que devient {{Date}} : la date du jour (« 28/11/2026 »). */
  date: string;
  bates: OptionsBates | null;
}

export interface OptionsTampon {
  texte: string;
  /** Image (PNG, JPG) posée à la place du texte : son chemin. */
  image: string | null;
  style: "filigrane" | "tampon";
  couleur: "gris" | "noir" | "rouge" | "bleu" | "vert";
  opacite: number;
  emplacement: Emplacement;
  /** Inclinaison en degrés (sens inverse des aiguilles d'une montre) ; null : la diagonale de la page. */
  angle: number | null;
  /** Taille, de 0,05 à 1 : la part de la page traversée (filigrane, image), ou celle du texte d'un tampon. */
  taille: number;
  /** Sous le contenu de la page plutôt que par-dessus. */
  dessous: boolean;
}

export interface OptionsMarques {
  enTete: OptionsEnTete | null;
  tampon: OptionsTampon | null;
  /** Pages concernées (à partir de 0) ; vide : toutes. */
  pages: number[];
}

/** Enregistre dans `sortie` le PDF avec en-tête, pied de page, tampon et filigrane. */
export const marquerPdf = (chemin: string, options: OptionsMarques, sortie: string) => invoke<void>("marquer_pdf", { chemin, options, sortie });

/** Aperçu (JPEG) d'une page avec son en-tête, son pied de page, son tampon et son filigrane. */
export const apercuMarques = (chemin: string, page: number, options: OptionsMarques, largeur: number) =>
  invoke<ArrayBuffer>("apercu_marques", { chemin, page, options, largeur });

/** Emplacement d'une image, en fractions de la page affichée, depuis son coin en haut à gauche. */
export interface Placement {
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}

/** Enregistre dans `sortie` le PDF avec une image posée sur les pages choisies (vide : toutes). */
export const apposerImage = (chemin: string, image: string, placement: Placement, pages: number[], sortie: string) =>
  invoke<void>("apposer_image", { chemin, image, placement, pages, sortie });

/**
 * Enregistre dans `sortie` le PDF annoté dans le lecteur (surlignages, notes, texte, images), avec
 * ses retouches (commentaires du PDF, champs remplis) ; `aplatir` : son formulaire rejoint ses
 * pages et n'est plus modifiable. Avec `retouches`, le cœur les refait depuis le PDF d'origine, et
 * un PDF signé numériquement s'enregistre à la suite de l'original : ses signatures restent valables.
 */
export const annoterPdf = (chemin: string, annotations: ReturnType<typeof pourLeCoeur>, sortie: string, aplatir = false, retouches?: RetouchesPdf) =>
  invoke<void>("annoter_pdf", { chemin, annotations, sortie, aplatir, retouches });

/** La police du document sous un mot à corriger : son nom (« Calibri »), et les caractères qu'elle a. */
export interface PoliceDuMot {
  nom: string;
  lettres: string;
}

/** Ce que deviendra une correction du lecteur, avant d'enregistrer (annotations.rs). */
export interface ApercuCorrection {
  /** Absente : le nouveau texte ne s'écrira que dans une police proche (texte d'un scan…). */
  police: PoliceDuMot | null;
  /** Le nouveau texte dans la police du document, tel qu'il sera dessiné : un tracé SVG, en points
   * depuis le coin en haut à gauche de la zone corrigée. Absent : il sera écrit dans une police proche. */
  trace: string | null;
}

/** Ce que deviendra une correction : écrite dans la police du document (et son tracé), ou dans une police proche. */
export const apercuCorrection = (chemin: string, correction: ReturnType<typeof pourLeCoeur>[number]) =>
  invoke<ApercuCorrection>("apercu_correction", { chemin, correction });

/** Zone à noircir, en fractions de la page affichée, depuis son coin en haut à gauche. */
export interface Zone {
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}

/**
 * Enregistre dans `sortie` le PDF caviardé : les zones tracées, et celles posées sur des mots trouvés
 * (`mots` : seules les lettres de ces mots sont retirées) ; renvoie les pages (à partir de 1) remplacées
 * par leur image.
 */
export const caviarderPdf = (chemin: string, pages: { page: number; zones: Zone[]; mots?: Zone[] }[], mode: "texte" | "image", sortie: string) =>
  invoke<{ pagesEnImage: number[] }>("caviarder_pdf", { chemin, pages, mode, sortie });

/** Un champ des informations du document : « Auteur », « Jean Dupont ». */
export interface InformationDocument {
  champ: string;
  valeur: string;
}

/** Une pièce jointe d'un PDF : son nom, et sa taille quand on la connaît. */
export interface PieceJointe {
  nom: string;
  taille: number | null;
}

/** Ce qu'un PDF garde en plus de ce que montrent ses pages (outil « Informations cachées »). */
export interface InventaireInformations {
  informations: InformationDocument[];
  /** Les auteurs des commentaires : le commentaire se voit, pas son auteur. */
  auteursCommentaires: string[];
  /** Métadonnées XMP (du document, de ses pages, de ses images…). */
  metadonnees: number;
  piecesJointes: PieceJointe[];
  /** Scripts et actions qui se déclenchent seules, lancent un programme ou envoient des données. */
  scripts: number;
  calquesMasques: string[];
  /** Données privées des logiciels, miniatures des pages. */
  donneesPrivees: number;
  commentaires: number;
  liensInternet: number;
  signets: number;
  /** Enregistrements successifs du fichier : plus d'un, ses anciennes versions peuvent être relues. */
  versions: number;
  signe: boolean;
}

/** Ce qu'il faut retirer d'un PDF. */
export type ChoixInformations = Record<"informations" | "piecesJointes" | "scripts" | "calquesMasques" | "donneesPrivees" | "commentaires" | "liensInternet" | "signets", boolean>;

/** Ce que le PDF garde en plus de ce que montrent ses pages. */
export const inventaireInformations = (chemin: string) => invoke<InventaireInformations>("inventaire_informations", { chemin });

/**
 * Enregistre dans `sortie` le PDF sans les informations choisies ; renvoie ce qu'il garde encore, et
 * les pages (à partir de 1) où une partie d'un calque masqué est restée.
 */
export const retirerInformations = (chemin: string, choix: ChoixInformations, sortie: string) =>
  invoke<{ apres: InventaireInformations; calquesRestants: number[] }>("retirer_informations", { chemin, choix, sortie });

export interface OptionsPdfa {
  /** Garder les pièces jointes : la copie devient PDF/A-3b (le PDF/A-2b ne les accepte pas). */
  garderPiecesJointes: boolean;
}

/** Ce que l'enregistrement en PDF/A change (avant : examen ; après : ce qui a été fait). */
export interface ExamenPdfa {
  /** « PDF/A-2b », ou « PDF/A-3b » quand des pièces jointes sont gardées. */
  norme: string;
  /** Ce que le PDF déclare déjà être (« PDF/A-1b »…), d'après ses métadonnées. */
  declare: string | null;
  /** Polices standard incorporées. */
  policesIncorporees: string[];
  /** Polices qui ne peuvent pas l'être : leurs pages passent en image. */
  policesAbsentes: string[];
  /** Pages (à partir de 1) remplacées par leur image, le texte gardé invisible par-dessus. */
  pagesEnImage: number[];
  piecesJointes: string[];
  piecesJointesGardees: boolean;
  actionsRetirees: number;
  annotationsRetirees: number;
  signe: boolean;
  restrictionsRetirees: boolean;
  couleursCmjn: boolean;
}

export const examinerPdfa = (chemin: string, options: OptionsPdfa) => invoke<ExamenPdfa>("examiner_pdfa", { chemin, options });

/** Enregistre dans `sortie` la copie du PDF au format PDF/A ; renvoie ce qui a changé. */
export const convertirPdfa = (chemin: string, options: OptionsPdfa, sortie: string) => invoke<ExamenPdfa>("convertir_pdfa", { chemin, options, sortie });

/** Taille d'un fichier, en octets. */
export const tailleFichier =(chemin: string) => invoke<number>("taille_fichier", { chemin });

export interface OptionsProtection {
  motDePasse: string;
  /** Mot de passe du propriétaire ; vide : tiré au hasard. */
  proprietaire: string;
  impression: boolean;
  copie: boolean;
  modification: boolean;
}

/** Enregistre dans `sortie` le PDF protégé par mot de passe (AES-256). */
export const protegerPdf = (chemin: string, options: OptionsProtection, sortie: string) => invoke<void>("proteger_pdf", { chemin, options, sortie });

/** Enregistre dans `sortie` le PDF sans son mot de passe. */
export const deverrouillerPdf = (chemin: string, motDePasse: string, sortie: string) => invoke<void>("deverrouiller_pdf", { chemin, motDePasse, sortie });

/** Où mène un signet ou un lien interne : la page (0 : la première) et la hauteur visée, en points depuis le haut. */
export interface DestinationPdf {
  page: number;
  y: number | null;
}

/** Un signet du sommaire, à plat : son niveau dit sa place dans l'arbre (0 : premier niveau). */
export interface Signet {
  titre: string;
  niveau: number;
  destination: DestinationPdf | null;
  /** Page web ou e-mail, pour un signet qui y mène. */
  adresse: string | null;
  /** Ses sous-signets sont dépliés à l'ouverture. */
  ouvert: boolean;
}

/** Un lien d'une page, en points de la page affichée depuis son coin en haut à gauche. */
export interface LienPdf {
  /** Son repère dans le PDF (1.5.0), comme celui d'un commentaire : de quoi le modifier ou le supprimer. */
  id: string;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  destination: DestinationPdf | null;
  adresse: string | null;
}

export interface NavigationPdf {
  signets: Signet[];
  /** Les liens de chaque page. */
  liens: LienPdf[][];
  /** Les pièces jointes du document et de ses pages (0.10.0). */
  piecesJointes: PieceJointePdf[];
  /** Ses calques, dans l'ordre de son panneau des calques (0.10.0). */
  calques: CalquesPdf;
  /** Le panneau que le PDF demande d'ouvrir (son mode de page). */
  panneau: "signets" | "pieces" | "calques" | null;
  /** Ses vidéos et ses sons, dans l'ordre des pages (1.4.0). */
  medias: MediaPdf[];
}

/** Une vidéo ou un son d'un PDF (medias.rs, 1.4.0). */
export interface MediaPdf {
  /** Son rang dans le document : avec son nom, il le désigne pour le lire. */
  rang: number;
  page: number;
  /** Le cadre où le jouer, en points de la page affichée, depuis son coin en haut à gauche. */
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  sorte: "video" | "son";
  nom: string;
  /** Le type donné à son contenu pour le jouer (« video/mp4 »). */
  typeMime: string;
  taille: number | null;
  /**
   * lisible : le lecteur le joue ; format : intégré, dans un format qu'il ne joue pas (il
   * s'enregistre) ; internet : il s'ouvre dans le navigateur ; absent : un fichier à côté du PDF.
   */
  source: "lisible" | "format" | "internet" | "absent";
  adresse: string | null;
  /** Le PDF dessine lui-même son affiche ; sinon le lecteur montre un cadre. */
  dessine: boolean;
}

/** Une pièce jointe d'un PDF (pieces_jointes.rs). */
export interface PieceJointePdf {
  /** Son rang dans la liste : avec son nom, il la désigne pour l'enregistrer ou l'ouvrir. */
  rang: number;
  nom: string;
  description: string | null;
  taille: number | null;
  /** Sa date de modification, quand le PDF la donne (« 28/11/2026 14:35 »). */
  modifiee: string | null;
  /** La page du commentaire « pièce jointe » qui la porte (à partir de 0). */
  page: number | null;
  /** Un PDF : il s'ouvre dans le lecteur. */
  pdf: boolean;
  /** Sur sa page : le cadre du commentaire « pièce jointe » (points de la page affichée) ; `dessine` : le PDF le dessine lui-même. */
  zone: { x: number; y: number; largeur: number; hauteur: number; dessine: boolean } | null;
}

/** Un élément du panneau des calques : un calque (et ceux rangés sous lui), ou un titre de groupe. */
export type ElementCalque =
  | { sorte: "calque"; repere: string; nom: string; visible: boolean; verrouille: boolean; enfants: ElementCalque[] }
  | { sorte: "groupe"; titre: string; enfants: ElementCalque[] };

/** Les calques d'un PDF (calques.rs). */
export interface CalquesPdf {
  elements: ElementCalque[];
  /** Calques dont un seul s'affiche à la fois (boutons radio du PDF), par leurs repères. */
  exclusifs: string[][];
}

/** Visibilité d'un calque choisie dans le lecteur. */
export interface VisibiliteCalque {
  repere: string;
  visible: boolean;
}

/** Un format de papier de l'imprimante, en millimètres (code : celui de Windows, 9 pour A4). */
export interface Papier {
  code: number;
  nom: string;
  largeur: number;
  hauteur: number;
}
export type RectoVerso = "non" | "bordLong" | "bordCourt";
/** Taille réelle réduite si besoin, toujours réelle, ou ajustée à la feuille. */
export type Ajustement = "reduire" | "reelle" | "ajuster";
export type Orientation = "auto" | "portrait" | "paysage";
/** Réglages de l'imprimante : par défaut, ou laissés par « Propriétés de l'imprimante… » (pilote). */
export interface ReglagesImprimante {
  couleur: boolean;
  rectoVerso: RectoVerso;
  papier: number | null;
  paysage: boolean;
  /** Réglages complets du pilote, à rendre pour l'impression ; vide : ceux par défaut. */
  pilote: number[];
}
export interface Imprimante {
  nom: string;
  parDefaut: boolean;
  /** Elle sait imprimer en couleur, en recto verso. */
  couleur: boolean;
  rectoVerso: boolean;
  papiers: Papier[];
  reglages: ReglagesImprimante;
}
/** La feuille, en millimètres : taille, et marges non imprimables (gauche, haut, droite, bas). */
export interface Feuille {
  largeur: number;
  hauteur: number;
  marges: [number, number, number, number];
}
/** Les choix de la fenêtre d'impression d'Automat-PDF (Windows). */
export interface OptionsImpression {
  imprimante: string;
  /** Pages (à partir de 0) ; vide : toutes. */
  pages: number[];
  copies: number;
  assembler: boolean;
  couleur: boolean;
  rectoVerso: RectoVerso;
  ajustement: Ajustement;
  orientation: Orientation;
  papier: number | null;
  pilote: number[];
}

/**
 * Imprime le PDF du lecteur tel qu'il s'affiche (déchiffré s'il a été ouvert avec son mot de passe, avec
 * les annotations en cours) : sous Windows avec les choix de la fenêtre d'Automat-PDF, sur Mac (options
 * nulles) par la fenêtre d'impression de macOS. `false` : l'utilisateur a annulé.
 */
export const imprimerPdf = (chemin: string, annotations: ReturnType<typeof pourLeCoeur>, options: OptionsImpression | null) =>
  invoke<boolean>("imprimer_pdf", { chemin, annotations, options });

/** Les imprimantes de l'ordinateur, celle par défaut en tête (Windows). */
export const imprimantes = () => invoke<Imprimante[]>("imprimantes");

/** La feuille telle que l'imprimante la prendra avec ces choix, pour l'aperçu (Windows). */
export const feuilleImprimante = (options: OptionsImpression) => invoke<Feuille>("feuille_imprimante", { options });

/** Ouvre la fenêtre de réglages du pilote de l'imprimante ; `null` : annulée (Windows). */
export const proprietesImprimante = (imprimante: string, pilote: number[]) => invoke<ReglagesImprimante | null>("proprietes_imprimante", { imprimante, pilote });

/** Automat-PDF comme lecteur des PDF du système : le proposer est-il possible (Windows, macOS 12 et plus), est-ce déjà fait ? */
export interface EtatLecteurPdf {
  possible: boolean;
  parDefaut: boolean;
}

export const lecteurParDefaut = () => invoke<EtatLecteurPdf>("lecteur_par_defaut");

/** Un commentaire déjà présent dans le PDF (lu par le cœur) ; place en points de la page affichée. */
export interface CommentairePdf {
  /** Repère stable dans le PDF d'origine (« 12 0 », ou « p2-5 »). */
  id: string;
  page: number;
  /** Sorte PDF : Text (note), Highlight, Underline, StrikeOut, FreeText, Square, Ink, Stamp… */
  sorte: string;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  texte: string;
  auteur: string;
  date: string | null;
  couleur: [number, number, number] | null;
  /** Réponse à un autre commentaire (/IRT). */
  reponse: boolean;
  /** Le commentaire auquel il répond, quand c'est un objet du PDF : son repère (1.2.0). */
  parent: string | null;
  /** Le dernier statut qu'il a reçu (Accepté, Refusé…), s'il en a reçu un (1.2.0). */
  statut: StatutPdf | null;
  /** On peut lui répondre, lui donner un statut : c'est un objet du PDF (1.2.0). */
  repondable: boolean;
  /** Son texte peut changer (tous, sauf le texte posé sur la page). */
  modifiable: boolean;
}

/** Les états du modèle « Review » de la norme PDF : le statut d'un commentaire (1.2.0). */
export type EtatRevue = "None" | "Accepted" | "Rejected" | "Cancelled" | "Completed";

/** Le statut d'un commentaire du PDF : son état, son auteur, sa date (« 24/11/2026 09:15 »). */
export interface StatutPdf {
  etat: EtatRevue | string;
  auteur: string;
  date: string | null;
}

/** Les commentaires déjà présents dans un PDF reçu, d'après son contenu d'origine. */
export const commentairesPdf = (chemin: string) => invoke<CommentairePdf[]>("commentaires_pdf", { chemin });

/**
 * Retouches du PDF dans le lecteur : ses commentaires supprimés ou changés, ses champs remplis.
 * Toutes à la fois, appliquées en mémoire depuis le contenu d'origine.
 */
export interface RetouchesPdf {
  supprimes: string[];
  textes: [string, string][];
  champs: [string, ValeurChamp][];
  /** Réponses à des commentaires du PDF (1.2.0) ; `date` : une date PDF. */
  reponses: { cible: string; texte: string; auteur: string; date: string }[];
  /** Statuts donnés à des commentaires du PDF (1.2.0), un par commentaire. */
  statuts: { cible: string; etat: EtatRevue; auteur: string; date: string }[];
  /** Images de la page déplacées, remplacées, supprimées, recadrées ou pivotées (1.3.0) : le dernier état de chacune. */
  images: RetoucheImagePdf[];
  /** Les signets du PDF, tels que le lecteur les a laissés (1.5.0) ; null : ceux du PDF. */
  signets: SignetEdite[] | null;
  /** Les liens du PDF qui mènent ailleurs (1.5.0) : la nouvelle cible de chacun. */
  liens: { cible: string; destination: DestinationPdf | null; adresse: string | null }[];
}

/** Un signet tel que le lecteur l'a laissé (1.5.0) ; `origine` : son rang parmi les signets du PDF d'origine. */
export interface SignetEdite {
  titre: string;
  niveau: number;
  destination: DestinationPdf | null;
  adresse: string | null;
  ouvert: boolean;
  origine: number | null;
}

/** Un titre du document (1.5.0) : sa page, et la hauteur où il commence ; de quoi en faire un signet. */
export interface TitreTrouve {
  titre: string;
  niveau: number;
  page: number;
  y: number;
}

/** Les titres du PDF ouvert (texte reconnu compris) ; rien n'est écrit dans le PDF. */
export const titresPdf = (chemin: string) => invoke<TitreTrouve[]>("titres_pdf", { chemin });

/** Des quarts de tour dans le sens des aiguilles d'une montre. */
export type Quart = 0 | 90 | 180 | 270;

/** Une image que la page dessine, retouchée (1.3.0) : son dernier état. */
export interface RetoucheImagePdf {
  page: number;
  rang: number;
  supprimee: boolean;
  /** Son cadre sur la page affichée (la partie gardée) ; sinon, celui d'origine. */
  zone: Zone | null;
  remplacement: string | null;
  rotation: Quart;
  /** Retournée de gauche à droite, avant d'être pivotée. */
  miroir: boolean;
  /** La partie gardée, en fractions de l'image entière (depuis son coin haut gauche, avant d'être retournée ou pivotée). */
  recadrage: Zone | null;
}

/** Une image que la page dessine elle-même (1.3.0) : son rang, sa place sur la page affichée, sa définition. */
export interface ImageModifiable {
  rang: number;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  pixels: [number, number];
}

/** Les images que chaque page dessine elle-même, dans le PDF tel qu'il a été ouvert (une liste par page). */
export const imagesModifiables = (chemin: string) => invoke<ImageModifiable[][]>("images_modifiables", { chemin });

export const retoucherLecture = (chemin: string, retouches: RetouchesPdf) => invoke<void>("retoucher_lecture", { chemin, retouches });

/** Sorte d'un champ de formulaire. */
export type SorteChamp = "texte" | "case" | "radio" | "liste" | "combo" | "bouton" | "signature";

/** Un widget d'un champ : sa place sur la page affichée, en points depuis son coin en haut à gauche. */
export interface WidgetChamp {
  page: number;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  /** État « coché » de ce widget (case, bouton radio) : « Yes », « Oui », « 1 »… */
  etat: string | null;
  /** Taille du texte demandée par le PDF (0 : automatique). */
  taille: number;
  /** 0 : à gauche ; 1 : centré ; 2 : à droite. */
  alignement: number;
}

/** Un champ du formulaire d'un PDF (valeur reçue, avant les retouches du lecteur). */
export interface ChampFormulaire {
  /** Nom complet (« Identité.Nom ») : son repère. */
  nom: string;
  /** Infobulle donnée par le PDF. */
  libelle: string | null;
  sorte: SorteChamp;
  valeur: ValeurChamp;
  lectureSeule: boolean;
  obligatoire: boolean;
  multiligne: boolean;
  /** Mot de passe : le texte s'affiche masqué. */
  secret: boolean;
  longueurMax: number | null;
  /** Une case par caractère. */
  peigne: boolean;
  options: { valeur: string; libelle: string }[];
  multiple: boolean;
  /** Liste déroulante où l'on peut aussi écrire sa propre valeur. */
  saisieLibre: boolean;
  /** Un bouton radio coché ne se décoche pas d'un clic. */
  sansDecocher: boolean;
  /** Champ de signature déjà signé (signature numérique) : pas de signature dessinée dessus. */
  signe: boolean;
  widgets: WidgetChamp[];
}

export interface FormulairePdf {
  champs: ChampFormulaire[];
  /** Le formulaire a aussi une version XFA (retirée du PDF rempli) ; seulement elle. */
  xfa: boolean;
  xfaSeul: boolean;
  /** Des calculs ou des contrôles (JavaScript) qu'Automat-PDF ne fait pas. */
  calculs: boolean;
}

/** Les champs du formulaire d'un PDF, d'après son contenu d'origine. */
export const formulairePdf = (chemin: string) => invoke<FormulairePdf>("formulaire_pdf", { chemin });

/**
 * Un champ que la page propose pour en faire un formulaire (1.0.0) : une ligne à remplir, la case vide
 * d'un tableau, un cadre, une case à cocher ; sa place en points de la page affichée, et son nom,
 * tiré du texte voisin.
 */
export interface ChampPropose {
  page: number;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
  sorte: "texte" | "case" | "signature";
  nom: string;
  multiligne: boolean;
}
/** Les champs que les pages du PDF proposent ; rien n'est écrit dans le PDF. */
export const detecterChamps = (chemin: string) => invoke<ChampPropose[]>("detecter_champs", { chemin });

/** Ce que le système (Windows, macOS) dit du certificat d'une signature numérique. */
export type ConfianceCertificat = "reconnue" | "nonReconnue" | "horsValidite" | "revoquee" | "inconnue";

/** La signature correspond-elle au document signé ? */
export type IntegriteSignature = "intacte" | "alteree" | "fausse" | "nonPriseEnCharge" | "illisible";

/** Signature ordinaire, certification (l'auteur fixe les modifications permises), horodatage du document. */
export type SorteSignature = "approbation" | "certification" | "horodatage";

/** Ce qui a changé depuis la version signée. */
export interface ModificationsSignature {
  formulaire: boolean;
  /** Autres signatures, horodatages ou données de validation. */
  signatures: boolean;
  commentaires: boolean;
  /** Contenu des pages, pages ajoutées, retirées ou déplacées. */
  pages: boolean;
  /** Actions à l'ouverture, scripts, signets… */
  autres: boolean;
}

export interface CertificatSignature {
  sujet: string | null;
  organisation: string | null;
  courriel: string | null;
  emetteur: string | null;
  /** Valable du … au … (ISO 8601). */
  debut: string | null;
  fin: string | null;
  /** « RSA 2048 bits », « ECDSA P-256 ». */
  cle: string;
  numero: string;
  /** Empreinte SHA-256 du certificat, en hexadécimal. */
  empreinte: string;
}

export interface HorodatageSignature {
  date: string | null;
  autorite: string | null;
  valide: boolean;
  confiance: ConfianceCertificat;
}

/** Une signature numérique d'un PDF, vérifiée par le cœur. */
export interface SignaturePdf {
  champ: string;
  /** Page (à partir de 0) et zone de la signature visible, en points depuis le haut à gauche ; null : invisible. */
  page: number | null;
  zone: [number, number, number, number] | null;
  sorte: SorteSignature;
  /** Modifications permises par une certification : 1 aucune ; 2 remplir et signer ; 3 aussi commenter. */
  permissions: number | null;
  signataire: string | null;
  raison: string | null;
  lieu: string | null;
  contact: string | null;
  /** Date (ISO 8601) : celle de l'horodatage vérifié, sinon celle de l'ordinateur du signataire. */
  date: string | null;
  dateHorodatee: boolean;
  horodatage: HorodatageSignature | null;
  integrite: IntegriteSignature;
  nonPrisEnCharge: string | null;
  empreinte: string | null;
  /** SHA-1 : ancienne, ne protège plus assez. */
  empreinteAncienne: boolean;
  confiance: ConfianceCertificat;
  certificat: CertificatSignature | null;
  /** La signature porte sur tout le fichier ; sinon, ce qui a changé depuis. */
  entiere: boolean;
  modifications: ModificationsSignature;
  /** Taille de la version signée, en octets. */
  fin: number;
  /** Ce que disent les données de validation à long terme du PDF (1.1.0) ; null : il n'en a pas. */
  validation: ValidationLue | null;
}

/** Ce que les données de validation à long terme jointes au PDF disent d'une signature (vérifié sans Internet). */
export interface ValidationLue {
  /** Toute la chaîne du signataire (et de l'horodatage) a sa preuve de non-révocation dans le PDF. */
  complete: boolean;
  /** La preuve pour le certificat du signataire : « OCSP » ou « CRL », et sa date (ISO 8601). */
  source: string | null;
  date: string | null;
  /** D'après ces données, le certificat du signataire est révoqué (depuis cette date, ISO 8601). */
  revoque: boolean;
  revocation: string | null;
}

/** Les signatures numériques d'un PDF, vérifiées (le PDF est relu tel qu'il est sur le disque). */
export const signaturesPdf = (chemin: string) => invoke<SignaturePdf[]>("signatures_pdf", { chemin });

/** Ce qu'a fait l'ajout de la validation à long terme. */
export interface Validation {
  signatures: number;
  /** Signatures dont toutes les preuves sont maintenant dans le PDF. */
  completes: number;
  certificats: number;
  ocsp: number;
  listes: number;
  /** Ce qui n'a pas pu être obtenu. */
  manques: string[];
  /** Le document a été horodaté ensuite, ce qui protège ces données (archivage). */
  horodate: boolean;
}

/** Ajoute aux signatures du PDF leur validation à long terme, demandée par Internet (1.1.0) ; le PDF validé est enregistré dans `sortie`. */
export const ajouterValidation = (chemin: string, sortie: string) => invoke<Validation>("ajouter_validation", { chemin, sortie });

/** Écrit, dans un dossier temporaire, la version d'un PDF qu'a signée une signature ; rend son chemin. */
export const versionSignee = (chemin: string, fin: number) => invoke<string>("version_signee", { chemin, fin });

/** La signature et les initiales dessinées, gardées sur cet ordinateur (JSON ; vide : aucune). */
export const signaturesGardees = () => invoke<string>("lire_signatures");

/** Signer avec un certificat (1.0.0) : ce qu'un certificat (.p12, .pfx) dit de son titulaire. */
export interface InfosCertificat {
  nom: string;
  organisation: string | null;
  courriel: string | null;
  emetteur: string | null;
  /** Dates de validité (ISO 8601). */
  debut: string | null;
  fin: string | null;
  expire: boolean;
  pasEncoreValable: boolean;
  /** Émis par lui-même : les lecteurs de PDF ne le reconnaîtront pas d'office. */
  autosigne: boolean;
  /** Sa clé (« RSA 2048 bits »). */
  cle: string;
  /** Il dit où vérifier s'il est révoqué (OCSP, liste de révocation) : la validation à long terme est possible (1.1.0). */
  revocation: boolean;
}
/**
 * Le certificat choisi : un fichier .p12 ou .pfx et son mot de passe (envoyé au cœur, jamais
 * gardé), ou un certificat de l'ordinateur (1.1.0), désigné par son empreinte.
 */
export type CertificatChoisi = { source: "fichier"; chemin: string; motDePasse: string } | { source: "systeme"; empreinte: string };
/** Un certificat de signature de l'ordinateur (trousseau de macOS, magasin de Windows, carte à puce) : son empreinte SHA-256, et ce qu'il dit. */
export interface CertificatSysteme extends InfosCertificat {
  empreinte: string;
}
/** La place d'une signature visible : sa page (à partir de 0 ; -1 : la dernière), en fractions de la page affichée. */
export interface PlaceSignature {
  page: number;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}
/** Où et comment signer : visible à une place, dans un champ de signature, ou invisible. */
export interface OptionsSignature {
  place: PlaceSignature | null;
  champ: string | null;
  motif: string;
  lieu: string;
  /** La signature manuscrite à montrer dans la signature visible. */
  trace: Trace | null;
  /** La date montrée, à l'heure de l'ordinateur. */
  dateAffichee: string;
  /** Horodater par Internet (seule une empreinte est envoyée). */
  horodatage: boolean;
  /** Certifier le document (1.1.0) : les modifications permises ensuite (1 aucune, 2 remplir et signer, 3 aussi commenter). */
  certification: 1 | 2 | 3 | null;
  /** Ajouter la validation à long terme (1.1.0) : elle demande l'horodatage. */
  ltv: boolean;
}
export const lireCertificat = (chemin: string, motDePasse: string) => invoke<InfosCertificat>("lire_certificat", { chemin, motDePasse });
/** Les certificats de l'ordinateur qui servent à signer des documents (1.1.0). */
export const certificatsSysteme = () => invoke<CertificatSysteme[]>("certificats_systeme");
/** Signe un PDF avec un certificat (PAdES), enregistré dans `sortie`. */
export const signerAvecCertificat = (chemin: string, sortie: string, certificat: CertificatChoisi, options: OptionsSignature) =>
  invoke<void>("signer_avec_certificat", { chemin, sortie, certificat, options });
/** Signe chaque PDF avec le même certificat (« … - signé.pdf » dans `dossier`) ; avancement par « progression-conversion ». */
export const signerLot = (fichiers: string[], certificat: CertificatChoisi, options: OptionsSignature, dossier: string) =>
  invoke<Conversions>("signer_lot", { fichiers, certificat, options, dossier });
/** Horodate un PDF (1.1.0) : un jeton d'horodatage de tout le fichier, demandé par Internet ; `valider` : avec la validation à long terme de l'horodatage. */
export const horodaterPdf = (chemin: string, sortie: string, valider: boolean) => invoke<void>("horodater_pdf", { chemin, sortie, valider });
/** Traitement par lot : horodate chaque PDF dans `dossier`. */
export const horodaterLot = (fichiers: string[], valider: boolean, dossier: string) => invoke<Conversions>("horodater_lot", { fichiers, valider, dossier });

/** Garde la signature et les initiales sur cet ordinateur (JSON ; vide : les oublie). */
export const garderSignatures = (contenu: string) => invoke<void>("enregistrer_signatures", { contenu });

/**
 * Propose de faire d'Automat-PDF le lecteur des PDF : la fenêtre de choix de Windows (ou, à défaut,
 * ses Paramètres : `parametres`), la confirmation de macOS. Renvoie l'état après coup.
 */
export const devenirLecteurParDefaut = () => invoke<{ etat: EtatLecteurPdf; parametres: boolean }>("devenir_lecteur_par_defaut");

/** Événement du cœur pendant l'envoi des pages à l'imprimante (Windows) : pages envoyées, et sur combien. */
export const AVANCEMENT_IMPRESSION = "impression-avancement";
export interface AvancementImpression {
  faites: number;
  total: number;
}

/** Signets et liens d'un PDF. */
export const navigationPdf = (chemin: string) => invoke<NavigationPdf>("navigation_pdf", { chemin });

/** Ouvre le lien d'un PDF (page web, e-mail), après l'accord de l'utilisateur. Le cœur refuse tout le reste. */
export const ouvrirLien = (adresse: string) => invoke<void>("ouvrir_lien", { adresse });

/** Ouvre dans le lecteur un PDF protégé par un mot de passe : déchiffré en mémoire seulement, jamais sur le disque. */
export const deverrouillerLecture = (chemin: string, motDePasse: string) => invoke<void>("deverrouiller_lecture", { chemin, motDePasse });

/** Oublie le PDF déchiffré : son onglet s'est fermé ; à sa prochaine ouverture, il redemandera son mot de passe. */
export const reverrouillerLecture = (chemin: string) => invoke<void>("reverrouiller_lecture", { chemin });

/** Affichage des calques choisi dans le lecteur (null : celui du PDF), en mémoire seulement : le fichier ne change pas. */
export const calquesLecture = (chemin: string, choix: VisibiliteCalque[] | null) => invoke<void>("calques_lecture", { chemin, choix });

/** Le contenu d'une vidéo ou d'un son du PDF, pour le jouer sur sa page (1.4.0). */
export const lireMedia = (chemin: string, rang: number, nom: string) => invoke<ArrayBuffer>("lire_media", { chemin, rang, nom });

/** Enregistre dans `sortie` une vidéo ou un son du PDF (un format que le lecteur ne joue pas). */
export const enregistrerMedia = (chemin: string, rang: number, nom: string, sortie: string) => invoke<void>("enregistrer_media", { chemin, rang, nom, sortie });

/** Enregistre dans `sortie` une pièce jointe du PDF. */
export const enregistrerPieceJointe = (chemin: string, rang: number, nom: string, sortie: string) =>
  invoke<void>("enregistrer_piece_jointe", { chemin, rang, nom, sortie });

/** Enregistre toutes les pièces jointes du PDF dans `dossier` (sans rien remplacer) ; rend les fichiers écrits. */
export const enregistrerPiecesJointes = (chemin: string, dossier: string) => invoke<string[]>("enregistrer_pieces_jointes", { chemin, dossier });

/** Une pièce jointe PDF, écrite dans le dossier temporaire : son chemin, pour l'ouvrir dans le lecteur. */
export const ouvrirPieceJointe = (chemin: string, rang: number, nom: string) => invoke<string>("ouvrir_piece_jointe", { chemin, rang, nom });

/** Ce que la compression a fait : tailles (octets), images allégées, objets en double retirés. */
export interface Bilan {
  avant: number;
  apres: number;
  images: number;
  doublons: number;
}

/** Enregistre dans `sortie` le PDF allégé. */
/** Compresse un PDF au niveau choisi, ou d'après les réglages avancés (1.5.0) quand ils sont donnés. */
export const compresserPdf = (chemin: string, niveau: "legere" | "moyenne" | "forte", sortie: string, avance: ReglagesCompression | null = null) =>
  invoke<Bilan>("compresser_pdf", { chemin, niveau, avance, sortie });

/** Réglages avancés de la compression (1.5.0) : les images (résolution, qualité), et ce qu'il faut retirer. */
export interface ReglagesCompression {
  images: boolean;
  /** Points par pouce, à la taille où l'image s'affiche. */
  ppp: number;
  /** Qualité JPEG (10 à 95). */
  qualite: number;
  vignettes: boolean;
  donneesPrivees: boolean;
  metadonnees: boolean;
  piecesJointes: boolean;
  balises: boolean;
}

/** Les sortes de contenu que distingue « Ce qui pèse » (1.5.0). */
export type SortePoids =
  | "images"
  | "polices"
  | "pages"
  | "commentaires"
  | "piecesJointes"
  | "medias"
  | "signatures"
  | "metadonnees"
  | "signets"
  | "balises"
  | "vignettes"
  | "profilsCouleur"
  | "donneesPrivees"
  | "structure";

/** La place d'une sorte de contenu, et combien il y en a (images, polices incorporées, pages…). */
export interface PartPoids {
  sorte: SortePoids;
  octets: number;
  nombre: number;
}

/** Une image lourde : sa première page, ses pixels, son poids, son format, sa résolution affichée. */
export interface ImageLourde {
  page: number | null;
  largeur: number;
  hauteur: number;
  octets: number;
  format: "jpeg" | "jpeg2000" | "jbig2" | "ccitt" | "sansPerte" | "brute";
  ppp: number | null;
}

/** Une police incorporée lourde, ses exemplaires réunis. */
export interface PoliceLourde {
  nom: string;
  octets: number;
  exemplaires: number;
  partielle: boolean;
}

/** Ce qui pèse dans un PDF (1.5.0). */
export interface PoidsPdf {
  total: number;
  parts: PartPoids[];
  images: ImageLourde[];
  polices: PoliceLourde[];
  signe: boolean;
  pdfa: string | null;
  versions: number;
}

export const poidsPdf = (chemin: string) => invoke<PoidsPdf>("poids_pdf", { chemin });

/** Texte de chaque page (lignes, mots, colonnes séparées par des tabulations ; vide si numérisée). */
export const textesPdf = (chemin: string) => invoke<string[]>("textes_pdf", { chemin });

/**
 * Un mot d'une page, pour la couche de texte du lecteur. Position en points sur la page affichée (y vers
 * le bas) : coin en haut à gauche du mot dans son sens d'écriture ; `longueur` dans ce sens, `taille` en
 * travers ; `sens` en quarts de tour dans le sens des aiguilles d'une montre.
 */
export interface Mot {
  texte: string;
  x: number;
  y: number;
  longueur: number;
  taille: number;
  sens: number;
  debutLigne: boolean;
  /** Police du mot, nommée comme un traitement de texte (« Arial »), et sa couleur : pour le corriger. */
  famille: string;
  gras: boolean;
  italique: boolean;
  couleur: [number, number, number];
}

/** Les mots d'une page (à partir de 0), ligne par ligne dans l'ordre de lecture. */
export const motsPage = (chemin: string, page: number) => invoke<Mot[]>("mots_page", { chemin, page });

/** Ce qui a changé d'une version d'un PDF à l'autre (outil « Comparer deux PDF »). */
export type SorteDifference = "modification" | "ajout" | "suppression" | "deplacement";

/** Un rectangle sur une page affichée (à partir de 0), en points depuis son coin en haut à gauche. */
export interface CadreComparaison {
  page: number;
  x: number;
  y: number;
  largeur: number;
  hauteur: number;
}

/**
 * Une différence vue dans l'une des versions : son texte et ses cadres, un par ligne. Sans texte (un
 * ajout vu dans l'ancienne version, une suppression dans la nouvelle) : un seul cadre, sans largeur,
 * à l'endroit où le texte manque.
 */
export interface CoteDifference {
  texte: string;
  page: number;
  cadres: CadreComparaison[];
}

export interface DifferenceComparaison {
  sorte: SorteDifference;
  avant: CoteDifference;
  apres: CoteDifference;
  /** Les quelques mots qui la précèdent et qui la suivent, dans la nouvelle version. */
  contexteAvant: string;
  contexteApres: string;
}

/** Deux pages mises en regard ; l'une manque quand une version a une page de plus à cet endroit. */
export interface RangeeComparaison {
  avant: number | null;
  apres: number | null;
}

export interface Comparaison {
  formatsAvant: FormatPage[];
  formatsApres: FormatPage[];
  /** Les différences, dans l'ordre de la nouvelle version (les 1 500 premières). */
  differences: DifferenceComparaison[];
  /** Différences trouvées en plus, non données. */
  enPlus: number;
  rangees: RangeeComparaison[];
  motsAvant: number;
  motsApres: number;
  motsCommuns: number;
  /** Pages sans texte (numérisées, sans texte reconnu) : rien n'y est comparé. */
  sansTexteAvant: number[];
  sansTexteApres: number[];
  /** Lignes d'en-tête et de pied de page laissées de côté. */
  entetesAvant: number;
  entetesApres: number;
}

export interface OptionsComparaison {
  /** Laisser de côté les en-têtes et pieds de page répétés (numéros de page, titre courant). */
  ignorerEntetes: boolean;
}

/** Traitement par lot (1.0.0) : les pages à marquer dans chaque PDF, qui n'ont pas tous le même nombre de pages. */
export type ReglePages = { sorte: "toutes" } | { sorte: "sauf-premiere" } | { sorte: "plages"; texte: string };

/** Ce qu'a fait la compression d'un lot, et la taille des PDF compressés, avant et après (octets). */
export interface LotCompression extends Conversions {
  avant: number;
  apres: number;
}

/** Ce qu'a fait la numérotation d'un lot, et le premier et le dernier numéro Bates posés. */
export interface LotMarques extends Conversions {
  bates: [number, number] | null;
}

/** Ce qu'a fait l'archivage d'un lot, et ce qui a changé dans chaque PDF archivé (son rang dans la liste). */
export interface LotPdfa extends Conversions {
  examens: { rang: number; examen: ExamenPdfa }[];
}

/** Compresse chaque PDF dans `dossier` (« … - compressé.pdf ») ; avancement par l'événement « progression-conversion ». */
export const compresserLot = (fichiers: string[], niveau: "legere" | "moyenne" | "forte", dossier: string, avance: ReglagesCompression | null = null) =>
  invoke<LotCompression>("compresser_lot", { fichiers, niveau, avance, dossier });

/** Protège chaque PDF par le même mot de passe, dans `dossier` (« … - protégé.pdf »). */
export const protegerLot = (fichiers: string[], options: OptionsProtection, dossier: string) => invoke<Conversions>("proteger_lot", { fichiers, options, dossier });

/** Retire le mot de passe de chaque PDF qui s'ouvre avec `motDePasse` (« … - sans mot de passe.pdf »). */
export const deverrouillerLot = (fichiers: string[], motDePasse: string, dossier: string) => invoke<Conversions>("deverrouiller_lot", { fichiers, motDePasse, dossier });

/** En-tête, pied de page, tampon ou filigrane sur chaque PDF (« … - marqué.pdf ») ; les numéros Bates se suivent. */
export const marquerLot = (fichiers: string[], options: OptionsMarques, regle: ReglePages, dossier: string) => invoke<LotMarques>("marquer_lot", { fichiers, options, regle, dossier });

/** Une copie PDF/A de chaque PDF (« … - PDF-A.pdf »). */
export const pdfaLot = (fichiers: string[], options: OptionsPdfa, dossier: string) => invoke<LotPdfa>("pdfa_lot", { fichiers, options, dossier });

/** Enchaîner des outils (1.6.0) : une étape de la chaîne, et les réglages de son outil. */
export type EtapeChaine =
  | { outil: "ocr" }
  | { outil: "marques"; options: OptionsMarques; regle: ReglePages }
  | { outil: "informationsCachees"; choix: ChoixInformations }
  | { outil: "compresser"; reglages: ReglagesCompression }
  | { outil: "pdfa"; options: OptionsPdfa }
  | { outil: "horodater"; valider: boolean }
  | { outil: "motDePasse"; options: OptionsProtection };

/** Les outils qu'une chaîne peut enchaîner. */
export type OutilChaine = EtapeChaine["outil"];

/** Où écrire les PDF : un seul, sous le nom choisi ; ou chacun dans un dossier, sous son nom suivi de `suffixe`. */
export type SortieChaine = { sorte: "fichier"; chemin: string } | { sorte: "dossier"; dossier: string; suffixe: string };

/** Où en est la chaîne : PDF faits, PDF en tout, l'étape en cours (son rang dans la chaîne), pages lues et à lire. */
export interface AvanceeChaine {
  fait: number;
  total: number;
  etape: number;
  page: number;
  pages: number;
}

/** Ce qu'une étape a fait d'un PDF. */
export type FaitChaine =
  | ({ outil: "ocr" } & BilanReconnaissance)
  | { outil: "marques"; pages: number }
  | { outil: "informationsCachees"; calquesRestants: number[] }
  | ({ outil: "compresser" } & Bilan)
  | ({ outil: "pdfa" } & ExamenPdfa)
  | { outil: "horodater" }
  | { outil: "motDePasse" };

/** Ce que la chaîne a fait d'un PDF écrit (son rang dans la liste) : sa taille avant et après, et ce qu'en a fait chaque étape. */
export interface RapportChaine {
  rang: number;
  avant: number;
  apres: number;
  faits: FaitChaine[];
}

/** Ce qu'a fait la chaîne : les PDF écrits, ceux en échec (l'étape est nommée), ce qu'elle a fait de chacun, les numéros Bates posés. */
export interface LotChaine extends Conversions {
  rapports: RapportChaine[];
  bates: [number, number] | null;
}

/** Les étapes, dans l'ordre, sur chaque PDF, écrit une fois à la fin ; avancement par l'événement « progression-chaine ». */
export const enchainerOutils = (fichiers: string[], etapes: EtapeChaine[], sortie: SortieChaine) => invoke<LotChaine>("enchainer_outils", { fichiers, etapes, sortie });

/** Vérifier l'accessibilité (1.6.0) : l'état d'une règle. « manuel » : à vérifier soi-même ; « sansObjet » : le PDF n'a rien de ce qu'elle regarde. */
export type EtatRegle = "reussi" | "echec" | "manuel" | "sansObjet";

export type CategorieRegle = "document" | "pages" | "formulaires" | "textesDeRemplacement" | "tableaux" | "listes" | "titres";

/** Une règle vérifiée : combien d'éléments en défaut, sur quelles pages (à partir de 1), quelques exemples. */
export interface RegleAccessibilite {
  cle: string;
  categorie: CategorieRegle;
  etat: EtatRegle;
  nombre: number;
  pages: number[];
  exemples: string[];
}

export interface VerificationAccessibilite {
  pages: number;
  balise: boolean;
  regles: RegleAccessibilite[];
}

/** Ce qui manque au PDF pour un lecteur d'écran, règle par règle ; rien n'est modifié. */
export const verifierAccessibilite = (chemin: string) => invoke<VerificationAccessibilite>("verifier_accessibilite", { chemin });

/** Rendre accessible (1.6.0) : une image à décrire (« p2-1 », ou « f3 » dans un PDF déjà balisé), sa page, sa place (fractions de la page) et sa description actuelle. */
export interface ImageADecrire {
  id: string;
  page: number;
  zone: { x: number; y: number; largeur: number; hauteur: number };
  alt: string | null;
}

export interface PreparationAccessibilite {
  /** Déjà balisé : ses balises sont gardées, ses figures reçoivent les descriptions. */
  balise: boolean;
  titre: string;
  langue: string | null;
  images: ImageADecrire[];
  signe: boolean;
  protege: boolean;
}

export interface DescriptionImage {
  id: string;
  texte: string;
  decorative: boolean;
}

export interface OptionsAccessibilite {
  titre: string;
  langue: string;
  images: DescriptionImage[];
}

export interface BilanAccessibilite {
  balise: boolean;
  titres: number;
  paragraphes: number;
  listes: number;
  tableaux: number;
  /** Pages en colonnes, lues colonne par colonne (1.7.0). */
  colonnes: number;
  imagesDecrites: number;
  imagesDecoratives: number;
  imagesSansDescription: number;
  decorations: number;
  liens: number;
  champs: number;
  commentaires: number;
  policesIncorporees: string[];
  medias: number;
  pdfua: boolean;
}

/** Le titre et la langue proposés, les images à décrire. */
export const preparerAccessibilite = (chemin: string) => invoke<PreparationAccessibilite>("preparer_accessibilite", { chemin });

/** Le PDF rendu accessible, écrit dans `sortie` : ce qui a été fait, et sa vérification. */
export const rendreAccessible = (chemin: string, options: OptionsAccessibilite, sortie: string) =>
  invoke<{ bilan: BilanAccessibilite; verification: VerificationAccessibilite }>("rendre_accessible", { chemin, options, sortie });

/** L'image (JPEG) d'une zone d'une page, en fractions de la page. */
export const apercuZone = (chemin: string, page: number, zone: ImageADecrire["zone"], dpi: number) =>
  invoke<ArrayBuffer>("apercu_zone", { chemin, page, zone, dpi });

/** Les chaînes enregistrées (JSON ; vide la première fois). */
export const lireChaines = () => invoke<string>("lire_chaines");

/** Enregistre les chaînes (JSON). */
export const enregistrerChaines = (contenu: string) => invoke<void>("enregistrer_chaines", { contenu });

/** Les PDF d'un dossier (outil « Rechercher dans des PDF »), rangés par chemin ; `enPlus` : il y en avait davantage. */
export interface ListePdf {
  fichiers: string[];
  enPlus: boolean;
}

/**
 * Un passage trouvé : sa page (à partir de 0), le rang de l'occurrence dans la page (comme le lecteur
 * les compte), et le texte autour ; `debutCoupe`, `finCoupee` : le contexte continue au-delà.
 */
export interface PassageTrouve {
  page: number;
  rang: number;
  avant: string;
  texte: string;
  apres: string;
  debutCoupe: boolean;
  finCoupee: boolean;
}

/** Ce que la recherche a trouvé dans un PDF : tous les passages comptés, les 50 premiers donnés. */
export interface TrouvesPdf {
  pages: number;
  /** Aucune page n'a de texte (un PDF numérisé) : rien n'y a été cherché. */
  sansTexte: boolean;
  nombre: number;
  passages: PassageTrouve[];
}

/** Les PDF d'un dossier, ses sous-dossiers compris si demandé. */
export const listerPdfDossier = (dossier: string, sousDossiers: boolean) => invoke<ListePdf>("lister_pdf_dossier", { dossier, sousDossiers });

/** Les passages d'un PDF où se trouve `requete` (cherchée comme dans le lecteur) ; `entiers` : mots entiers seulement. */
export const chercherDansPdf = (chemin: string, requete: string, entiers: boolean) => invoke<TrouvesPdf>("chercher_dans_pdf", { chemin, requete, entiers });

/** Compare l'ancienne version d'un PDF (`avant`) à la nouvelle (`apres`), telles qu'elles s'affichent. */
export const comparerPdf = (avant: string, apres: string, options: OptionsComparaison) => invoke<Comparaison>("comparer_pdf", { avant, apres, options });

/** Le fichier d'une personne : ses pages (à partir de 0), et son mot de passe s'il faut le protéger. */
export interface FichierPersonne {
  nom: string;
  pages: number[];
  motDePasse?: string;
}

/** Fichiers créés : le dossier, et le chemin de chaque fichier dans l'ordre demandé. */
export interface Separation {
  dossier: string;
  fichiers: string[];
}

/** Un PDF par personne, dans le dossier `sousDossier` de `dossier`. */
export const separerParPersonne = (chemin: string, personnes: FichierPersonne[], dossier: string, sousDossier: string) =>
  invoke<Separation>("separer_par_personne", { chemin, personnes, dossier, sousDossier });

/** Un message à envoyer : destinataire(s), objet, texte, pièces jointes (chemins complets). */
export interface Message {
  a: string;
  objet: string;
  texte: string;
  pieces: string[];
}

export type ModeEnvoi = "brouillons" | "direct";

/** Ce que l'envoi a fait : messages réussis, et ceux qui ont échoué (rang, raison). */
export interface BilanEnvoi {
  reussis: number;
  echecs: { rang: number; message: string }[];
}

/** Prépare dans Outlook (Brouillons), ou dans Mail sous macOS, ou envoie les messages ; l'avancement arrive par l'événement « progression-envoi ». */
export const envoyerParOutlook = (messages: Message[], mode: ModeEnvoi) => invoke<BilanEnvoi>("envoyer_par_outlook", { messages, mode });

/** Compte d'envoi de la messagerie (SMTP) ; le mot de passe, lui, est gardé par le système. */
export interface CompteMessagerie {
  serveur: string;
  port: number;
  chiffrement: "starttls" | "ssl" | "aucun";
  /** Identifiant de connexion, le plus souvent l'adresse ; vide : serveur sans mot de passe. */
  identifiant: string;
  /** Adresse de l'expéditeur. */
  adresse: string;
  /** Nom affiché aux destinataires (facultatif). */
  nom: string;
}

/** Envoie les messages par la messagerie, sans Outlook ; l'avancement arrive par l'événement « progression-envoi ». */
export const envoyerParMessagerie = (compte: CompteMessagerie, messages: Message[]) => invoke<BilanEnvoi>("envoyer_par_messagerie", { compte, messages });

/** Vérifie la connexion et l'identification, sans rien envoyer ; `motDePasse` : celui saisi, sinon celui gardé par le système. */
export const testerMessagerie = (compte: CompteMessagerie, motDePasse: string | null) => invoke<void>("tester_messagerie", { compte, motDePasse });

/** Un mot de passe de messagerie est-il gardé par le système ? */
export const motDePasseMessagerieEnregistre = () => invoke<boolean>("mot_de_passe_messagerie_enregistre");

/** Garde le mot de passe de la messagerie dans le coffre du système ; vide : l'oublie. */
export const enregistrerMotDePasseMessagerie = (motDePasse: string) => invoke<void>("enregistrer_mot_de_passe_messagerie", { motDePasse });

/** Réglages de la messagerie (JSON ; vide la première fois). */
export const lireMessagerie = () => invoke<string>("lire_messagerie");

/** Enregistre les réglages de la messagerie (JSON, sans le mot de passe). */
export const enregistrerMessagerie = (contenu: string) => invoke<void>("enregistrer_messagerie", { contenu });

/** Enchaînements enregistrés (JSON ; vide la première fois). */
export const lireEnchainements = () => invoke<string>("lire_enchainements");

/** Enregistre les enchaînements (JSON). */
export const enregistrerEnchainements = (contenu: string) => invoke<void>("enregistrer_enchainements", { contenu });

/** Fichiers créés par une conversion, et ceux qui n'ont pas pu l'être (rang dans la liste donnée, raison). */
export interface Conversions {
  crees: string[];
  echecs: { rang: number; message: string }[];
}

/** Documents Word, Excel, PowerPoint en PDF dans `dossier` ; avancement par l'événement « progression-conversion ». */
export const officeEnPdf = (fichiers: string[], dossier: string) => invoke<Conversions>("office_en_pdf", { fichiers, dossier });

/** PDF en documents Word modifiables dans `dossier` ; avancement par l'événement « progression-conversion ». */
export const pdfEnWord = (fichiers: string[], dossier: string) => invoke<Conversions>("pdf_en_word", { fichiers, dossier });
/** Le texte de PDF dans des fichiers texte (« nom.txt ») ; celui des pages numérisées est reconnu si demandé (progression-conversion). */
export const pdfEnTexte = (fichiers: string[], dossier: string, reconnaitre: boolean) => invoke<Conversions>("pdf_en_texte", { fichiers, dossier, reconnaitre });
/** PDF en Excel : une feuille par page, ou toutes les pages sur une seule ; le texte des pages numérisées reconnu si demandé. */
export interface OptionsExcel {
  uneFeuille: boolean;
  reconnaitre: boolean;
}
/** Les tableaux de PDF dans des classeurs Excel (« nom.xlsx ») ; avancement par l'événement « progression-conversion ». */
export const pdfEnExcel = (fichiers: string[], dossier: string, options: OptionsExcel) => invoke<Conversions>("pdf_en_excel", { fichiers, dossier, options });
/** PDF en présentations PowerPoint modifiables (« nom.pptx »), une diapositive par page ; avancement par l'événement « progression-conversion ». */
export const pdfEnPowerpoint = (fichiers: string[], dossier: string) => invoke<Conversions>("pdf_en_powerpoint", { fichiers, dossier });
/** Page web en PDF (1.4.0) : le papier et son orientation. */
export interface OptionsPageWeb {
  papier: "a4" | "lettre";
  paysage: boolean;
}
/** Enregistre la page web `adresse` en PDF dans `sortie` (une adresse qui mène à un PDF le télécharge) ; rend le chemin du fichier écrit. */
export const pageWebEnPdf = (adresse: string, sortie: string, options: OptionsPageWeb) => invoke<string>("page_web_en_pdf", { adresse, sortie, options });
/** PDF numérisés rendus cherchables (OCR, moteur du système) : chacun devient « … - texte reconnu.pdf » dans `dossier`. */
export const reconnaitreTexte = (fichiers: string[], dossier: string) => invoke<Conversions>("reconnaitre_texte", { fichiers, dossier });
/** Le PDF semble-t-il numérisé (aucun texte sur ses premières pages) ? */
export const sembleNumerise = (chemin: string) => invoke<boolean>("semble_numerise", { chemin });
/** Ce qu'a donné la reconnaissance du texte d'un PDF. */
export interface BilanReconnaissance {
  /** Pages sans texte, confiées au moteur. */
  pagesLues: number;
  /** Parmi elles, celles où il a reconnu du texte. */
  pagesReconnues: number;
  mots: number;
}
/** Reconnaît, en mémoire seulement, le texte des pages numérisées du PDF (progression-reconnaissance : pages lues, pages à lire). */
export const reconnaitreLecture = (chemin: string) => invoke<BilanReconnaissance>("reconnaitre_lecture", { chemin });
/** Enregistre le PDF du lecteur tel qu'il est en mémoire (texte reconnu, retouches). */
export const enregistrerLecture = (chemin: string, sortie: string) => invoke<void>("enregistrer_lecture", { chemin, sortie });

/** Ce qu'un scanner sait faire : vitre, chargeur de documents, recto verso par le chargeur. */
export interface SourcesScanner {
  vitre: boolean;
  chargeur: boolean;
  rectoVerso: boolean;
}
/** Un scanner de l'ordinateur ; ses sources quand on les connaît (sur Mac, après une première numérisation). */
export interface Scanner {
  id: string;
  nom: string;
  sources: SourcesScanner | null;
}
export type SourceNumerisation = "vitre" | "chargeur";
export type CouleurNumerisation = "couleur" | "gris" | "noir-et-blanc";
export interface ReglagesNumerisation {
  scanner: string;
  source: SourceNumerisation;
  rectoVerso: boolean;
  couleur: CouleurNumerisation;
  /** Points par pouce ; le scanner prend la plus proche des siennes. */
  resolution: number;
}
/** Une page numérisée : son image (dossier de travail) et sa résolution réelle. */
export interface PageNumerisee {
  chemin: string;
  resolution: number;
}
export interface Numerisation {
  pages: PageNumerisee[];
  sources: SourcesScanner | null;
  /** Arrêtée par l'utilisateur ; les pages déjà numérisées sont gardées. */
  annulee: boolean;
  /** Ce qui a arrêté le scanner après quelques pages. */
  interrompue: string | null;
}
export interface BilanNumerisation {
  pages: number;
  texte: BilanReconnaissance | null;
  /** Pourquoi le texte n'a pas été reconnu ; le PDF est enregistré sans. */
  sansTexte: string | null;
}
/** Les scanners de l'ordinateur, branchés ou sur le réseau. */
export const scanners = () => invoke<Scanner[]>("scanners");
/** Numérise (avancement par l'événement « progression-numerisation » : pages numérisées). */
export const numeriser = (reglages: ReglagesNumerisation) => invoke<Numerisation>("numeriser", { reglages });
/** Arrête la numérisation en cours ; les pages déjà numérisées sont gardées. */
export const annulerNumerisation = () => invoke<void>("annuler_numerisation");
/** Le PDF des pages numérisées, à leur taille réelle, avec leur texte reconnu si demandé (progression-reconnaissance). */
export const enregistrerNumerisation = (pages: { chemin: string; rotation: number; resolution: number }[], reconnaitre: boolean, sortie: string) =>
  invoke<BilanNumerisation>("enregistrer_numerisation", { pages, reconnaitre, sortie });
/** Efface les pages numérisées. */
export const oublierNumerisation = () => invoke<void>("oublier_numerisation");

/** Ce qui permet de convertir les documents Office sur ce PC. */
export interface Convertisseurs {
  /** Microsoft Word est inscrit (il peut toutefois ne pas répondre). */
  word: boolean;
  /** Word, Excel ou PowerPoint est inscrit. */
  office: boolean;
  libreoffice: boolean;
  /** LibreOffice peut être installé d'ici (winget, Windows). */
  installable: boolean;
}

/** Ce qui permet de convertir les documents Office sur ce PC (Office, LibreOffice, installation possible de LibreOffice). */
export const convertisseursOffice = () => invoke<Convertisseurs>("convertisseurs_office");

/** Installe LibreOffice par son installateur officiel : plusieurs minutes, et l'accord d'un administrateur demandé par Windows. */
export const installerLibreoffice = () => invoke<void>("installer_libreoffice");

/** Ouvre la page de téléchargement officielle de LibreOffice dans le navigateur. */
export const ouvrirPageLibreoffice = () => invoke<void>("ouvrir_page_libreoffice");

/** Ouvre un fichier créé par l'application (PDF, document Word, image) dans l'application habituelle, ou un dossier. */
export const ouvrirFichier = (chemin: string) => invoke<void>("ouvrir_fichier", { chemin });

/** Affiche un fichier dans son dossier (Explorateur, Finder), sélectionné ; un dossier est simplement ouvert. */
export const montrerDansDossier = (chemin: string) => invoke<void>("montrer_dans_dossier", { chemin });

/** Réglages de confidentialité : recherche des mises à jour, statistiques anonymes. */
export interface Confidentialite {
  /** Chercher les nouvelles versions au démarrage, puis chaque jour. */
  misesAJour: boolean;
  /** Statistiques anonymes acceptées ; null tant que la question n'a pas reçu de réponse. */
  statistiques: boolean | null;
  /** Cette copie d'Automat-PDF peut envoyer des statistiques ; sinon, la question n'est pas posée. */
  statistiquesPossibles: boolean;
}

/** Réglages de confidentialité. */
export const lireConfidentialite = () => invoke<Confidentialite>("lire_confidentialite");

/** Change les réglages donnés (les autres restent tels quels) ; renvoie les réglages à jour. */
export const reglerConfidentialite = (reglage: { misesAJour?: boolean; statistiques?: boolean }) =>
  invoke<Confidentialite>("regler_confidentialite", { misesAJour: reglage.misesAJour ?? null, statistiques: reglage.statistiques ?? null });

/** Envoie le signal d'ouverture si l'utilisateur a accepté les statistiques (une fois par lancement) ; true s'il est parti. */
export const signalerOuverture = (langue: string) => invoke<boolean>("signaler_ouverture", { langue });

/** Ouvre la page de la dernière version publiée dans le navigateur. */
export const ouvrirPageDesVersions = () => invoke<void>("ouvrir_page_des_versions");

/** Relance l'application (macOS : la mise à jour installée ne sert qu'une fois l'application rouverte). */
export const relancer = () => invoke<void>("relancer");

/** Fichiers confiés par le système (clic droit dans l'Explorateur ou le Finder, « Ouvrir avec », icône du Dock) : l'outil demandé et les fichiers. */
export interface Recus {
  outil: string | null;
  fichiers: string[];
}

/** Fichiers confiés avant que l'interface soit prête (au lancement, et par les lancements suivants arrivés entre-temps), remis une seule fois ; les autres arrivent par l'événement « fichiers-recus ». */
export const recusAuLancement = () => invoke<Recus[]>("recus_au_lancement");

/** Erreur du cœur (message et détails) ou de l'interface, sous une même forme. */
export function enErreur(erreur: unknown): Erreur {
  if (typeof erreur === "object" && erreur !== null && "message" in erreur) {
    const { message, details, motif } = erreur as Partial<Erreur>;
    return { message: String(message), details: Array.isArray(details) ? details : [], ...(typeof motif === "string" ? { motif } : {}) };
  }
  return { message: String(erreur), details: [] };
}
