//! Commandes appelées par l'interface (`invoke`) : elles délèguent à `operations`, hors du fil
//! principal pour ne jamais figer la fenêtre.

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::annotations::Annotation;
use crate::caviardage::{ModeCaviardage, PageACaviarder, Rapport, Zone};
use crate::commentaires::{Commentaire, Retouches};
use crate::compression::{Bilan, Niveau, ReglagesCompression};
use crate::confidentialite::Confidentialite;
use crate::envoi::{BilanEnvoi, Message};
use crate::erreur::Erreur;
use crate::formulaires::Formulaire;
use crate::images::OptionsImages;
use crate::images_pdf::PlaceImage;
use crate::imposition::Disposition;
use crate::impression::{Feuille, Imprimante, OptionsImpression, Reglages};
use crate::lecteur_defaut::{Demande, EtatLecteur};
use crate::libreoffice::Convertisseurs;
use crate::marques::{OptionsMarques, Placement};
use crate::messagerie::Compte;
use crate::navigation::Navigation;
use crate::office::Conversions;
use crate::operations::{
    self, FichierPersonne, ImageChoisie, PageChoisie, Reception, Recus, Separation,
};
use crate::outlook::ModeEnvoi;
use crate::rendu::{FormatImage, FormatPage};
use crate::securite::OptionsProtection;
use crate::signatures::SignaturePdf;

async fn en_arriere_plan<T: Send + 'static>(
    travail: impl FnOnce() -> Result<T, Erreur> + Send + 'static,
) -> Result<T, Erreur> {
    tauri::async_runtime::spawn_blocking(travail)
        .await
        .map_err(|erreur| Erreur::simple(format!("Le traitement a été interrompu : {erreur}")))?
}

/// Contenu brut d'une liste choisie par l'utilisateur ; elle est décodée dans l'interface.
#[tauri::command]
pub async fn lire_liste(chemin: String) -> Result<Response, Erreur> {
    en_arriere_plan(move || operations::lire_liste(&chemin).map(Response::new)).await
}

/// Nombre de pages d'un PDF choisi par l'utilisateur.
#[tauri::command]
pub async fn infos_pdf(chemin: String) -> Result<usize, Erreur> {
    en_arriere_plan(move || operations::infos_pdf(&chemin)).await
}

/// Fusionne des PDF, dans l'ordre donné, dans le fichier `sortie`.
#[tauri::command]
pub async fn fusionner_pdf(chemins: Vec<String>, sortie: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::fusionner_pdf(&chemins, &sortie)).await
}

/// Sépare un PDF en fichiers de `pages_par_fichier` pages, dans un nouveau dossier (chemin renvoyé).
#[tauri::command]
pub async fn separer_pdf(
    chemin: String,
    pages_par_fichier: usize,
    noms: Vec<String>,
    dossier: String,
    sous_dossier: String,
) -> Result<String, Erreur> {
    en_arriere_plan(move || {
        operations::separer_pdf(&chemin, pages_par_fichier, &noms, &dossier, &sous_dossier)
    })
    .await
}

/// Taille de chaque page d'un PDF, pour placer les vignettes avant leur rendu.
#[tauri::command]
pub async fn pages_pdf(chemin: String) -> Result<Vec<FormatPage>, Erreur> {
    en_arriere_plan(move || operations::pages_pdf(&chemin)).await
}

/// Image JPEG d'une page (vignette ou aperçu).
#[tauri::command]
pub async fn vignette_pdf(chemin: String, page: usize, largeur: u32) -> Result<Response, Erreur> {
    en_arriere_plan(move || operations::vignette_pdf(&chemin, page, largeur).map(Response::new))
        .await
}

/// Enregistre un PDF fait des pages choisies, dans l'ordre.
#[tauri::command]
pub async fn enregistrer_pages(pages: Vec<PageChoisie>, sortie: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::enregistrer_pages(&pages, &sortie)).await
}

/// Un PDF par page choisie, dans un nouveau dossier (chemin renvoyé).
#[tauri::command]
pub async fn extraire_pages(
    chemin: String,
    pages: Vec<usize>,
    dossier: String,
    sous_dossier: String,
) -> Result<String, Erreur> {
    en_arriere_plan(move || operations::extraire_pages(&chemin, &pages, &dossier, &sous_dossier))
        .await
}

/// Copie dans le presse-papiers l'image d'une zone de page (lecteur, « Capturer »).
#[tauri::command]
pub async fn copier_zone(chemin: String, page: usize, zone: Zone, dpi: u32) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::copier_zone(&chemin, page, zone, dpi)).await
}

/// Enregistre l'image d'une zone de page (PNG ou JPG, d'après l'extension de `sortie`).
#[tauri::command]
pub async fn enregistrer_zone_image(
    chemin: String,
    page: usize,
    zone: Zone,
    dpi: u32,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::enregistrer_zone_image(&chemin, page, zone, dpi, &sortie))
        .await
}

/// Enregistre un PDF qui ne garde que la zone ; `true` : elle y a été reprise en image.
#[tauri::command]
pub async fn enregistrer_zone_pdf(
    chemin: String,
    page: usize,
    zone: Zone,
    sortie: String,
) -> Result<bool, Erreur> {
    en_arriere_plan(move || operations::enregistrer_zone_pdf(&chemin, page, zone, &sortie)).await
}

/// Recadre les pages choisies (vide : toutes) sur la zone (sans zone : chacune sur son contenu),
/// en un nouveau PDF.
#[tauri::command]
pub async fn recadrer_pdf(
    chemin: String,
    pages: Vec<usize>,
    zone: Option<Zone>,
    sortie: String,
) -> Result<crate::capture::Recadrage, Erreur> {
    en_arriere_plan(move || operations::recadrer_pdf(&chemin, &pages, zone, &sortie)).await
}

/// Le cadre de ce qui est dessiné sur une page (pour en retirer les marges) ; rien : page blanche.
#[tauri::command]
pub async fn bords_du_contenu(chemin: String, page: usize) -> Result<Option<Zone>, Erreur> {
    en_arriere_plan(move || operations::bords_du_contenu(&chemin, page)).await
}

/// Les images que chaque page dessine elle-même, dans le PDF tel qu'il a été ouvert (1.3.0).
#[tauri::command]
pub async fn images_modifiables(
    chemin: String,
) -> Result<Vec<Vec<crate::images_edition::ImageModifiable>>, Erreur> {
    en_arriere_plan(move || operations::images_modifiables(&chemin)).await
}

/// La place des images d'une page (lecteur : le clic droit sur une photo).
#[tauri::command]
pub async fn places_images(chemin: String, page: usize) -> Result<Vec<PlaceImage>, Erreur> {
    en_arriere_plan(move || operations::places_images(&chemin, page)).await
}

/// Enregistre une image d'une page dans sa définition d'origine (JPG ou PNG, d'après l'extension).
#[tauri::command]
pub async fn enregistrer_image_pdf(
    chemin: String,
    page: usize,
    cle: String,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::enregistrer_image_pdf(&chemin, page, &cle, &sortie)).await
}

/// Copie dans le presse-papiers une image d'une page, dans sa définition d'origine.
#[tauri::command]
pub async fn copier_image_pdf(chemin: String, page: usize, cle: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::copier_image_pdf(&chemin, page, &cle)).await
}

/// Les images de chaque PDF, dans un dossier « nom - images extraites » créé dans `dossier`.
/// L'avancement est annoncé par l'événement `progression-conversion` : fichiers faits, fichiers.
#[tauri::command]
pub async fn extraire_images<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    dossier: String,
    ignorer_petites: bool,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::images_pdf::extraire(&fichiers, &dossier, ignorer_petites, |fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Copie un texte dans le presse-papiers (le texte d'une zone capturée).
#[tauri::command]
pub async fn copier_texte(texte: String) -> Result<(), Erreur> {
    en_arriere_plan(move || crate::capture::copier_texte(&texte)).await
}

/// Vignette JPEG d'une image (redressée).
#[tauri::command]
pub async fn vignette_image(chemin: String, largeur: u32) -> Result<Response, Erreur> {
    en_arriere_plan(move || operations::vignette_image(&chemin, largeur).map(Response::new)).await
}

/// Enregistre un PDF fait des images choisies, une par page.
#[tauri::command]
pub async fn images_en_pdf(
    images: Vec<ImageChoisie>,
    options: OptionsImages,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::images_en_pdf(&images, options, &sortie)).await
}

/// Pages d'un PDF en images, dans un nouveau dossier (chemin renvoyé).
#[tauri::command]
pub async fn pdf_en_images(
    chemin: String,
    pages: Vec<usize>,
    format: FormatImage,
    dpi: u32,
    dossier: String,
) -> Result<String, Erreur> {
    en_arriere_plan(move || operations::pdf_en_images(&chemin, &pages, format, dpi, &dossier)).await
}

/// Enregistre le PDF mis en page (2 ou 4 par feuille, à la suite ou répétées, livret, format A4).
#[tauri::command]
pub async fn imposer_pdf(
    chemin: String,
    disposition: Disposition,
    repeter: bool,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::imposer_pdf(&chemin, disposition, repeter, &sortie)).await
}

/// Enregistre le PDF avec numéros de page et tampon.
#[tauri::command]
pub async fn marquer_pdf(
    chemin: String,
    options: OptionsMarques,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::marquer_pdf(&chemin, &options, &sortie)).await
}

/// Aperçu (JPEG) d'une page avec son numéro et son tampon.
#[tauri::command]
pub async fn apercu_marques(
    chemin: String,
    page: usize,
    options: OptionsMarques,
    largeur: u32,
) -> Result<Response, Erreur> {
    en_arriere_plan(move || {
        operations::apercu_marques(&chemin, page, &options, largeur).map(Response::new)
    })
    .await
}

/// Enregistre le PDF avec une image (signature, cachet) posée sur les pages choisies.
#[tauri::command]
pub async fn apposer_image(
    chemin: String,
    image: String,
    placement: Placement,
    pages: Vec<usize>,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::apposer_image(&chemin, &image, placement, &pages, &sortie))
        .await
}

/// Enregistre le PDF avec les annotations faites dans le lecteur.
#[tauri::command]
pub async fn annoter_pdf(
    chemin: String,
    annotations: Vec<Annotation>,
    sortie: String,
    aplatir: Option<bool>,
    retouches: Option<Retouches>,
) -> Result<(), Erreur> {
    en_arriere_plan(move || {
        operations::annoter_pdf(
            &chemin,
            &annotations,
            &sortie,
            aplatir.unwrap_or(false),
            retouches.as_ref(),
        )
    })
    .await
}

/// Ce que deviendra une correction du lecteur : écrite dans la police du document (son tracé),
/// ou dans une police proche.
#[tauri::command]
pub async fn apercu_correction(
    chemin: String,
    correction: Annotation,
) -> Result<crate::annotations::ApercuCorrection, Erreur> {
    en_arriere_plan(move || operations::apercu_correction(&chemin, &correction)).await
}

/// Contenu brut d'une image, pour l'afficher telle quelle.
#[tauri::command]
pub async fn lire_image(chemin: String) -> Result<Response, Erreur> {
    en_arriere_plan(move || operations::lire_image(&chemin).map(Response::new)).await
}

/// Enregistre le PDF caviardé ; renvoie les pages remplacées par leur image.
#[tauri::command]
pub async fn caviarder_pdf(
    chemin: String,
    pages: Vec<PageACaviarder>,
    mode: ModeCaviardage,
    sortie: String,
) -> Result<Rapport, Erreur> {
    en_arriere_plan(move || operations::caviarder_pdf(&chemin, &pages, mode, &sortie)).await
}

/// Ce que le PDF garde en plus de ce que montrent ses pages (informations cachées).
#[tauri::command]
pub async fn inventaire_informations(
    chemin: String,
) -> Result<crate::informations_cachees::Inventaire, Erreur> {
    en_arriere_plan(move || operations::inventaire_informations(&chemin)).await
}

/// Enregistre dans `sortie` le PDF sans les informations cachées choisies.
#[tauri::command]
pub async fn retirer_informations(
    chemin: String,
    choix: crate::informations_cachees::Choix,
    sortie: String,
) -> Result<crate::informations_cachees::Retrait, Erreur> {
    en_arriere_plan(move || operations::retirer_informations(&chemin, choix, &sortie)).await
}

/// Ce que l'enregistrement en PDF/A changerait.
#[tauri::command]
pub async fn examiner_pdfa(
    chemin: String,
    options: crate::pdfa::OptionsPdfa,
) -> Result<crate::pdfa::Examen, Erreur> {
    en_arriere_plan(move || operations::examiner_pdfa(&chemin, options)).await
}

/// Enregistre dans `sortie` la copie du PDF au format PDF/A.
#[tauri::command]
pub async fn convertir_pdfa(
    chemin: String,
    options: crate::pdfa::OptionsPdfa,
    sortie: String,
) -> Result<crate::pdfa::Examen, Erreur> {
    en_arriere_plan(move || operations::convertir_pdfa(&chemin, options, &sortie)).await
}

/// Taille d'un fichier, en octets.
#[tauri::command]
pub async fn taille_fichier(chemin: String) -> Result<u64, Erreur> {
    en_arriere_plan(move || operations::taille_fichier(&chemin)).await
}

/// Enregistre le PDF protégé par mot de passe.
#[tauri::command]
pub async fn proteger_pdf(
    chemin: String,
    options: OptionsProtection,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::proteger_pdf(&chemin, &options, &sortie)).await
}

/// Enregistre le PDF sans son mot de passe.
#[tauri::command]
pub async fn deverrouiller_pdf(
    chemin: String,
    mot_de_passe: String,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::deverrouiller_pdf(&chemin, &mot_de_passe, &sortie)).await
}

/// Imprime le PDF du lecteur (avec ses annotations en cours) : sous Windows avec les choix de la
/// fenêtre d'impression d'Automat-PDF, sur Mac par celle de macOS ; `false` : l'utilisateur a annulé.
#[tauri::command]
pub async fn imprimer_pdf(
    app: AppHandle,
    fenetre: tauri::WebviewWindow,
    chemin: String,
    annotations: Vec<Annotation>,
    options: Option<OptionsImpression>,
) -> Result<bool, Erreur> {
    en_arriere_plan(move || {
        operations::imprimer_pdf(&app, &fenetre, &chemin, &annotations, options.as_ref())
    })
    .await
}

/// Les imprimantes de l'ordinateur, celle par défaut en tête (Windows).
#[tauri::command]
pub async fn imprimantes() -> Result<Vec<Imprimante>, Erreur> {
    en_arriere_plan(operations::imprimantes).await
}

/// La feuille telle que l'imprimante la prendra, pour l'aperçu (Windows).
#[tauri::command]
pub async fn feuille_imprimante(options: OptionsImpression) -> Result<Feuille, Erreur> {
    en_arriere_plan(move || operations::feuille_imprimante(&options)).await
}

/// Les réglages du pilote de l'imprimante, dans sa propre fenêtre ; `None` : annulés (Windows).
#[tauri::command]
pub async fn proprietes_imprimante(
    app: AppHandle,
    fenetre: tauri::WebviewWindow,
    imprimante: String,
    pilote: Vec<u8>,
) -> Result<Option<Reglages>, Erreur> {
    en_arriere_plan(move || operations::proprietes_imprimante(&app, &fenetre, &imprimante, &pilote))
        .await
}

/// Automat-PDF ouvre-t-il les PDF du système ? Et peut-il le proposer ?
#[tauri::command]
pub async fn lecteur_par_defaut(app: AppHandle) -> EtatLecteur {
    en_arriere_plan(move || Ok::<_, Erreur>(operations::lecteur_par_defaut(&app)))
        .await
        .unwrap_or(EtatLecteur {
            possible: false,
            par_defaut: false,
        })
}

/// Propose de faire d'Automat-PDF le lecteur des PDF, par la fenêtre du système.
#[tauri::command]
pub async fn devenir_lecteur_par_defaut(
    app: AppHandle,
    fenetre: tauri::WebviewWindow,
) -> Result<Demande, Erreur> {
    en_arriere_plan(move || operations::devenir_lecteur_par_defaut(&app, &fenetre)).await
}

/// Les commentaires déjà présents dans un PDF reçu, pour la liste du lecteur.
#[tauri::command]
pub async fn commentaires_pdf(chemin: String) -> Result<Vec<Commentaire>, Erreur> {
    en_arriere_plan(move || operations::commentaires_pdf(&chemin)).await
}

/// Les champs du formulaire d'un PDF, pour le lecteur.
#[tauri::command]
pub async fn formulaire_pdf(chemin: String) -> Result<Formulaire, Erreur> {
    en_arriere_plan(move || operations::formulaire_pdf(&chemin)).await
}

/// Les champs que les pages d'un PDF proposent pour en faire un formulaire (1.0.0) : lignes à
/// remplir, cases vides d'un tableau, cadres, cases à cocher ; rien n'est écrit dans le PDF.
#[tauri::command]
pub async fn detecter_champs(
    chemin: String,
) -> Result<Vec<crate::preparation::ChampPropose>, Erreur> {
    en_arriere_plan(move || {
        crate::preparation::detecter(
            crate::memoire::origine(&chemin)?,
            &operations::nom_de(&chemin),
        )
    })
    .await
}

/// Les signatures numériques d'un PDF, vérifiées.
#[tauri::command]
pub async fn signatures_pdf(chemin: String) -> Result<Vec<SignaturePdf>, Erreur> {
    en_arriere_plan(move || operations::signatures_pdf(&chemin)).await
}

/// La version d'un PDF qu'a signée une signature, écrite dans le dossier temporaire pour l'ouvrir.
#[tauri::command]
pub async fn version_signee(chemin: String, fin: usize) -> Result<String, Erreur> {
    let dossier = std::env::temp_dir()
        .join("Automat-PDF")
        .join("Versions signées");
    en_arriere_plan(move || operations::version_signee(&chemin, fin, &dossier)).await
}

/// Retouches du lecteur, en mémoire seulement : commentaires du PDF supprimés ou changés, champs
/// du formulaire remplis.
#[tauri::command]
pub async fn retoucher_lecture(chemin: String, retouches: Retouches) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::retoucher_lecture(&chemin, &retouches)).await
}

/// Les titres d'un PDF, pour en faire des signets (1.5.0) ; rien n'est écrit dans le PDF.
#[tauri::command]
pub async fn titres_pdf(chemin: String) -> Result<Vec<crate::titres::TitreTrouve>, Erreur> {
    en_arriere_plan(move || operations::titres_pdf(&chemin)).await
}

/// Signets, liens, pièces jointes et calques d'un PDF, pour le lecteur.
#[tauri::command]
pub async fn navigation_pdf(chemin: String) -> Result<Navigation, Erreur> {
    en_arriere_plan(move || operations::navigation_pdf(&chemin)).await
}

/// Affichage des calques choisi dans le lecteur (`None` : celui du PDF), en mémoire seulement.
#[tauri::command]
pub async fn calques_lecture(
    chemin: String,
    choix: Option<Vec<crate::calques::Visibilite>>,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::calques_lecture(&chemin, choix)).await
}

/// Enregistre dans `sortie` une pièce jointe du PDF (son rang et son nom, dans la liste du lecteur).
#[tauri::command]
pub async fn enregistrer_piece_jointe(
    chemin: String,
    rang: usize,
    nom: String,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::enregistrer_piece_jointe(&chemin, rang, &nom, &sortie))
        .await
}

/// Le contenu d'une vidéo ou d'un son du PDF (1.4.0), désigné par son rang et son nom : le lecteur
/// le joue sur sa page.
#[tauri::command]
pub async fn lire_media(chemin: String, rang: usize, nom: String) -> Result<Response, Erreur> {
    en_arriere_plan(move || operations::lire_media(&chemin, rang, &nom).map(Response::new)).await
}

/// Enregistre dans `sortie` une vidéo ou un son du PDF.
#[tauri::command]
pub async fn enregistrer_media(
    chemin: String,
    rang: usize,
    nom: String,
    sortie: String,
) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::enregistrer_media(&chemin, rang, &nom, &sortie)).await
}

/// Enregistre toutes les pièces jointes du PDF dans `dossier` ; rend les fichiers écrits.
#[tauri::command]
pub async fn enregistrer_pieces_jointes(
    chemin: String,
    dossier: String,
) -> Result<Vec<String>, Erreur> {
    en_arriere_plan(move || operations::enregistrer_pieces_jointes(&chemin, &dossier)).await
}

/// Une pièce jointe PDF, écrite dans le dossier temporaire pour l'ouvrir dans le lecteur.
#[tauri::command]
pub async fn ouvrir_piece_jointe(
    chemin: String,
    rang: usize,
    nom: String,
) -> Result<String, Erreur> {
    let dossier = std::env::temp_dir()
        .join("Automat-PDF")
        .join("Pièces jointes");
    en_arriere_plan(move || operations::ouvrir_piece_jointe(&chemin, rang, &nom, &dossier)).await
}

/// Ouvre le lien d'un PDF (page web, e-mail), après l'accord de l'utilisateur dans le lecteur.
#[tauri::command]
pub async fn ouvrir_lien(adresse: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::ouvrir_lien(&adresse)).await
}

/// Oublie le contenu déchiffré d'un PDF : son onglet s'est fermé dans le lecteur.
#[tauri::command]
pub fn reverrouiller_lecture(chemin: String) {
    operations::reverrouiller_lecture(&chemin);
}

/// Ouvre dans le lecteur un PDF protégé par un mot de passe : déchiffré en mémoire seulement.
#[tauri::command]
pub async fn deverrouiller_lecture(chemin: String, mot_de_passe: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::deverrouiller_lecture(&chemin, &mot_de_passe)).await
}

/// Enregistre le PDF allégé ; renvoie ce que la compression a fait. `avance` : les réglages
/// avancés (1.5.0), à la place de ceux du niveau.
#[tauri::command]
pub async fn compresser_pdf(
    chemin: String,
    niveau: Niveau,
    avance: Option<ReglagesCompression>,
    sortie: String,
) -> Result<Bilan, Erreur> {
    let reglages = avance.unwrap_or_else(|| niveau.reglages());
    en_arriere_plan(move || operations::compresser_pdf(&chemin, reglages, &sortie)).await
}

/// Ce qui pèse dans un PDF (1.5.0) : la place de chaque sorte de contenu, les images et les
/// polices les plus lourdes.
#[tauri::command]
pub async fn poids_pdf(chemin: String) -> Result<crate::poids::Poids, Erreur> {
    en_arriere_plan(move || operations::poids_pdf(&chemin)).await
}

/// Rendre accessible (1.6.0) : le titre et la langue proposés, les images à décrire.
#[tauri::command]
pub async fn preparer_accessibilite(
    chemin: String,
) -> Result<crate::balisage::Preparation, Erreur> {
    en_arriere_plan(move || {
        let octets = crate::memoire::pdf(&chemin)?;
        crate::balisage::preparer(octets, &operations::nom_de(&chemin))
    })
    .await
}

/// Ce que fait « Rendre accessible », et la vérification du PDF écrit.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Accessible {
    pub bilan: crate::balisage::Bilan,
    pub verification: crate::accessibilite::Verification,
}

/// Rendre accessible (1.6.0) : le PDF balisé (ou complété), décrit, écrit dans `sortie`, puis
/// vérifié.
#[tauri::command]
pub async fn rendre_accessible(
    chemin: String,
    options: crate::balisage::OptionsAccessibilite,
    sortie: String,
) -> Result<Accessible, Erreur> {
    en_arriere_plan(move || {
        let octets = crate::memoire::pdf(&chemin)?;
        let (ecrit, bilan) =
            crate::balisage::rendre_accessible(octets, &operations::nom_de(&chemin), &options)?;
        crate::fichiers::enregistrer(&sortie, &ecrit)?;
        let verification = crate::accessibilite::verifier(
            std::sync::Arc::new(ecrit),
            &operations::nom_de(&sortie),
        )?;
        Ok(Accessible {
            bilan,
            verification,
        })
    })
    .await
}

/// L'image d'une zone de page (JPEG), pour la montrer : une image à décrire.
#[tauri::command]
pub async fn apercu_zone(
    chemin: String,
    page: usize,
    zone: crate::caviardage::Zone,
    dpi: u32,
) -> Result<Response, Erreur> {
    en_arriere_plan(move || {
        let octets = crate::memoire::pdf(&chemin)?;
        crate::capture::image_zone(
            octets,
            &operations::nom_de(&chemin),
            page,
            zone,
            dpi.clamp(36, 200),
            crate::rendu::FormatImage::Jpeg,
        )
        .map(Response::new)
    })
    .await
}

/// Vérifier l'accessibilité (1.6.0) : ce qui manque au PDF pour un lecteur d'écran, règle par
/// règle. Rien n'est modifié.
#[tauri::command]
pub async fn verifier_accessibilite(
    chemin: String,
) -> Result<crate::accessibilite::Verification, Erreur> {
    en_arriere_plan(move || {
        let octets = crate::memoire::pdf(&chemin)?;
        crate::accessibilite::verifier(octets, &operations::nom_de(&chemin))
    })
    .await
}

/// Traitement par lot : compresse chaque PDF dans `dossier`. L'avancement est annoncé par
/// l'événement `progression-conversion` (PDF faits, PDF en tout), comme pour les conversions.
#[tauri::command]
pub async fn compresser_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    niveau: Niveau,
    avance: Option<ReglagesCompression>,
    dossier: String,
) -> Result<crate::lot::LotCompression, Erreur> {
    let reglages = avance.unwrap_or_else(|| niveau.reglages());
    en_arriere_plan(move || {
        crate::lot::compresser(&fichiers, reglages, &dossier, &|fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Un certificat de signature (.p12, .pfx) : ce qu'il dit de son titulaire, une fois son mot de
/// passe contrôlé (1.0.0, signer avec un certificat).
#[tauri::command]
pub async fn lire_certificat(
    chemin: String,
    mot_de_passe: String,
) -> Result<crate::signer::InfosCertificat, Erreur> {
    en_arriere_plan(move || crate::signer::lire_certificat(&chemin, &mot_de_passe)).await
}

/// Les certificats de signature de l'ordinateur (trousseau de macOS, magasin de Windows, cartes
/// à puce comprises), qui servent à signer des documents (1.1.0).
#[tauri::command]
pub async fn certificats_systeme()
-> Result<Vec<crate::certificats_systeme::CertificatSysteme>, Erreur> {
    en_arriere_plan(crate::certificats_systeme::lister).await
}

/// Signe un PDF avec un certificat (PAdES), enregistré dans `sortie`.
#[tauri::command]
pub async fn signer_avec_certificat(
    chemin: String,
    sortie: String,
    certificat: crate::signer::CertificatChoisi,
    options: crate::signer::OptionsSignature,
) -> Result<(), Erreur> {
    en_arriere_plan(move || crate::signer::signer_fichier(&chemin, &sortie, &certificat, &options))
        .await
}

/// Ajoute aux signatures du PDF `chemin` leur validation à long terme (1.1.0), demandée par
/// Internet ; le PDF validé est enregistré dans `sortie`.
#[tauri::command]
pub async fn ajouter_validation(
    chemin: String,
    sortie: String,
) -> Result<crate::ltv::Validation, Erreur> {
    en_arriere_plan(move || crate::ltv::ajouter_au_fichier(&chemin, &sortie)).await
}

/// Horodate le PDF `chemin` (1.1.0) : son jeton d'horodatage, demandé par Internet, prouve
/// qu'il existait tel quel à cette date ; `valider` : avec la validation à long terme.
#[tauri::command]
pub async fn horodater_pdf(chemin: String, sortie: String, valider: bool) -> Result<(), Erreur> {
    en_arriere_plan(move || crate::ltv::horodater_fichier(&chemin, &sortie, valider)).await
}

/// Traitement par lot : horodate chaque PDF, dans `dossier`.
#[tauri::command]
pub async fn horodater_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    valider: bool,
    dossier: String,
) -> Result<crate::office::Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::lot::horodater(&fichiers, valider, &dossier, &|fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Traitement par lot : signe chaque PDF avec le même certificat, dans `dossier`.
#[tauri::command]
pub async fn signer_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    certificat: crate::signer::CertificatChoisi,
    options: crate::signer::OptionsSignature,
    dossier: String,
) -> Result<crate::office::Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::lot::signer(
            &fichiers,
            &certificat,
            &options,
            &dossier,
            &|fait, total| {
                let _ = app.emit("progression-conversion", (fait, total));
            },
        )
    })
    .await
}

/// Traitement par lot : protège chaque PDF par le même mot de passe, dans `dossier`.
#[tauri::command]
pub async fn proteger_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    options: OptionsProtection,
    dossier: String,
) -> Result<crate::office::Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::lot::proteger(&fichiers, &options, &dossier, &|fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Traitement par lot : retire le mot de passe de chaque PDF qui s'ouvre avec `mot_de_passe`.
#[tauri::command]
pub async fn deverrouiller_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    mot_de_passe: String,
    dossier: String,
) -> Result<crate::office::Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::lot::deverrouiller(&fichiers, &mot_de_passe, &dossier, &|fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Traitement par lot : en-tête, pied de page, tampon ou filigrane sur chaque PDF, les pages
/// choisies par `regle` ; les numéros Bates se suivent d'un PDF au suivant.
#[tauri::command]
pub async fn marquer_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    options: OptionsMarques,
    regle: crate::lot::ReglePages,
    dossier: String,
) -> Result<crate::lot::LotMarques, Erreur> {
    en_arriere_plan(move || {
        crate::lot::marquer(&fichiers, &options, &regle, &dossier, &|fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Traitement par lot : une copie PDF/A de chaque PDF, dans `dossier`.
#[tauri::command]
pub async fn pdfa_lot<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    options: crate::pdfa::OptionsPdfa,
    dossier: String,
) -> Result<crate::lot::LotPdfa, Erreur> {
    en_arriere_plan(move || {
        crate::lot::pdfa(&fichiers, options, &dossier, &|fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Enchaîner des outils (1.6.0) : les étapes, dans l'ordre, sur chaque PDF, écrit une fois à la
/// fin selon `sortie`. L'avancement est annoncé par l'événement `progression-chaine` : PDF faits,
/// PDF en tout, étape en cours, pages lues et à lire (reconnaissance du texte).
#[tauri::command]
pub async fn enchainer_outils<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    etapes: Vec<crate::chaines::Etape>,
    sortie: crate::chaines::Sortie,
) -> Result<crate::chaines::LotChaine, Erreur> {
    en_arriere_plan(move || {
        crate::chaines::enchainer(&fichiers, &etapes, &sortie, &|avancee| {
            let _ = app.emit("progression-chaine", avancee);
        })
    })
    .await
}

/// Texte de chaque page, pour y repérer à qui elle appartient.
#[tauri::command]
pub async fn textes_pdf(chemin: String) -> Result<Vec<String>, Erreur> {
    en_arriere_plan(move || operations::textes_pdf(&chemin)).await
}

/// Les mots d'une page et leur place, pour le lecteur.
#[tauri::command]
pub async fn mots_page(chemin: String, page: usize) -> Result<Vec<crate::texte::Mot>, Erreur> {
    en_arriere_plan(move || operations::mots_page(&chemin, page)).await
}

/// Compare deux versions d'un PDF : ce qui a été ajouté, supprimé, modifié ou déplacé.
#[tauri::command]
pub async fn comparer_pdf(
    avant: String,
    apres: String,
    options: crate::comparaison::Options,
) -> Result<crate::comparaison::Comparaison, Erreur> {
    en_arriere_plan(move || operations::comparer_pdf(&avant, &apres, options)).await
}

/// Les PDF d'un dossier (et de ses sous-dossiers), pour y rechercher un mot.
#[tauri::command]
pub async fn lister_pdf_dossier(
    dossier: String,
    sous_dossiers: bool,
) -> Result<crate::recherche_dossier::ListePdf, Erreur> {
    en_arriere_plan(move || operations::lister_pdf_dossier(&dossier, sous_dossiers)).await
}

/// Les passages d'un PDF où se trouve un mot, un nom ou un numéro.
#[tauri::command]
pub async fn chercher_dans_pdf(
    chemin: String,
    requete: String,
    entiers: bool,
) -> Result<crate::recherche_dossier::TrouvesPdf, Erreur> {
    en_arriere_plan(move || operations::chercher_dans_pdf(&chemin, &requete, entiers)).await
}

/// Un PDF par personne (protégé par son mot de passe s'il en a un) ; renvoie les fichiers créés.
#[tauri::command]
pub async fn separer_par_personne(
    chemin: String,
    personnes: Vec<FichierPersonne>,
    dossier: String,
    sous_dossier: String,
) -> Result<Separation, Erreur> {
    en_arriere_plan(move || {
        operations::separer_par_personne(&chemin, &personnes, &dossier, &sous_dossier)
    })
    .await
}

/// Prépare dans Outlook (Brouillons) ou envoie les messages ; l'avancement est annoncé par
/// l'événement `progression-envoi` (messages traités, total).
#[tauri::command]
pub async fn envoyer_par_outlook(
    app: AppHandle,
    messages: Vec<Message>,
    mode: ModeEnvoi,
) -> Result<BilanEnvoi, Erreur> {
    en_arriere_plan(move || {
        operations::envoyer_par_outlook(&messages, mode, |fait, total| {
            let _ = app.emit("progression-envoi", (fait, total));
        })
    })
    .await
}

/// Envoie les messages par la messagerie de l'utilisateur (SMTP), avec le mot de passe gardé par
/// le système ; l'avancement est annoncé par l'événement `progression-envoi`.
#[tauri::command]
pub async fn envoyer_par_messagerie(
    app: AppHandle,
    compte: Compte,
    messages: Vec<Message>,
) -> Result<BilanEnvoi, Erreur> {
    en_arriere_plan(move || {
        operations::envoyer_par_messagerie(&compte, &messages, |fait, total| {
            let _ = app.emit("progression-envoi", (fait, total));
        })
    })
    .await
}

/// Vérifie la connexion à la messagerie et l'identification, sans rien envoyer ;
/// `mot_de_passe` : celui qui vient d'être saisi, sinon celui gardé par le système.
#[tauri::command]
pub async fn tester_messagerie(compte: Compte, mot_de_passe: Option<String>) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::tester_messagerie(&compte, mot_de_passe.as_deref())).await
}

/// Un mot de passe de messagerie est-il gardé par le système ?
#[tauri::command]
pub async fn mot_de_passe_messagerie_enregistre() -> Result<bool, Erreur> {
    en_arriere_plan(operations::mot_de_passe_messagerie_enregistre).await
}

/// Garde le mot de passe de la messagerie dans le coffre du système ; vide : l'oublie.
#[tauri::command]
pub async fn enregistrer_mot_de_passe_messagerie(mot_de_passe: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::enregistrer_mot_de_passe_messagerie(&mot_de_passe)).await
}

/// Documents Office en PDF ; l'avancement est annoncé par l'événement `progression-conversion`.
#[tauri::command]
pub async fn office_en_pdf(
    app: AppHandle,
    fichiers: Vec<String>,
    dossier: String,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        operations::office_en_pdf(&fichiers, &dossier, |fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// PDF en documents Word ; l'avancement est annoncé par l'événement `progression-conversion`.
#[tauri::command]
pub async fn pdf_en_word(
    app: AppHandle,
    fichiers: Vec<String>,
    dossier: String,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        operations::pdf_en_word(&fichiers, &dossier, |fait, total| {
            let _ = app.emit("progression-conversion", (fait, total));
        })
    })
    .await
}

/// Le texte de PDF dans des fichiers texte (« nom.txt ») ; celui des pages numérisées est reconnu
/// si `reconnaitre`. L'avancement est annoncé par l'événement `progression-conversion` : fichiers
/// faits, fichiers, pages lues du fichier en cours, ses pages à lire.
#[tauri::command]
pub async fn pdf_en_texte<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    dossier: String,
    reconnaitre: bool,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::pdf_en_texte::pdf_en_texte(
            &fichiers,
            &dossier,
            reconnaitre,
            |fait, total, page, pages| {
                let _ = app.emit("progression-conversion", (fait, total, page, pages));
            },
        )
    })
    .await
}

/// Les tableaux de PDF dans des classeurs Excel (« nom.xlsx ») : une feuille par page, ou une
/// seule (`options`) ; le texte des pages numérisées est reconnu si demandé. L'avancement est
/// annoncé par l'événement `progression-conversion` : fichiers faits, fichiers, pages lues du
/// fichier en cours, ses pages à lire.
#[tauri::command]
pub async fn pdf_en_excel<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    dossier: String,
    options: crate::pdf_en_excel::OptionsExcel,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::pdf_en_excel::pdf_en_excel(
            &fichiers,
            &dossier,
            options,
            |fait, total, page, pages| {
                let _ = app.emit("progression-conversion", (fait, total, page, pages));
            },
        )
    })
    .await
}

/// Des PDF en présentations PowerPoint modifiables (« nom.pptx ») : une diapositive par page.
/// L'avancement est annoncé par l'événement `progression-conversion` : fichiers faits, fichiers,
/// pages faites du fichier en cours, ses pages.
#[tauri::command]
pub async fn pdf_en_powerpoint<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    dossier: String,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::pdf_en_powerpoint::pdf_en_powerpoint(
            &fichiers,
            &dossier,
            |fait, total, page, pages| {
                let _ = app.emit("progression-conversion", (fait, total, page, pages));
            },
        )
    })
    .await
}

/// Une page web en PDF (1.4.0) : la page est chargée dans une fenêtre cachée, sans permission,
/// puis imprimée dans `sortie` (une adresse qui mène à un PDF le donne directement) ; rend le
/// chemin du fichier écrit.
#[tauri::command]
pub async fn page_web_en_pdf<R: tauri::Runtime>(
    app: AppHandle<R>,
    adresse: String,
    sortie: String,
    options: crate::page_web::OptionsPageWeb,
) -> Result<String, Erreur> {
    en_arriere_plan(move || crate::page_web::enregistrer(&app, &adresse, &sortie, options)).await
}

/// PDF numérisés rendus cherchables (OCR, moteur du système) : chacun devient « … - texte
/// reconnu.pdf » dans `dossier`. L'avancement est annoncé par l'événement `progression-conversion` :
/// fichiers faits, fichiers, pages lues du fichier en cours, ses pages à lire.
#[tauri::command]
pub async fn reconnaitre_texte<R: tauri::Runtime>(
    app: AppHandle<R>,
    fichiers: Vec<String>,
    dossier: String,
) -> Result<Conversions, Erreur> {
    en_arriere_plan(move || {
        crate::ocr::reconnaitre_fichiers(&fichiers, &dossier, |fait, total, page, pages| {
            let _ = app.emit("progression-conversion", (fait, total, page, pages));
        })
    })
    .await
}

/// Reconnaît, en mémoire seulement, le texte des pages numérisées du PDF du lecteur : la recherche,
/// la copie et Séparer par personne le lisent aussitôt. L'avancement est annoncé par l'événement
/// `progression-reconnaissance` : pages lues, pages à lire.
#[tauri::command]
pub async fn reconnaitre_lecture<R: tauri::Runtime>(
    app: AppHandle<R>,
    chemin: String,
) -> Result<crate::ocr::Bilan, Erreur> {
    en_arriere_plan(move || {
        crate::ocr::reconnaitre_en_memoire(&chemin, &|lues, pages| {
            let _ = app.emit("progression-reconnaissance", (lues, pages));
        })
    })
    .await
}

/// Le dossier de travail des pages numérisées, dans le cache de l'application.
pub fn dossier_numerisation<R: tauri::Runtime>(app: &AppHandle<R>) -> Result<PathBuf, Erreur> {
    app.path()
        .app_cache_dir()
        .map(|cache| cache.join("numerisation"))
        .map_err(|erreur| {
            Erreur::simple(format!(
                "Le dossier des pages numérisées est introuvable : {erreur}"
            ))
        })
}

/// Les scanners de l'ordinateur, branchés ou sur le réseau.
#[tauri::command]
pub async fn scanners() -> Result<Vec<crate::numerisation::Scanner>, Erreur> {
    en_arriere_plan(crate::numerisation::scanners).await
}

/// Numérise selon les réglages ; les pages vont dans le dossier de travail. L'avancement est
/// annoncé par l'événement `progression-numerisation` : pages numérisées.
#[tauri::command]
pub async fn numeriser<R: tauri::Runtime>(
    app: AppHandle<R>,
    reglages: crate::numerisation::Reglages,
) -> Result<crate::numerisation::Numerisation, Erreur> {
    let travail = dossier_numerisation(&app)?;
    en_arriere_plan(move || {
        crate::numerisation::numeriser(
            &reglages,
            &travail,
            std::sync::Arc::new(move |pages: usize| {
                let _ = app.emit("progression-numerisation", pages);
            }),
        )
    })
    .await
}

/// Arrête la numérisation en cours ; les pages déjà numérisées sont gardées.
#[tauri::command]
pub fn annuler_numerisation() {
    crate::numerisation::annuler();
}

/// Le PDF des pages numérisées, écrit dans `sortie`, avec leur texte reconnu si `reconnaitre`.
/// L'avancement de la reconnaissance est annoncé par l'événement `progression-reconnaissance` :
/// pages lues, pages à lire.
#[tauri::command]
pub async fn enregistrer_numerisation<R: tauri::Runtime>(
    app: AppHandle<R>,
    pages: Vec<crate::numerisation::PagePdf>,
    reconnaitre: bool,
    sortie: String,
) -> Result<crate::numerisation::BilanPdf, Erreur> {
    en_arriere_plan(move || {
        crate::numerisation::enregistrer_pdf(&pages, reconnaitre, &sortie, &|lues, total| {
            let _ = app.emit("progression-reconnaissance", (lues, total));
        })
    })
    .await
}

/// Efface les pages numérisées.
#[tauri::command]
pub async fn oublier_numerisation<R: tauri::Runtime>(app: AppHandle<R>) -> Result<(), Erreur> {
    let travail = dossier_numerisation(&app)?;
    en_arriere_plan(move || crate::numerisation::oublier(&travail)).await
}

/// Enregistre dans `sortie` le PDF du lecteur tel qu'il est en mémoire : avec le texte reconnu de
/// ses pages numérisées et les retouches du lecteur. L'original n'est pas modifié.
#[tauri::command]
pub async fn enregistrer_lecture(chemin: String, sortie: String) -> Result<(), Erreur> {
    en_arriere_plan(move || {
        if std::path::Path::new(&sortie) == std::path::Path::new(&chemin) {
            return Err(Erreur::simple(
                "Choisissez un autre nom : l'original n'est jamais remplacé.",
            ));
        }
        crate::fichiers::enregistrer(&sortie, &crate::memoire::pdf(&chemin)?)
    })
    .await
}

/// Le PDF du lecteur semble-t-il numérisé (aucun texte sur ses premières pages) ?
#[tauri::command]
pub async fn semble_numerise(chemin: String) -> Result<bool, Erreur> {
    en_arriere_plan(move || {
        crate::ocr::semble_numerise(crate::memoire::pdf(&chemin)?, &operations::nom_de(&chemin))
    })
    .await
}

/// Ce qui permet de convertir les documents Office sur ce PC (Office, LibreOffice, installation
/// possible de LibreOffice).
#[tauri::command]
pub async fn convertisseurs_office() -> Result<Convertisseurs, Erreur> {
    en_arriere_plan(|| Ok(operations::convertisseurs_office())).await
}

/// Installe LibreOffice par son installateur officiel (winget) : plusieurs minutes, et l'accord
/// d'un administrateur demandé par Windows.
#[tauri::command]
pub async fn installer_libreoffice() -> Result<(), Erreur> {
    en_arriere_plan(operations::installer_libreoffice).await
}

/// Ouvre la page de téléchargement officielle de LibreOffice dans le navigateur.
#[tauri::command]
pub async fn ouvrir_page_libreoffice() -> Result<(), Erreur> {
    en_arriere_plan(operations::ouvrir_page_libreoffice).await
}

/// Ouvre un fichier créé par l'application (PDF, document Word, image) dans l'application
/// habituelle, ou un dossier.
#[tauri::command]
pub async fn ouvrir_fichier(chemin: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::ouvrir_fichier(&chemin)).await
}

/// Affiche un fichier dans son dossier (Explorateur, Finder), sélectionné.
#[tauri::command]
pub async fn montrer_dans_dossier(chemin: String) -> Result<(), Erreur> {
    en_arriere_plan(move || operations::montrer_dans_dossier(&chemin)).await
}

/// Fichier des enchaînements enregistrés, dans le dossier de l'application.
const ENCHAINEMENTS: &str = "enchainements.json";

fn dossier_reglages(app: &AppHandle) -> Result<PathBuf, Erreur> {
    app.path().app_data_dir().map_err(|erreur| {
        Erreur::simple(format!(
            "Le dossier des réglages est introuvable : {erreur}"
        ))
    })
}

/// Enchaînements enregistrés (JSON ; vide la première fois).
#[tauri::command]
pub async fn lire_enchainements(app: AppHandle) -> Result<String, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::lire_reglages(&dossier, ENCHAINEMENTS)).await
}

/// Enregistre les enchaînements (JSON).
#[tauri::command]
pub async fn enregistrer_enchainements(app: AppHandle, contenu: String) -> Result<(), Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::enregistrer_reglages(&dossier, ENCHAINEMENTS, &contenu))
        .await
}

/// Fichier des chaînes d'outils enregistrées (outil « Enchaîner des outils », 1.6.0), dans le
/// dossier de l'application. Un mot de passe n'y est jamais écrit.
const CHAINES: &str = "chaines.json";

/// Chaînes d'outils enregistrées (JSON ; vide la première fois).
#[tauri::command]
pub async fn lire_chaines(app: AppHandle) -> Result<String, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::lire_reglages(&dossier, CHAINES)).await
}

/// Enregistre les chaînes d'outils (JSON).
#[tauri::command]
pub async fn enregistrer_chaines(app: AppHandle, contenu: String) -> Result<(), Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::enregistrer_reglages(&dossier, CHAINES, &contenu)).await
}

/// Fichier de la signature et des initiales dessinées dans le lecteur (0.7.0), gardées sur cet
/// ordinateur seulement, pour la prochaine fois.
const SIGNATURES: &str = "signatures.json";
/// Taille d'un fichier de signatures au plus (deux dessins : bien moins).
const SIGNATURES_MAX: usize = 2_000_000;

/// Signature et initiales gardées (JSON ; vide s'il n'y en a pas).
#[tauri::command]
pub async fn lire_signatures(app: AppHandle) -> Result<String, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::lire_reglages(&dossier, SIGNATURES)).await
}

/// Garde la signature et les initiales (JSON) sur cet ordinateur ; vide : les oublie.
#[tauri::command]
pub async fn enregistrer_signatures(app: AppHandle, contenu: String) -> Result<(), Erreur> {
    if contenu.len() > SIGNATURES_MAX {
        return Err(Erreur::simple(
            "Cette signature est trop grande pour être gardée.",
        ));
    }
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::enregistrer_reglages(&dossier, SIGNATURES, &contenu)).await
}

/// Fichier des réglages de la messagerie (moyen d'envoi, compte ; jamais le mot de passe).
const MESSAGERIE: &str = "messagerie.json";

/// Réglages de la messagerie (JSON ; vide la première fois).
#[tauri::command]
pub async fn lire_messagerie(app: AppHandle) -> Result<String, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::lire_reglages(&dossier, MESSAGERIE)).await
}

/// Enregistre les réglages de la messagerie (JSON).
#[tauri::command]
pub async fn enregistrer_messagerie(app: AppHandle, contenu: String) -> Result<(), Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::enregistrer_reglages(&dossier, MESSAGERIE, &contenu)).await
}

/// Réglages de confidentialité : recherche des mises à jour, statistiques anonymes.
#[tauri::command]
pub async fn lire_confidentialite(app: AppHandle) -> Result<Confidentialite, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::confidentialite(&dossier)).await
}

/// Change les réglages de confidentialité donnés ; les autres restent tels quels.
#[tauri::command]
pub async fn regler_confidentialite(
    app: AppHandle,
    mises_a_jour: Option<bool>,
    statistiques: Option<bool>,
) -> Result<Confidentialite, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || {
        operations::regler_confidentialite(&dossier, mises_a_jour, statistiques)
    })
    .await
}

/// Envoie le signal d'ouverture si l'utilisateur a accepté les statistiques anonymes ; `true` si
/// un signal est parti.
#[tauri::command]
pub async fn signaler_ouverture(app: AppHandle, langue: String) -> Result<bool, Erreur> {
    let dossier = dossier_reglages(&app)?;
    en_arriere_plan(move || operations::signaler_ouverture(&dossier, &langue)).await
}

/// Ouvre la page de la dernière version publiée dans le navigateur.
#[tauri::command]
pub async fn ouvrir_page_des_versions() -> Result<(), Erreur> {
    en_arriere_plan(operations::ouvrir_page_des_versions).await
}

/// Relance l'application : sous macOS, la mise à jour remplace l'application sans la fermer, et la
/// nouvelle version ne sert qu'une fois rouverte.
#[tauri::command]
pub fn relancer(app: AppHandle) {
    app.restart()
}

/// Fichiers confiés par le système (clic droit, « Ouvrir avec »), gardés jusqu'à ce que
/// l'interface les prenne.
pub struct Lancement(pub Mutex<Reception>);

/// Fichiers confiés avant que l'interface soit prête : au lancement, et par les lancements suivants
/// arrivés entre-temps. Les autres arrivent par l'événement `fichiers-recus`.
#[tauri::command]
pub fn recus_au_lancement(lancement: State<'_, Lancement>) -> Vec<Recus> {
    lancement
        .0
        .lock()
        .map(|mut reception| reception.remettre())
        .unwrap_or_default()
}
