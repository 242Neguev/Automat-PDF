//! Ce que fait chaque commande, sans dépendre de Tauri : l'application et les tests de bout en
//! bout appellent exactement le même code.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, WebviewWindow};

use crate::annotations::{self, Annotation};
use crate::calques::{self, Visibilite};
use crate::capture;
use crate::caviardage::{self, ModeCaviardage, PageACaviarder, Rapport, Zone};
use crate::commentaires::{self, Commentaire, Retouches};
use crate::compression::{self, Bilan, ReglagesCompression};
use crate::confidentialite::{self, Confidentialite};
use crate::envoi::{BilanEnvoi, Message};
use crate::erreur::Erreur;
use crate::fichiers::{self, FichierAEcrire, Nature};
use crate::formulaires::{self, Formulaire};
use crate::images::{self, ImageSource, OptionsImages};
use crate::images_edition;
use crate::images_pdf::{self, PlaceImage};
use crate::imposition::{self, Disposition};
use crate::impression::{self, Feuille, Imprimante, OptionsImpression, Reglages};
use crate::lecteur_defaut::{self, Demande, EtatLecteur};
use crate::libreoffice::{self, Convertisseurs};
use crate::liens;
use crate::marques::{self, OptionsMarques, Placement};
use crate::memoire;
use crate::messagerie::{self, Compte};
use crate::navigation::{self, Navigation};
use crate::office::{self, Conversions};
use crate::outlook::ModeEnvoi;
use crate::ouverture;
use crate::pdf::{self, PageAssemblee};
use crate::pieces_jointes;
use crate::rendu::{self, FormatImage, FormatPage};
use crate::securite::{self, OptionsProtection};
use crate::signatures::{self, SignaturePdf};
use crate::signets;
use crate::texte;
use crate::titres;

/// Logiciel de messagerie de l'ordinateur, piloté pour préparer ou envoyer les messages : Outlook
/// (version classique) sous Windows, Mail sous macOS.
#[cfg(target_os = "macos")]
use crate::mail as logiciel_de_messagerie;
#[cfg(not(target_os = "macos"))]
use crate::outlook as logiciel_de_messagerie;

/// Nom d'un fichier (avec son extension) à partir de son chemin.
pub fn nom_de(chemin: &str) -> String {
    Path::new(chemin)
        .file_name()
        .map(|nom| nom.to_string_lossy().into_owned())
        .unwrap_or_else(|| chemin.to_string())
}

/// La copie d'un PDF qui applique l'affichage des calques choisi (en mémoire seulement).
fn appliquer_calques(octets: &[u8], nom: &str, choix: &[Visibilite]) -> Result<Vec<u8>, Erreur> {
    let mut document = pdf::charger(octets, nom)?;
    calques::appliquer(&mut document, choix);
    calques::ecrire_en_memoire(document)
}

/// Le contenu d'un PDF tel que le lecteur le montre : avec l'affichage des calques choisi. Ses
/// pages, son texte, ses images et son impression le suivent ; les outils et les PDF
/// enregistrés partent du contenu lui-même (`memoire::pdf`).
fn affiche(chemin: &str) -> Result<Arc<Vec<u8>>, Erreur> {
    let nom = nom_de(chemin);
    memoire::affiche(chemin, &|octets, choix| {
        appliquer_calques(octets, &nom, choix)
    })
}

/// Nom d'un fichier sans son extension « .pdf ».
pub(crate) fn sans_extension(nom: &str) -> &str {
    nom.strip_suffix(".pdf")
        .or_else(|| nom.strip_suffix(".PDF"))
        .unwrap_or(nom)
}

/// Contenu brut d'une liste (Excel, CSV, ODS) ; elle est décodée dans l'interface.
pub fn lire_liste(chemin: &str) -> Result<Vec<u8>, Erreur> {
    fichiers::lire(chemin, Nature::Liste)
}

/// Nombre de pages d'un PDF.
pub fn infos_pdf(chemin: &str) -> Result<usize, Erreur> {
    pdf::nombre_de_pages(&fichiers::lire(chemin, Nature::Pdf)?, &nom_de(chemin))
}

/// Fusionne des PDF, dans l'ordre donné, dans le fichier `sortie`.
pub fn fusionner_pdf(chemins: &[String], sortie: &str) -> Result<(), Erreur> {
    let sources = chemins
        .iter()
        .map(|chemin| Ok((nom_de(chemin), fichiers::lire(chemin, Nature::Pdf)?)))
        .collect::<Result<Vec<_>, Erreur>>()?;
    fichiers::enregistrer(sortie, &pdf::fusionner(&sources)?)
}

/// Sépare un PDF en fichiers de `pages_par_fichier` pages, dans un nouveau dossier (chemin renvoyé).
/// Chaque fichier prend le nom donné par `noms`, sinon celui du PDF suivi d'un numéro.
pub fn separer_pdf(
    chemin: &str,
    pages_par_fichier: usize,
    noms: &[String],
    dossier: &str,
    sous_dossier: &str,
) -> Result<String, Erreur> {
    let nom = nom_de(chemin);
    let parties = pdf::separer(
        &fichiers::lire(chemin, Nature::Pdf)?,
        &nom,
        pages_par_fichier,
    )?;
    let base = sans_extension(&nom);
    let chiffres = parties.len().to_string().len().max(3);
    let a_ecrire: Vec<FichierAEcrire> = parties
        .into_iter()
        .enumerate()
        .map(|(i, octets)| {
            let nom = noms
                .get(i)
                .filter(|nom| !nom.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| format!("{base} - {:0chiffres$}", i + 1));
            FichierAEcrire {
                nom: format!("{nom}.pdf"),
                texte: None,
                octets: Some(octets),
            }
        })
        .collect();
    fichiers::ecrire(dossier, sous_dossier, &a_ecrire)
}

/// Format d'une image d'après l'extension du fichier choisi : JPG pour .jpg et .jpeg, sinon PNG.
fn format_selon(sortie: &str) -> FormatImage {
    match Path::new(sortie)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => FormatImage::Jpeg,
        _ => FormatImage::Png,
    }
}

/// Copie dans le presse-papiers l'image d'une zone de page, telle que le lecteur la montre
/// (lecteur, « Capturer »).
pub fn copier_zone(chemin: &str, page: usize, zone: Zone, dpi: u32) -> Result<(), Erreur> {
    let pixels = capture::pixels_zone(affiche(chemin)?, &nom_de(chemin), page, zone, dpi)?;
    capture::copier_image(pixels)
}

/// Enregistre l'image d'une zone de page, en PNG ou en JPG d'après l'extension de `sortie`.
pub fn enregistrer_zone_image(
    chemin: &str,
    page: usize,
    zone: Zone,
    dpi: u32,
    sortie: &str,
) -> Result<(), Erreur> {
    let image = capture::image_zone(
        affiche(chemin)?,
        &nom_de(chemin),
        page,
        zone,
        dpi,
        format_selon(sortie),
    )?;
    fichiers::enregistrer(sortie, &image)
}

/// Enregistre un PDF qui ne garde que la zone ; `true` : elle y a été reprise en image.
pub fn enregistrer_zone_pdf(
    chemin: &str,
    page: usize,
    zone: Zone,
    sortie: &str,
) -> Result<bool, Erreur> {
    let (pdf, en_image) = capture::pdf_zone(affiche(chemin)?, &nom_de(chemin), page, zone)?;
    fichiers::enregistrer(sortie, &pdf)?;
    Ok(en_image)
}

/// Recadre les pages choisies (vide : toutes) sur la zone (sans zone : chacune sur son contenu),
/// et enregistre le PDF dans `sortie` ; ce qui est hors du cadre est retiré (Recadrer les pages).
pub fn recadrer_pdf(
    chemin: &str,
    pages: &[usize],
    zone: Option<Zone>,
    sortie: &str,
) -> Result<capture::Recadrage, Erreur> {
    let (pdf, bilan) = capture::recadrer(memoire::pdf(chemin)?, &nom_de(chemin), pages, zone)?;
    fichiers::enregistrer(sortie, &pdf)?;
    Ok(bilan)
}

/// Le cadre de ce qui est dessiné sur une page, pour en retirer les marges ; `None` : page blanche.
pub fn bords_du_contenu(chemin: &str, page: usize) -> Result<Option<Zone>, Erreur> {
    capture::bords_du_contenu(memoire::pdf(chemin)?, &nom_de(chemin), page)
}

/// Les images que chaque page dessine elle-même, dans le PDF tel qu'il a été ouvert (avant les
/// retouches du lecteur) : celles que l'on peut déplacer, remplacer ou supprimer (1.3.0).
pub fn images_modifiables(
    chemin: &str,
) -> Result<Vec<Vec<images_edition::ImageModifiable>>, Erreur> {
    let document = pdf::charger(&memoire::origine(chemin)?, &nom_de(chemin))?;
    Ok(images_edition::images_modifiables(&document))
}

/// L'image d'un fichier qui en remplace une du PDF (Images du PDF, 1.3.0).
fn image_de_remplacement(chemin: &str) -> Result<images::ImagePdf, Erreur> {
    images::image_pour_pdf(&fichiers::lire(chemin, Nature::Image)?, &nom_de(chemin))
}

/// La place des images d'une page (lecteur : le clic droit sur une photo).
pub fn places_images(chemin: &str, page: usize) -> Result<Vec<PlaceImage>, Erreur> {
    images_pdf::places(affiche(chemin)?, &nom_de(chemin), page)
}

/// Enregistre une image d'une page dans sa définition d'origine, en JPG ou en PNG d'après
/// l'extension de `sortie` (convertie si ce n'est pas son format).
pub fn enregistrer_image_pdf(
    chemin: &str,
    page: usize,
    cle: &str,
    sortie: &str,
) -> Result<(), Erreur> {
    let image = images_pdf::image(affiche(chemin)?, &nom_de(chemin), page, cle)?;
    let octets = images_pdf::octets_en(&image, images_pdf::format_du_fichier(sortie))?;
    fichiers::enregistrer(sortie, &octets)
}

/// Copie dans le presse-papiers une image d'une page, dans sa définition d'origine.
pub fn copier_image_pdf(chemin: &str, page: usize, cle: &str) -> Result<(), Erreur> {
    images_pdf::copier(&images_pdf::image(
        affiche(chemin)?,
        &nom_de(chemin),
        page,
        cle,
    )?)
}

/// Une page choisie dans l'organiseur : un PDF, sa page (à partir de 0) et la rotation ajoutée
/// (degrés, sens horaire) ; ou une page blanche ajoutée, de la taille donnée (sans PDF ni page).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageChoisie {
    #[serde(default)]
    pub chemin: String,
    #[serde(default)]
    pub page: usize,
    #[serde(default)]
    pub rotation: i64,
    #[serde(default)]
    pub blanche: Option<FormatPage>,
}

/// Taille de chaque page d'un PDF, pour placer les vignettes avant leur rendu.
pub fn pages_pdf(chemin: &str) -> Result<Vec<FormatPage>, Erreur> {
    rendu::formats(memoire::pdf(chemin)?, &nom_de(chemin))
}

/// Image JPEG d'une page (vignette ou aperçu), large de `largeur` pixels.
pub fn vignette_pdf(chemin: &str, page: usize, largeur: u32) -> Result<Vec<u8>, Erreur> {
    rendu::image_page(
        affiche(chemin)?,
        &nom_de(chemin),
        page,
        largeur.clamp(32, 2400),
        82,
    )
}

/// Enregistre dans `sortie` un PDF fait des pages choisies, dans l'ordre (organiser, extraire,
/// intercaler). Les pages blanches viennent d'un PDF fait pour elles, la dernière des sources.
pub fn enregistrer_pages(pages: &[PageChoisie], sortie: &str) -> Result<(), Erreur> {
    let mut chemins: Vec<&str> = Vec::new();
    for choix in pages.iter().filter(|choix| choix.blanche.is_none()) {
        if !chemins.contains(&choix.chemin.as_str()) {
            chemins.push(&choix.chemin);
        }
    }
    let mut blanches: Vec<(f32, f32)> = Vec::new();
    let assemblees: Vec<PageAssemblee> = pages
        .iter()
        .map(|choix| {
            let (source, page) = match choix.blanche {
                Some(format) => {
                    blanches.push((format.largeur, format.hauteur));
                    (chemins.len(), blanches.len() - 1)
                }
                None => (
                    chemins
                        .iter()
                        .position(|chemin| *chemin == choix.chemin)
                        .unwrap_or_default(),
                    choix.page,
                ),
            };
            PageAssemblee {
                source,
                page,
                rotation: choix.rotation,
            }
        })
        .collect();
    let mut contenus: Vec<Arc<Vec<u8>>> = chemins
        .iter()
        .map(|chemin| memoire::pdf(chemin))
        .collect::<Result<_, _>>()?;
    let mut noms: Vec<String> = chemins.iter().map(|chemin| nom_de(chemin)).collect();
    if !blanches.is_empty() {
        contenus.push(Arc::new(pdf::pages_blanches(&blanches)?));
        noms.push("pages blanches".into());
    }
    let sources: Vec<(String, &[u8])> = noms
        .into_iter()
        .zip(&contenus)
        .map(|(nom, contenu)| (nom, contenu.as_slice()))
        .collect();
    fichiers::enregistrer(sortie, &pdf::assembler_pages(&sources, &assemblees)?)
}

/// Un PDF par page choisie (à partir de 0), dans le dossier `sous_dossier` créé dans `dossier`
/// (chemin renvoyé) : « Rapport - page 003.pdf ». Le PDF d'origine ne change pas.
pub fn extraire_pages(
    chemin: &str,
    pages: &[usize],
    dossier: &str,
    sous_dossier: &str,
) -> Result<String, Erreur> {
    if pages.is_empty() {
        return Err(Erreur::simple("Aucune page à extraire."));
    }
    let octets = memoire::pdf(chemin)?;
    let nom = nom_de(chemin);
    let total = pdf::nombre_de_pages(&octets, &nom)?;
    if let Some(page) = pages.iter().find(|&&page| page >= total) {
        return Err(Erreur::simple(format!(
            "La page {} n'existe pas : le PDF en compte {total}.",
            page + 1
        )));
    }
    let base = sans_extension(&nom);
    let chiffres = total.to_string().len().max(3);
    let sources = [(nom.clone(), octets.as_slice())];
    let a_ecrire = pages
        .iter()
        .map(|&page| {
            let une = [PageAssemblee {
                source: 0,
                page,
                rotation: 0,
            }];
            Ok(FichierAEcrire {
                nom: format!("{base} - page {:0chiffres$}.pdf", page + 1),
                texte: None,
                octets: Some(pdf::assembler_pages(&sources, &une)?),
            })
        })
        .collect::<Result<Vec<_>, Erreur>>()?;
    fichiers::ecrire(dossier, sous_dossier, &a_ecrire)
}

/// Une image choisie : son fichier et la rotation ajoutée (degrés, sens horaire).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageChoisie {
    pub chemin: String,
    #[serde(default)]
    pub rotation: i64,
}

/// Contenu brut d'une image (pour l'afficher telle quelle, transparence comprise).
pub fn lire_image(chemin: &str) -> Result<Vec<u8>, Erreur> {
    fichiers::lire(chemin, Nature::Image)
}

/// Vignette JPEG d'une image (redressée), large de `largeur` pixels au plus.
pub fn vignette_image(chemin: &str, largeur: u32) -> Result<Vec<u8>, Erreur> {
    images::vignette(
        &fichiers::lire(chemin, Nature::Image)?,
        &nom_de(chemin),
        largeur.clamp(32, 1200),
    )
}

/// Enregistre dans `sortie` un PDF fait des images choisies, une par page, dans l'ordre.
pub fn images_en_pdf(
    choisies: &[ImageChoisie],
    options: OptionsImages,
    sortie: &str,
) -> Result<(), Erreur> {
    let contenus: Vec<Vec<u8>> = choisies
        .iter()
        .map(|image| fichiers::lire(&image.chemin, Nature::Image))
        .collect::<Result<_, _>>()?;
    let sources: Vec<ImageSource> = choisies
        .iter()
        .zip(&contenus)
        .map(|(image, octets)| ImageSource {
            nom: nom_de(&image.chemin),
            octets,
            rotation: image.rotation,
            ppp: None,
        })
        .collect();
    fichiers::enregistrer(sortie, &images::images_en_pdf(&sources, options)?)
}

/// Pages d'un PDF en images, dans un nouveau dossier (chemin renvoyé). `pages` : numéros à partir
/// de 0 ; vide : toutes les pages. Plusieurs pages sont rendues en même temps, et chaque image est
/// écrite dès qu'elle est prête.
pub fn pdf_en_images(
    chemin: &str,
    pages: &[usize],
    format: FormatImage,
    dpi: u32,
    dossier: &str,
) -> Result<String, Erreur> {
    let octets = memoire::pdf(chemin)?;
    let nom = nom_de(chemin);
    let total = rendu::formats(octets.clone(), &nom)?.len();
    let pages: Vec<usize> = if pages.is_empty() {
        (0..total).collect()
    } else {
        pages.to_vec()
    };
    if let Some(page) = pages.iter().find(|&&page| page >= total) {
        return Err(Erreur::simple(format!(
            "La page {} n'existe pas : le PDF en compte {total}.",
            page + 1
        )));
    }
    let base = sans_extension(&nom).to_string();
    let sous_dossier = format!("{base} - images");
    let extension = match format {
        FormatImage::Png => "png",
        FormatImage::Jpeg => "jpg",
    };
    let chiffres = total.to_string().len().max(3);
    let fils = std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(1, pages.len().max(1));
    let resultats = std::thread::scope(|portee| {
        let travaux: Vec<_> = pages
            .chunks(pages.len().div_ceil(fils).max(1))
            .map(|morceau| {
                let (octets, nom, base, sous_dossier) =
                    (octets.clone(), &nom, &base, &sous_dossier);
                portee.spawn(move || -> Result<Option<String>, Erreur> {
                    let mut cible = None;
                    for &page in morceau {
                        let image = rendu::exporter_page(octets.clone(), nom, page, dpi, format)?;
                        let fichier = FichierAEcrire {
                            nom: format!("{base} - page {:0chiffres$}.{extension}", page + 1),
                            texte: None,
                            octets: Some(image),
                        };
                        cible = Some(fichiers::ecrire(dossier, sous_dossier, &[fichier])?);
                    }
                    Ok(cible)
                })
            })
            .collect();
        travaux
            .into_iter()
            .map(|travail| {
                travail
                    .join()
                    .unwrap_or_else(|_| Err(Erreur::simple("Le rendu des pages a été interrompu.")))
            })
            .collect::<Result<Vec<_>, _>>()
    })?;
    resultats
        .into_iter()
        .flatten()
        .next()
        .ok_or_else(|| Erreur::simple("Aucune page à exporter."))
}

/// Enregistre dans `sortie` le PDF mis en page : 2 ou 4 pages par feuille (à la suite, ou chaque
/// page répétée avec `repeter`), livret ou format A4.
pub fn imposer_pdf(
    chemin: &str,
    disposition: Disposition,
    repeter: bool,
    sortie: &str,
) -> Result<(), Erreur> {
    let octets = memoire::pdf(chemin)?;
    fichiers::enregistrer(
        sortie,
        &imposition::imposer(&octets, &nom_de(chemin), disposition, repeter)?,
    )
}

/// L'image du filigrane, s'il en a une (PNG, JPG), lue et décodée.
pub(crate) fn image_du_filigrane(
    options: &OptionsMarques,
) -> Result<Option<images::ImagePdf>, Erreur> {
    match options
        .tampon
        .as_ref()
        .and_then(|tampon| tampon.image.as_deref())
    {
        Some(chemin) => Ok(Some(images::image_decodee(
            &fichiers::lire(chemin, Nature::Image)?,
            &nom_de(chemin),
        )?)),
        None => Ok(None),
    }
}

/// Enregistre dans `sortie` le PDF avec en-tête, pied de page, tampon et filigrane sur les pages
/// choisies ; {{Fichier}} devient le nom du PDF d'origine, sans « .pdf ».
pub fn marquer_pdf(chemin: &str, options: &OptionsMarques, sortie: &str) -> Result<(), Erreur> {
    let octets = memoire::pdf(chemin)?;
    let nom = nom_de(chemin);
    let mut document = pdf::charger(&octets, &nom)?;
    let image = image_du_filigrane(options)?;
    marques::marquer(&mut document, options, sans_extension(&nom), image)?;
    fichiers::enregistrer(sortie, &pdf::ecrire(document)?)
}

/// Aperçu (JPEG) d'une page avec son en-tête, son pied de page, son tampon et son filigrane, tels
/// qu'ils seront dans le document.
pub fn apercu_marques(
    chemin: &str,
    page: usize,
    options: &OptionsMarques,
    largeur: u32,
) -> Result<Vec<u8>, Erreur> {
    let octets = memoire::pdf(chemin)?;
    let nom = nom_de(chemin);
    let total = rendu::formats(octets.clone(), &nom)?.len();
    let numero = marques::numeros(options, total)
        .into_iter()
        .find(|(choisie, _)| *choisie == page)
        .map(|(_, numero)| numero);
    let seule = pdf::assembler_pages(
        &[(nom.clone(), octets.as_slice())],
        &[PageAssemblee {
            source: 0,
            page,
            rotation: 0,
        }],
    )?;
    let mut document = pdf::charger(&seule, &nom)?;
    if let (Some(numero), Some(&id)) = (numero, document.get_pages().values().next()) {
        let image =
            image_du_filigrane(options)?.map(|image| marques::ajouter_image(&mut document, image));
        marques::marquer_page(
            &mut document,
            id,
            options,
            numero,
            sans_extension(&nom),
            image,
        )?;
    }
    rendu::image_page(
        Arc::new(pdf::ecrire(document)?),
        &nom,
        0,
        largeur.clamp(64, 1600),
        85,
    )
}

/// Enregistre dans `sortie` le PDF avec une image (signature, cachet) posée sur les pages choisies.
pub fn apposer_image(
    chemin: &str,
    image: &str,
    placement: Placement,
    pages: &[usize],
    sortie: &str,
) -> Result<(), Erreur> {
    let octets = memoire::pdf(chemin)?;
    let mut document = pdf::charger(&octets, &nom_de(chemin))?;
    let image = images::image_decodee(&fichiers::lire(image, Nature::Image)?, &nom_de(image))?;
    marques::apposer(&mut document, image, placement, pages)?;
    fichiers::enregistrer(sortie, &pdf::ecrire(document)?)
}

/// Ce que deviendra une correction du lecteur, avant d'enregistrer : écrite dans la police du
/// document (et son tracé), ou dans une police proche.
pub fn apercu_correction(
    chemin: &str,
    correction: &Annotation,
) -> Result<annotations::ApercuCorrection, Erreur> {
    let document = pdf::charger(&memoire::pdf(chemin)?, &nom_de(chemin))?;
    annotations::apercu_correction(&document, correction)
}

/// Enregistre dans `sortie` le PDF annoté dans le lecteur : surlignages et notes (annotations PDF),
/// texte et images (dans le contenu des pages).
///
/// `retouches` : celles du lecteur (commentaires du PDF supprimés ou changés, champs remplis),
/// refaites depuis le PDF d'origine ; sans elles, le contenu en mémoire est repris tel quel. Un PDF
/// signé numériquement s'enregistre alors par une révision ajoutée à la suite : ses signatures
/// restent valables pour la version qu'elles signent (sauf s'il est aplati).
pub fn annoter_pdf(
    chemin: &str,
    annotations: &[Annotation],
    sortie: &str,
    aplatir: bool,
    retouches: Option<&Retouches>,
) -> Result<(), Erreur> {
    let nom = nom_de(chemin);
    let octets = match retouches {
        Some(_) => memoire::origine(chemin)?,
        None => memoire::pdf(chemin)?,
    };
    let base = pdf::charger(&octets, &nom)?;
    let mut document = base.clone();
    if let Some(retouches) = retouches {
        // Les liens d'abord : leurs repères sont ceux du PDF d'origine, avant les suppressions.
        liens::retoucher(&mut document, &retouches.liens)?;
        commentaires::retoucher(&mut document, retouches);
        formulaires::remplir(&mut document, &retouches.champs)?;
        images_edition::appliquer(&mut document, &retouches.images, image_de_remplacement)?;
        if let Some(signets) = &retouches.signets {
            signets::reecrire(&mut document, signets)?;
        }
    }
    // Un champ de signature où l'on a signé à la main ne demande plus de signature.
    let signatures: Vec<(usize, [f64; 4])> = annotations
        .iter()
        .filter_map(|annotation| match annotation {
            Annotation::Signature { page, zone, .. } => {
                Some((*page, [zone.x, zone.y, zone.largeur, zone.hauteur]))
            }
            _ => None,
        })
        .collect();
    formulaires::retirer_champs_signes(&mut document, &signatures);
    // Un PDF signé numériquement est enregistré à la suite de sa version signée, ses pages
    // inchangées autant que possible : ses signatures restent valables.
    let signe = retouches.is_some() && !aplatir && signatures::a_des_signatures(&base, &octets);
    // Les champs créés (1.0.0) rejoignent le formulaire du PDF ; pas celui d'un PDF signé, dont la
    // signature signalerait alors une modification.
    let nouveaux: Vec<formulaires::NouveauChamp> = annotations
        .iter()
        .filter_map(|annotation| match annotation {
            Annotation::NouveauChamp(champ) => Some(champ.clone()),
            _ => None,
        })
        .collect();
    if !nouveaux.is_empty() {
        if signatures::a_des_signatures(&base, &octets) {
            return Err(Erreur::simple(
                "Ce PDF est signé numériquement : y ajouter des champs ferait signaler une \
                 modification de ce qui a été signé. Créez le formulaire sur la version non signée.",
            ));
        }
        formulaires::creer_champs(&mut document, &nouveaux)?;
    }
    annotations::annoter(
        &mut document,
        annotations,
        |image| images::image_decodee(&fichiers::lire(image, Nature::Image)?, &nom_de(image)),
        signe,
    )?;
    // Le formulaire rempli (dans la copie en mémoire) peut rejoindre ses pages : il n'est plus modifiable.
    if aplatir {
        formulaires::aplatir(&mut document)?;
    }
    let ecrit = if signe {
        pdf::ecrire_a_la_suite(&octets, &base, document)?
    } else {
        pdf::ecrire(document)?
    };
    fichiers::enregistrer(sortie, &ecrit)
}

/// Enregistre dans `sortie` le PDF caviardé ; renvoie les pages remplacées par leur image.
pub fn caviarder_pdf(
    chemin: &str,
    pages: &[PageACaviarder],
    mode: ModeCaviardage,
    sortie: &str,
) -> Result<Rapport, Erreur> {
    let (pdf, rapport) =
        caviardage::caviarder(memoire::pdf(chemin)?, &nom_de(chemin), pages, mode)?;
    fichiers::enregistrer(sortie, &pdf)?;
    Ok(rapport)
}

/// Ce que le PDF garde en plus de ce que montrent ses pages (informations cachées).
pub fn inventaire_informations(
    chemin: &str,
) -> Result<crate::informations_cachees::Inventaire, Erreur> {
    crate::informations_cachees::inventaire(&memoire::pdf(chemin)?, &nom_de(chemin))
}

/// Enregistre dans `sortie` le PDF sans les informations cachées choisies ; renvoie ce qu'il garde
/// encore.
pub fn retirer_informations(
    chemin: &str,
    choix: crate::informations_cachees::Choix,
    sortie: &str,
) -> Result<crate::informations_cachees::Retrait, Erreur> {
    let (pdf, retrait) =
        crate::informations_cachees::retirer(&memoire::pdf(chemin)?, &nom_de(chemin), choix)?;
    fichiers::enregistrer(sortie, &pdf)?;
    Ok(retrait)
}

/// Ce que l'enregistrement en PDF/A changerait (outil « Archiver en PDF/A »).
pub fn examiner_pdfa(
    chemin: &str,
    options: crate::pdfa::OptionsPdfa,
) -> Result<crate::pdfa::Examen, Erreur> {
    crate::pdfa::examiner(memoire::pdf(chemin)?, &nom_de(chemin), options)
}

/// Enregistre dans `sortie` la copie du PDF au format PDF/A ; renvoie ce qui a changé.
pub fn convertir_pdfa(
    chemin: &str,
    options: crate::pdfa::OptionsPdfa,
    sortie: &str,
) -> Result<crate::pdfa::Examen, Erreur> {
    let (pdf, examen) = crate::pdfa::convertir(memoire::pdf(chemin)?, &nom_de(chemin), options)?;
    fichiers::enregistrer(sortie, &pdf)?;
    Ok(examen)
}

/// Taille d'un fichier, en octets.
pub fn taille_fichier(chemin: &str) -> Result<u64, Erreur> {
    std::fs::metadata(chemin)
        .map(|infos| infos.len())
        .map_err(|erreur| Erreur::simple(format!("Impossible de lire « {chemin} » : {erreur}")))
}

/// Enregistre dans `sortie` le PDF protégé par mot de passe (AES-256).
pub fn proteger_pdf(chemin: &str, options: &OptionsProtection, sortie: &str) -> Result<(), Erreur> {
    let document = pdf::charger(&memoire::pdf(chemin)?, &nom_de(chemin))?;
    fichiers::enregistrer(sortie, &securite::proteger(document, options)?)
}

/// Déverrouille en mémoire un PDF qui demande son mot de passe d'ouverture, pour le lecteur.
pub fn deverrouiller_lecture(chemin: &str, mot_de_passe: &str) -> Result<(), Erreur> {
    memoire::deverrouiller(chemin, mot_de_passe, &nom_de(chemin))
}

/// Oublie le contenu déchiffré d'un PDF : son onglet s'est fermé dans le lecteur.
pub fn reverrouiller_lecture(chemin: &str) {
    memoire::reverrouiller(chemin);
}

/// Enregistre dans `sortie` le PDF sans son mot de passe.
pub fn deverrouiller_pdf(chemin: &str, mot_de_passe: &str, sortie: &str) -> Result<(), Erreur> {
    let octets = fichiers::lire(chemin, Nature::Pdf)?;
    fichiers::enregistrer(
        sortie,
        &securite::deverrouiller(&octets, &nom_de(chemin), mot_de_passe)?,
    )
}

/// Enregistre dans `sortie` le PDF allégé ; renvoie ce que la compression a fait.
pub fn compresser_pdf(
    chemin: &str,
    reglages: ReglagesCompression,
    sortie: &str,
) -> Result<Bilan, Erreur> {
    let (octets, bilan) =
        compression::compresser(&memoire::pdf(chemin)?, &nom_de(chemin), reglages)?;
    fichiers::enregistrer(sortie, &octets)?;
    Ok(bilan)
}

/// Ce qui pèse dans un PDF (1.5.0).
pub fn poids_pdf(chemin: &str) -> Result<crate::poids::Poids, Erreur> {
    crate::poids::peser(&memoire::pdf(chemin)?, &nom_de(chemin))
}

/// Texte de chaque page, pour y repérer à qui elle appartient.
pub fn textes_pdf(chemin: &str) -> Result<Vec<String>, Erreur> {
    let nom = nom_de(chemin);
    let octets = affiche(chemin)?;
    // Lu d'abord par lopdf : message clair pour un PDF protégé par mot de passe ou abîmé.
    pdf::nombre_de_pages(&octets, &nom)?;
    texte::textes(octets, &nom)
}

/// Les mots d'une page et leur place, pour la couche de texte du lecteur (sélection, copie, recherche).
pub fn mots_page(chemin: &str, page: usize) -> Result<Vec<texte::Mot>, Erreur> {
    texte::mots(affiche(chemin)?, &nom_de(chemin), page)
}

/// Compare l'ancienne version d'un PDF (`avant`) à la nouvelle (`apres`), telles qu'elles
/// s'affichent : le texte reconnu en mémoire dans le lecteur compte.
pub fn comparer_pdf(
    avant: &str,
    apres: &str,
    options: crate::comparaison::Options,
) -> Result<crate::comparaison::Comparaison, Erreur> {
    let (nom_avant, nom_apres) = (nom_de(avant), nom_de(apres));
    let (octets_avant, octets_apres) = (affiche(avant)?, affiche(apres)?);
    // Lus d'abord par lopdf : message clair pour un PDF protégé par mot de passe ou abîmé.
    pdf::nombre_de_pages(&octets_avant, &nom_avant)?;
    pdf::nombre_de_pages(&octets_apres, &nom_apres)?;
    crate::comparaison::comparer(octets_avant, &nom_avant, octets_apres, &nom_apres, options)
}

/// Les PDF d'un dossier, sous-dossiers compris si demandé (outil « Rechercher dans des PDF »).
pub fn lister_pdf_dossier(
    dossier: &str,
    sous_dossiers: bool,
) -> Result<crate::recherche_dossier::ListePdf, Erreur> {
    crate::recherche_dossier::lister(dossier, sous_dossiers)
}

/// Les passages d'un PDF où se trouve `requete`, cherchée comme dans le lecteur ; le texte du
/// fichier lui-même (pas celui reconnu en mémoire dans le lecteur), gardé pour les recherches
/// suivantes.
pub fn chercher_dans_pdf(
    chemin: &str,
    requete: &str,
    entiers: bool,
) -> Result<crate::recherche_dossier::TrouvesPdf, Erreur> {
    crate::recherche_dossier::chercher(chemin, requete, entiers)
}

/// Le fichier d'une personne : ses pages (comptées à partir de 0), et son mot de passe s'il faut
/// le protéger.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FichierPersonne {
    pub nom: String,
    pub pages: Vec<usize>,
    #[serde(default)]
    pub mot_de_passe: Option<String>,
}

/// Fichiers créés : le dossier, et le chemin de chaque fichier dans l'ordre demandé.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Separation {
    pub dossier: String,
    pub fichiers: Vec<String>,
}

/// Un PDF par personne, dans le dossier `sous_dossier` de `dossier` ; protégé par son mot de
/// passe s'il en a un (on peut l'imprimer, pas en copier le texte ni le modifier).
pub fn separer_par_personne(
    chemin: &str,
    personnes: &[FichierPersonne],
    dossier: &str,
    sous_dossier: &str,
) -> Result<Separation, Erreur> {
    let groupes: Vec<Vec<usize>> = personnes.iter().map(|p| p.pages.clone()).collect();
    let parties = pdf::extraire(&memoire::pdf(chemin)?, &nom_de(chemin), &groupes)?;
    let a_ecrire = personnes
        .iter()
        .zip(parties)
        .map(|(personne, octets)| {
            let octets = match personne.mot_de_passe.as_deref().filter(|m| !m.is_empty()) {
                Some(mot_de_passe) => {
                    let options = OptionsProtection {
                        mot_de_passe: mot_de_passe.to_string(),
                        proprietaire: String::new(),
                        impression: true,
                        copie: false,
                        modification: false,
                    };
                    securite::proteger(pdf::charger(&octets, &personne.nom)?, &options)?
                }
                None => octets,
            };
            Ok(FichierAEcrire {
                nom: format!("{}.pdf", personne.nom),
                texte: None,
                octets: Some(octets),
            })
        })
        .collect::<Result<Vec<_>, Erreur>>()?;
    let dossier = fichiers::ecrire(dossier, sous_dossier, &a_ecrire)?;
    let fichiers = a_ecrire
        .iter()
        .map(|fichier| fichiers::chemin_dans(&dossier, &fichier.nom).unwrap_or_default())
        .collect();
    Ok(Separation { dossier, fichiers })
}

/// Prépare dans Outlook (Brouillons) ou envoie les messages ; sous macOS, dans Mail. `progression`
/// reçoit l'avancement.
pub fn envoyer_par_outlook(
    messages: &[Message],
    mode: ModeEnvoi,
    progression: impl Fn(usize, usize),
) -> Result<BilanEnvoi, Erreur> {
    logiciel_de_messagerie::envoyer(messages, mode, progression)
}

/// Envoie les messages par la messagerie de l'utilisateur (SMTP), sans Outlook ; `progression`
/// reçoit l'avancement.
pub fn envoyer_par_messagerie(
    compte: &Compte,
    messages: &[Message],
    progression: impl Fn(usize, usize),
) -> Result<BilanEnvoi, Erreur> {
    messagerie::envoyer(compte, messages, progression)
}

/// Vérifie la connexion à la messagerie et l'identification, sans rien envoyer.
pub fn tester_messagerie(compte: &Compte, mot_de_passe: Option<&str>) -> Result<(), Erreur> {
    messagerie::tester(compte, mot_de_passe)
}

/// Un mot de passe de messagerie est-il gardé par le système ?
pub fn mot_de_passe_messagerie_enregistre() -> Result<bool, Erreur> {
    messagerie::mot_de_passe_enregistre()
}

/// Garde le mot de passe de la messagerie dans le coffre du système ; vide : l'oublie.
pub fn enregistrer_mot_de_passe_messagerie(mot_de_passe: &str) -> Result<(), Erreur> {
    messagerie::enregistrer_mot_de_passe(mot_de_passe)
}

/// Ce qui permet de convertir les documents Office sur ce PC : Microsoft Office, LibreOffice, et
/// si LibreOffice peut être installé d'ici.
pub fn convertisseurs_office() -> Convertisseurs {
    libreoffice::convertisseurs()
}

/// Installe LibreOffice par son installateur officiel (winget, Windows).
pub fn installer_libreoffice() -> Result<(), Erreur> {
    libreoffice::installer().map(|_| ())
}

/// Ouvre la page de téléchargement officielle de LibreOffice.
pub fn ouvrir_page_libreoffice() -> Result<(), Erreur> {
    libreoffice::ouvrir_page()
}

/// Ouvre un fichier créé par l'application (PDF, document Word, image) dans l'application
/// habituelle, ou un dossier.
pub fn ouvrir_fichier(chemin: &str) -> Result<(), Erreur> {
    ouverture::ouvrir(chemin)
}

/// Affiche un fichier dans son dossier, sélectionné ; un dossier est simplement ouvert.
pub fn montrer_dans_dossier(chemin: &str) -> Result<(), Erreur> {
    ouverture::montrer(chemin)
}

/// Page de la dernière version publiée : la mise à jour s'y télécharge à la main quand
/// l'application n'a pas pu l'installer elle-même.
const PAGE_DES_VERSIONS: &str = "https://github.com/242Neguev/Automat-PDF/releases/latest";

/// Ouvre la page de la dernière version publiée dans le navigateur.
pub fn ouvrir_page_des_versions() -> Result<(), Erreur> {
    ouverture::ouvrir_page(PAGE_DES_VERSIONS)
}

/// Imprime le PDF du lecteur tel qu'il s'affiche (déchiffré s'il a été ouvert avec son mot de passe,
/// avec les annotations en cours) ; `false` : l'utilisateur a annulé. Sous Windows, avec les choix
/// de la fenêtre d'impression d'Automat-PDF ; sur Mac, par celle de macOS.
pub fn imprimer_pdf(
    app: &AppHandle,
    fenetre: &WebviewWindow,
    chemin: &str,
    annotations: &[Annotation],
    options: Option<&OptionsImpression>,
) -> Result<bool, Erreur> {
    let nom = nom_de(chemin);
    let mut octets = affiche(chemin)?;
    if !annotations.is_empty() {
        let mut document = pdf::charger(&octets, &nom)?;
        annotations::annoter(
            &mut document,
            annotations,
            |image| images::image_decodee(&fichiers::lire(image, Nature::Image)?, &nom_de(image)),
            false,
        )?;
        octets = Arc::new(pdf::ecrire(document)?);
    }
    impression::imprimer(app, fenetre, octets, &nom, options)
}

/// Les imprimantes de l'ordinateur, celle par défaut en tête (Windows).
pub fn imprimantes() -> Result<Vec<Imprimante>, Erreur> {
    impression::imprimantes()
}

/// La feuille telle que l'imprimante la prendra, pour l'aperçu (Windows).
pub fn feuille_imprimante(options: &OptionsImpression) -> Result<Feuille, Erreur> {
    impression::feuille(options)
}

/// Automat-PDF ouvre-t-il les PDF du système ? Et peut-il le proposer ?
pub fn lecteur_par_defaut(app: &AppHandle) -> EtatLecteur {
    lecteur_defaut::etat(app)
}

/// Propose de faire d'Automat-PDF le lecteur des PDF : la fenêtre de choix de Windows (ou ses
/// Paramètres), la confirmation de macOS.
pub fn devenir_lecteur_par_defaut(
    app: &AppHandle,
    fenetre: &WebviewWindow,
) -> Result<Demande, Erreur> {
    lecteur_defaut::devenir(app, fenetre)
}

/// Les réglages du pilote de l'imprimante, dans sa propre fenêtre ; `None` : annulés (Windows).
pub fn proprietes_imprimante(
    app: &AppHandle,
    fenetre: &WebviewWindow,
    imprimante: &str,
    pilote: &[u8],
) -> Result<Option<Reglages>, Erreur> {
    impression::proprietes(app, fenetre, imprimante, pilote)
}

/// Les signets, les liens, les pièces jointes et les calques d'un PDF, tel qu'il a été reçu (avant
/// les retouches du lecteur) : les repères de ses liens sont ceux que les retouches visent.
pub fn navigation_pdf(chemin: &str) -> Result<Navigation, Erreur> {
    let document = pdf::charger(&memoire::origine(chemin)?, &nom_de(chemin))?;
    Ok(navigation::navigation(&document))
}

/// Choisit l'affichage des calques d'un PDF dans le lecteur (`None` : celui du PDF), en mémoire
/// seulement : le fichier ne change pas.
pub fn calques_lecture(chemin: &str, choix: Option<Vec<Visibilite>>) -> Result<(), Erreur> {
    let nom = nom_de(chemin);
    memoire::choisir_calques(chemin, choix, &|octets, choix| {
        appliquer_calques(octets, &nom, choix)
    })
}

/// Le contenu d'une vidéo ou d'un son du PDF, désigné par son rang et son nom (1.4.0).
pub fn lire_media(chemin: &str, rang: usize, nom: &str) -> Result<Vec<u8>, Erreur> {
    let document = pdf::charger(&memoire::pdf(chemin)?, &nom_de(chemin))?;
    crate::medias::contenu(&document, rang, nom)
}

/// Enregistre dans `sortie` une vidéo ou un son du PDF : pour l'ouvrir avec un autre logiciel
/// quand le lecteur ne sait pas le jouer.
pub fn enregistrer_media(chemin: &str, rang: usize, nom: &str, sortie: &str) -> Result<(), Erreur> {
    fichiers::enregistrer(sortie, &lire_media(chemin, rang, nom)?)
}

/// Enregistre dans `sortie` une pièce jointe d'un PDF, désignée par son rang et son nom.
pub fn enregistrer_piece_jointe(
    chemin: &str,
    rang: usize,
    nom: &str,
    sortie: &str,
) -> Result<(), Erreur> {
    let document = pdf::charger(&memoire::pdf(chemin)?, &nom_de(chemin))?;
    fichiers::enregistrer(sortie, &pieces_jointes::contenu(&document, rang, nom)?)
}

/// Un chemin libre dans `dossier` pour `nom` : « nom », sinon « nom (2) », « nom (3) »…
fn chemin_libre(dossier: &Path, nom: &str) -> String {
    let (racine, extension) = match nom.rsplit_once('.') {
        Some((racine, extension)) if !racine.is_empty() => (racine, format!(".{extension}")),
        _ => (nom, String::new()),
    };
    (1..)
        .map(|rang| {
            let fichier = if rang == 1 {
                nom.to_string()
            } else {
                format!("{racine} ({rang}){extension}")
            };
            dossier.join(fichier)
        })
        .find(|candidat| !candidat.exists())
        .map(|libre| libre.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Enregistre toutes les pièces jointes d'un PDF dans `dossier`, sous leur nom, sans remplacer
/// un fichier déjà là (« facture (2).xml ») ; rend les fichiers écrits.
pub fn enregistrer_pieces_jointes(chemin: &str, dossier: &str) -> Result<Vec<String>, Erreur> {
    let document = pdf::charger(&memoire::pdf(chemin)?, &nom_de(chemin))?;
    let mut ecrits = Vec::new();
    for piece in pieces_jointes::lister(&document) {
        let contenu = pieces_jointes::contenu(&document, piece.rang, &piece.nom)?;
        let sortie = chemin_libre(
            Path::new(dossier),
            &pieces_jointes::nom_de_fichier(&piece.nom),
        );
        fichiers::enregistrer(&sortie, &contenu)?;
        ecrits.push(sortie);
    }
    Ok(ecrits)
}

/// Une pièce jointe PDF, écrite dans `dossier` (le dossier temporaire) pour l'ouvrir dans le
/// lecteur ; une autre sorte de fichier ne s'ouvre pas ainsi (elle s'enregistre).
pub fn ouvrir_piece_jointe(
    chemin: &str,
    rang: usize,
    nom: &str,
    dossier: &Path,
) -> Result<String, Erreur> {
    let document = pdf::charger(&memoire::pdf(chemin)?, &nom_de(chemin))?;
    let contenu = pieces_jointes::contenu(&document, rang, nom)?;
    let debut = &contenu[..contenu.len().min(1024)];
    if !debut.windows(5).any(|fenetre| fenetre == b"%PDF-") {
        return Err(Erreur::simple(format!(
            "« {nom} » n'est pas un PDF : enregistrez-la, puis ouvrez-la depuis son dossier."
        )));
    }
    // Un dossier par PDF et par pièce jointe : la rouvrir retrouve son onglet.
    let sous_dossier = {
        use std::hash::{Hash, Hasher};
        let mut empreinte = std::collections::hash_map::DefaultHasher::new();
        chemin.hash(&mut empreinte);
        format!("{:016x}-{rang}", empreinte.finish())
    };
    let dossier = dossier.join(sous_dossier);
    std::fs::create_dir_all(&dossier).map_err(|erreur| {
        Erreur::simple(format!(
            "Le dossier des pièces jointes n'a pas pu être créé : {erreur}"
        ))
    })?;
    let mut fichier = pieces_jointes::nom_de_fichier(nom);
    if !fichier.to_lowercase().ends_with(".pdf") {
        fichier.push_str(".pdf");
    }
    let sortie = dossier.join(fichier).to_string_lossy().into_owned();
    fichiers::enregistrer(&sortie, &contenu)?;
    Ok(sortie)
}

/// Les commentaires déjà présents dans un PDF reçu, d'après son contenu d'origine (avant les
/// retouches du lecteur) : leurs repères ne changent pas d'une retouche à l'autre.
pub fn commentaires_pdf(chemin: &str) -> Result<Vec<Commentaire>, Erreur> {
    let document = pdf::charger(&memoire::origine(chemin)?, &nom_de(chemin))?;
    Ok(commentaires::commentaires(&document))
}

/// Les champs du formulaire d'un PDF, tels qu'il les a reçus (avant les retouches du lecteur).
pub fn formulaire_pdf(chemin: &str) -> Result<Formulaire, Erreur> {
    let document = pdf::charger(&memoire::origine(chemin)?, &nom_de(chemin))?;
    Ok(formulaires::formulaire(&document))
}

/// Les signatures numériques d'un PDF, vérifiées : il est relu sur le disque, tel qu'il a été signé
/// (sans le déchiffrement ni les retouches du lecteur).
pub fn signatures_pdf(chemin: &str) -> Result<Vec<SignaturePdf>, Erreur> {
    let octets = fichiers::lire(chemin, Nature::Pdf)?;
    Ok(signatures::signatures(&octets, &nom_de(chemin)))
}

/// Écrit dans `dossier` la version d'un PDF qu'a signée une signature (ses `fin` premiers octets),
/// pour l'ouvrir à côté : « Version signée 1 - Contrat.pdf ». Rend son chemin.
pub fn version_signee(chemin: &str, fin: usize, dossier: &Path) -> Result<String, Erreur> {
    let octets = fichiers::lire(chemin, Nature::Pdf)?;
    let nom = nom_de(chemin);
    let Some((rang, version)) = signatures::version_signee(&octets, &nom, fin) else {
        return Err(Erreur::simple(format!(
            "La version signée de « {nom} » n'a pas été retrouvée."
        )));
    };
    std::fs::create_dir_all(dossier).map_err(|erreur| {
        Erreur::simple(format!(
            "Le dossier des versions signées n'a pas pu être créé : {erreur}"
        ))
    })?;
    let racine = Path::new(&nom)
        .file_stem()
        .map(|r| r.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Document".into());
    let sortie = dossier.join(format!("Version signée {rang} - {racine}.pdf"));
    let sortie = sortie.to_string_lossy().into_owned();
    fichiers::enregistrer(&sortie, &version)?;
    Ok(sortie)
}

/// Retouches du lecteur, en mémoire seulement (toujours depuis le contenu d'origine du PDF) :
/// commentaires du PDF supprimés ou changés, champs du formulaire remplis. Le lecteur les montre,
/// le PDF enregistré et l'impression les gardent.
pub fn retoucher_lecture(chemin: &str, retouches: &Retouches) -> Result<(), Erreur> {
    let nom = nom_de(chemin);
    memoire::retoucher(chemin, |origine| {
        if retouches.vides() {
            return Ok(None);
        }
        let mut document = pdf::charger(origine, &nom)?;
        // Les liens d'abord : leurs repères sont ceux du PDF d'origine, avant les suppressions.
        liens::retoucher(&mut document, &retouches.liens)?;
        commentaires::retoucher(&mut document, retouches);
        formulaires::remplir(&mut document, &retouches.champs)?;
        images_edition::appliquer(&mut document, &retouches.images, image_de_remplacement)?;
        if let Some(signets) = &retouches.signets {
            signets::reecrire(&mut document, signets)?;
        }
        pdf::ecrire(document).map(Some)
    })
}

/// Les titres du PDF ouvert dans le lecteur (texte reconnu compris), pour en faire des signets
/// (1.5.0) ; rien n'est écrit dans le PDF.
pub fn titres_pdf(chemin: &str) -> Result<Vec<titres::TitreTrouve>, Erreur> {
    titres::trouver(memoire::pdf(chemin)?, &nom_de(chemin))
}

/// Ouvre le lien d'un PDF (page web, e-mail), après l'accord de l'utilisateur dans le lecteur.
pub fn ouvrir_lien(adresse: &str) -> Result<(), Erreur> {
    ouverture::ouvrir_lien(adresse)
}

/// Fichier des réglages de confidentialité : recherche des mises à jour, statistiques anonymes.
const CONFIDENTIALITE: &str = "confidentialite.json";

fn reglages_de_confidentialite(dossier: &Path) -> Result<confidentialite::Reglages, Erreur> {
    lire_reglages(dossier, CONFIDENTIALITE).map(|contenu| confidentialite::Reglages::lire(&contenu))
}

/// Réglages de confidentialité, tels que l'interface les présente.
pub fn confidentialite(dossier: &Path) -> Result<Confidentialite, Erreur> {
    Ok(reglages_de_confidentialite(dossier)?.etat(confidentialite::adresse().is_some()))
}

/// Relit les réglages de confidentialité, les modifie et les enregistre s'ils ont changé, un
/// appel à la fois : un signal qui aboutit pendant qu'on change un réglage ne l'efface pas.
fn modifier_confidentialite(
    dossier: &Path,
    modifier: impl FnOnce(&mut confidentialite::Reglages) -> Result<(), Erreur>,
) -> Result<confidentialite::Reglages, Erreur> {
    static ECRITURE: Mutex<()> = Mutex::new(());
    let _une_a_la_fois = ECRITURE.lock().unwrap_or_else(PoisonError::into_inner);
    let lus = reglages_de_confidentialite(dossier)?;
    let mut reglages = lus.clone();
    modifier(&mut reglages)?;
    if reglages != lus {
        enregistrer_reglages(dossier, CONFIDENTIALITE, &reglages.texte())?;
    }
    Ok(reglages)
}

/// Change les réglages de confidentialité donnés ; les autres restent tels quels.
pub fn regler_confidentialite(
    dossier: &Path,
    mises_a_jour: Option<bool>,
    statistiques: Option<bool>,
) -> Result<Confidentialite, Erreur> {
    let reglages = modifier_confidentialite(dossier, |reglages| {
        reglages.regler(mises_a_jour, statistiques)
    })?;
    Ok(reglages.etat(confidentialite::adresse().is_some()))
}

/// Envoie le signal d'ouverture si l'utilisateur a accepté les statistiques anonymes, une seule
/// fois par lancement, même si l'interface se recharge ; `true` si un signal est parti.
pub fn signaler_ouverture(dossier: &Path, langue: &str) -> Result<bool, Erreur> {
    static ENVOYE: AtomicBool = AtomicBool::new(false);
    let Some(adresse) = confidentialite::adresse() else {
        return Ok(false);
    };
    if reglages_de_confidentialite(dossier)?.statistiques != Some(true)
        || ENVOYE.swap(true, Ordering::SeqCst)
    {
        return Ok(false);
    }
    signaler(adresse, dossier, langue, &confidentialite::systeme())
}

/// Envoie le signal à `adresse` : le premier reçu annonce l'installation, les suivants des
/// ouvertures ; s'il n'arrive pas, l'installation sera annoncée au prochain lancement.
fn signaler(adresse: &str, dossier: &Path, langue: &str, systeme: &str) -> Result<bool, Erreur> {
    // Numéro écarté (fichier modifié à la main) : un nouveau est tiré.
    let reglages = modifier_confidentialite(dossier, |reglages| reglages.regler(None, None))?;
    let Some(signal) = reglages.signal(langue, systeme) else {
        return Ok(false);
    };
    confidentialite::envoyer(adresse, &signal)?;
    if signal.evenement == "installation" {
        // Relu après l'envoi : un réglage changé entre-temps est gardé.
        modifier_confidentialite(dossier, |reglages| {
            if reglages.installation.as_deref() == Some(signal.installation.as_str()) {
                reglages.installation_signalee = true;
            }
            Ok(())
        })?;
    }
    Ok(true)
}

/// Documents Word, classeurs Excel et présentations PowerPoint en PDF, dans `dossier`.
pub fn office_en_pdf(
    fichiers: &[String],
    dossier: &str,
    progression: impl Fn(usize, usize),
) -> Result<Conversions, Erreur> {
    office::en_pdf(fichiers, dossier, progression)
}

/// PDF en documents Word modifiables, dans `dossier`.
pub fn pdf_en_word(
    fichiers: &[String],
    dossier: &str,
    progression: impl Fn(usize, usize),
) -> Result<Conversions, Erreur> {
    office::pdf_en_word(fichiers, dossier, progression)
}

/// Fichiers confiés à l'application par le système : l'outil demandé et les fichiers. Sous
/// Windows, par la ligne de commande (clic droit dans l'Explorateur) :
/// `Automat-PDF.exe --outil compresser "C:\…\paie.pdf"` ; sous macOS, par les services du clic
/// droit dans le Finder, « Ouvrir avec » ou l'icône du Dock (`services`, `lib`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recus {
    pub outil: Option<String>,
    pub fichiers: Vec<String>,
}

/// Ce que demande une ligne de commande (nom du programme compris) ; `None` s'il n'y a rien à ouvrir.
pub fn recus_de(arguments: impl IntoIterator<Item = String>) -> Option<Recus> {
    let mut outil = None;
    let mut fichiers = Vec::new();
    let mut arguments = arguments.into_iter().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--outil" {
            outil = arguments.next();
        } else if !argument.starts_with('-') {
            fichiers.push(argument);
        }
    }
    (!fichiers.is_empty()).then_some(Recus { outil, fichiers })
}

/// Fichiers confiés par le système, gardés tant que l'interface n'est pas prête à les recevoir :
/// plusieurs fichiers choisis dans l'Explorateur lancent chacun l'application, et les lancements
/// suivants arrivent souvent avant que la fenêtre ait fini de se charger ; sous macOS, les fichiers
/// qui ont lancé l'application arrivent aussi avant l'interface.
#[derive(Debug, Default)]
pub struct Reception {
    prete: bool,
    en_attente: Vec<Recus>,
}

impl Reception {
    pub fn new(au_lancement: Option<Recus>) -> Self {
        Reception {
            prete: false,
            en_attente: au_lancement.into_iter().collect(),
        }
    }

    /// Fichiers d'un nouveau lancement : rendus s'il faut les remettre aussitôt à l'interface,
    /// gardés sinon.
    pub fn recevoir(&mut self, recus: Recus) -> Option<Recus> {
        if self.prete {
            return Some(recus);
        }
        self.en_attente.push(recus);
        None
    }

    /// L'interface est prête : elle prend les fichiers gardés, et recevra les suivants aussitôt.
    pub fn remettre(&mut self) -> Vec<Recus> {
        self.prete = true;
        std::mem::take(&mut self.en_attente)
    }
}

/// Contenu d'un fichier de réglages de l'application (vide s'il n'existe pas encore).
pub fn lire_reglages(dossier: &Path, nom: &str) -> Result<String, Erreur> {
    match std::fs::read_to_string(dossier.join(nom)) {
        Ok(contenu) => Ok(contenu),
        Err(erreur) if erreur.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(erreur) => Err(Erreur::simple(format!(
            "Les réglages n'ont pas pu être lus : {erreur}"
        ))),
    }
}

/// Enregistre un fichier de réglages : écrit à côté puis mis en place d'un coup, il n'est jamais
/// laissé à moitié écrit.
pub fn enregistrer_reglages(dossier: &Path, nom: &str, contenu: &str) -> Result<(), Erreur> {
    let echec = |erreur: std::io::Error| {
        Erreur::simple(format!(
            "Les réglages n'ont pas pu être enregistrés : {erreur}"
        ))
    };
    std::fs::create_dir_all(dossier).map_err(echec)?;
    let provisoire = dossier.join(format!("{nom}.tmp"));
    std::fs::write(&provisoire, contenu).map_err(echec)?;
    std::fs::rename(&provisoire, dossier.join(nom)).map_err(echec)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::essais::{fichier_temporaire, pdf_herite, serveur_local};

    #[test]
    fn enregistre_ou_ouvre_les_pieces_jointes_sans_lancer_un_programme() {
        let chemin = fichier_temporaire(
            "pieces-jointes",
            "Dossier.pdf",
            &crate::essais::pdf_pieces_jointes(),
        );
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("pieces-jointes-sorties");
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        let ecrits = enregistrer_pieces_jointes(&chemin, dossier.to_str().unwrap()).unwrap();
        let noms: Vec<String> = ecrits.iter().map(|c| nom_de(c)).collect();
        assert_eq!(noms, vec!["facture.xml", "outil.exe", "Attestation.pdf"]);
        assert_eq!(std::fs::read(&ecrits[0]).unwrap(), b"<facture>42</facture>");
        // Une deuxième fois : rien n'est remplacé.
        let encore = enregistrer_pieces_jointes(&chemin, dossier.to_str().unwrap()).unwrap();
        assert_eq!(nom_de(&encore[0]), "facture (2).xml");
        // Le PDF joint s'ouvre dans le lecteur (depuis le dossier temporaire) ; le programme, non.
        let temporaire = dossier.join("temporaire");
        let ouvert = ouvrir_piece_jointe(&chemin, 2, "Attestation.pdf", &temporaire).unwrap();
        assert!(ouvert.ends_with("Attestation.pdf"));
        assert!(std::fs::read(&ouvert).unwrap().starts_with(b"%PDF"));
        assert_eq!(
            ouvrir_piece_jointe(&chemin, 2, "Attestation.pdf", &temporaire).unwrap(),
            ouvert,
            "la rouvrir retrouve le même fichier"
        );
        assert!(ouvrir_piece_jointe(&chemin, 1, "outil.exe", &temporaire).is_err());
        let sortie = dossier.join("une.xml");
        enregistrer_piece_jointe(&chemin, 0, "facture.xml", sortie.to_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&sortie).unwrap(), b"<facture>42</facture>");
        std::fs::remove_dir_all(&dossier).ok();
    }

    #[test]
    fn le_lecteur_montre_les_calques_choisis_et_le_fichier_reste() {
        let chemin = fichier_temporaire("calques", "Plan.pdf", &crate::essais::pdf_calques());
        let mots = |chemin: &str| -> Vec<String> {
            mots_page(chemin, 0)
                .unwrap()
                .into_iter()
                .map(|m| m.texte)
                .collect()
        };
        assert_eq!(mots(&chemin), vec!["Murs", "Bonjour"]);
        let navigation = navigation_pdf(&chemin).unwrap();
        let crate::calques::ElementCalque::Calque { repere, .. } = &navigation.calques.elements[0]
        else {
            unreachable!()
        };
        calques_lecture(
            &chemin,
            Some(vec![Visibilite {
                repere: repere.clone(),
                visible: false,
            }]),
        )
        .unwrap();
        assert_eq!(mots(&chemin), vec!["Bonjour"], "les murs masqués");
        assert!(textes_pdf(&chemin).unwrap()[0].contains("Bonjour"));
        assert!(!textes_pdf(&chemin).unwrap()[0].contains("Murs"));
        // Le contenu, et donc ce qu'on enregistre, ne change pas.
        assert_eq!(
            memoire::pdf(&chemin).unwrap().as_slice(),
            crate::essais::pdf_calques().as_slice()
        );
        calques_lecture(&chemin, None).unwrap();
        assert_eq!(mots(&chemin), vec!["Murs", "Bonjour"]);
    }

    #[test]
    fn enregistre_les_pages_choisies_de_plusieurs_pdf() {
        let a = fichier_temporaire("organiser", "a.pdf", &pdf_herite(2, "A"));
        let b = fichier_temporaire("organiser", "b.pdf", &pdf_herite(3, "B"));
        let sortie = fichier_temporaire("organiser", "resultat.pdf", b"");
        let choix = |chemin: &str, page| PageChoisie {
            chemin: chemin.to_string(),
            page,
            ..Default::default()
        };
        enregistrer_pages(&[choix(&b, 2), choix(&a, 0), choix(&b, 0)], &sortie).unwrap();
        assert_eq!(infos_pdf(&sortie).unwrap(), 3);
        assert_eq!(pages_pdf(&sortie).unwrap().len(), 3);
        let vignette = vignette_pdf(&sortie, 0, 120).unwrap();
        assert_eq!(&vignette[..2], [0xFF, 0xD8]);
        // Un fichier modifié est relu, pas pris dans la mémoire.
        enregistrer_pages(&[choix(&a, 1)], &sortie).unwrap();
        assert_eq!(pages_pdf(&sortie).unwrap().len(), 1);
    }

    #[test]
    fn ajoute_des_pages_blanches_a_leur_taille() {
        let a = fichier_temporaire("blanches", "a.pdf", &pdf_herite(2, "A"));
        let sortie = fichier_temporaire("blanches", "resultat.pdf", b"");
        let blanche = |largeur, hauteur, rotation| PageChoisie {
            blanche: Some(FormatPage { largeur, hauteur }),
            rotation,
            ..Default::default()
        };
        let page = |page| PageChoisie {
            chemin: a.clone(),
            page,
            ..Default::default()
        };
        enregistrer_pages(
            &[
                blanche(595.28, 841.89, 0),
                page(1),
                blanche(841.89, 595.28, 0),
                page(0),
                blanche(612.0, 792.0, 90),
            ],
            &sortie,
        )
        .unwrap();
        let formats = pages_pdf(&sortie).unwrap();
        let tailles: Vec<(i32, i32)> = formats
            .iter()
            .map(|format| (format.largeur.round() as i32, format.hauteur.round() as i32))
            .collect();
        // La page tournée d'un quart de tour s'affiche en largeur.
        assert_eq!(
            tailles,
            [(595, 842), (595, 842), (842, 595), (595, 842), (792, 612)]
        );
        let textes =
            texte::textes(Arc::new(std::fs::read(&sortie).unwrap()), "resultat.pdf").unwrap();
        assert!(textes[0].trim().is_empty() && textes[2].trim().is_empty());
        assert!(
            textes[1].contains("A 2") && textes[3].contains("A 1"),
            "{textes:?}"
        );
        // Rien que des pages blanches : un PDF de pages blanches.
        enregistrer_pages(
            &[blanche(200.0, 100.0, 0), blanche(1.0, 99_999.0, 0)],
            &sortie,
        )
        .unwrap();
        let formats = pages_pdf(&sortie).unwrap();
        assert_eq!((formats[0].largeur, formats[0].hauteur), (200.0, 100.0));
        // Taille ramenée dans les limites d'une page PDF.
        assert_eq!((formats[1].largeur, formats[1].hauteur), (3.0, 14_400.0));
        let vignette = vignette_pdf(&sortie, 0, 120).unwrap();
        assert_eq!(&vignette[..2], [0xFF, 0xD8]);
    }

    #[test]
    fn extrait_un_pdf_par_page_choisie() {
        let pdf = fichier_temporaire("extraire", "Rapport.pdf", &pdf_herite(12, "R"));
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("extraire");
        let _ = std::fs::remove_dir_all(dossier.join("Rapport - pages extraites"));
        let cible = extraire_pages(
            &pdf,
            &[10, 1],
            dossier.to_str().unwrap(),
            "Rapport - pages extraites",
        )
        .unwrap();
        let mut noms: Vec<String> = std::fs::read_dir(&cible)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        noms.sort();
        assert_eq!(noms, ["Rapport - page 002.pdf", "Rapport - page 011.pdf"]);
        // Chaque fichier a une page : la bonne.
        for (nom, attendu) in noms.iter().zip(["R 2", "R 11"]) {
            let octets = std::fs::read(Path::new(&cible).join(nom)).unwrap();
            let textes = texte::textes(Arc::new(octets), nom).unwrap();
            assert_eq!(textes.len(), 1);
            assert!(textes[0].contains(attendu), "{nom} : {:?}", textes[0]);
        }
        let erreur = extraire_pages(&pdf, &[12], dossier.to_str().unwrap(), "x").unwrap_err();
        assert!(erreur.message.contains("page 13"));
        assert!(extraire_pages(&pdf, &[], dossier.to_str().unwrap(), "x").is_err());
    }

    #[test]
    fn exporte_les_pages_choisies_en_images() {
        let pdf = fichier_temporaire("images", "Rapport.pdf", &pdf_herite(3, "R"));
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("images");
        let _ = std::fs::remove_dir_all(dossier.join("Rapport - images"));
        let cible = pdf_en_images(
            &pdf,
            &[0, 2],
            FormatImage::Png,
            72,
            dossier.to_str().unwrap(),
        )
        .unwrap();
        let mut noms: Vec<String> = std::fs::read_dir(&cible)
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        noms.sort();
        assert_eq!(noms, ["Rapport - page 001.png", "Rapport - page 003.png"]);
        let erreur = pdf_en_images(&pdf, &[5], FormatImage::Jpeg, 72, dossier.to_str().unwrap())
            .unwrap_err();
        assert!(erreur.message.contains("page 6"));
    }

    #[test]
    fn cree_un_pdf_par_personne_protege_par_son_mot_de_passe() {
        let paie = fichier_temporaire("personnes", "paie.pdf", &pdf_herite(5, "Bulletin"));
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("personnes");
        let personne = |nom: &str, pages: Vec<usize>, mot_de_passe: Option<&str>| FichierPersonne {
            nom: nom.to_string(),
            pages,
            mot_de_passe: mot_de_passe.map(str::to_string),
        };
        let personnes = [
            personne("DUPONT Jean", vec![0, 1], None),
            personne("MBARGA Awa", vec![4, 2], Some("15/03/1985")),
        ];
        let separation =
            separer_par_personne(&paie, &personnes, dossier.to_str().unwrap(), "Bulletins")
                .unwrap();
        assert!(separation.fichiers[0].ends_with("DUPONT Jean.pdf"));
        let lire = |chemin: &str| std::fs::read(chemin).unwrap();
        assert_eq!(
            texte::textes(Arc::new(lire(&separation.fichiers[0])), "a.pdf").unwrap(),
            ["Bulletin 1\n", "Bulletin 2\n"]
        );
        // Le second ne s'ouvre qu'avec son mot de passe ; ses pages sont dans l'ordre demandé.
        let protege = lire(&separation.fichiers[1]);
        assert!(pdf::charger(&protege, "b.pdf").is_err());
        let libre = securite::deverrouiller(&protege, "b.pdf", "15/03/1985").unwrap();
        assert_eq!(
            texte::textes(Arc::new(libre), "b.pdf").unwrap(),
            ["Bulletin 5\n", "Bulletin 3\n"]
        );
        // Une page qui n'existe pas est signalée.
        let erreur = separer_par_personne(
            &paie,
            &[personne("X", vec![7], None)],
            dossier.to_str().unwrap(),
            "Bulletins",
        )
        .unwrap_err();
        assert!(erreur.message.contains("page 8"), "{}", erreur.message);
    }

    #[test]
    fn garde_les_reglages_d_une_fois_sur_l_autre() {
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("reglages");
        let _ = std::fs::remove_dir_all(&dossier);
        assert_eq!(lire_reglages(&dossier, "enchainements.json").unwrap(), "");
        enregistrer_reglages(&dossier, "enchainements.json", r#"[{"nom":"Paie"}]"#).unwrap();
        enregistrer_reglages(
            &dossier,
            "enchainements.json",
            r#"[{"nom":"Paie mensuelle"}]"#,
        )
        .unwrap();
        assert_eq!(
            lire_reglages(&dossier, "enchainements.json").unwrap(),
            r#"[{"nom":"Paie mensuelle"}]"#
        );
        assert!(!dossier.join("enchainements.json.tmp").exists());
    }

    /// Événement de chaque signal reçu par le serveur local.
    fn evenements(requetes: &[crate::essais::RequeteRecue]) -> Vec<String> {
        requetes
            .iter()
            .map(|(_, _, corps)| {
                let signal: serde_json::Value = serde_json::from_str(corps).unwrap();
                signal["evenement"].as_str().unwrap().to_string()
            })
            .collect()
    }

    #[test]
    fn n_envoie_les_statistiques_qu_apres_un_oui() {
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("confidentialite");
        let _ = std::fs::remove_dir_all(&dossier);
        let serveur = serveur_local(|_, _| (200, "", r#"{"ok":true}"#.to_string()));
        let signaler_ici = || signaler(&serveur.adresse, &dossier, "fr-FR", "Windows 11").unwrap();

        // Premier lancement : la question n'a pas encore reçu de réponse, rien ne part.
        let neuf = confidentialite(&dossier).unwrap();
        assert_eq!(neuf.statistiques, None);
        assert!(neuf.mises_a_jour);
        assert!(!signaler_ici());
        // « Non merci » : rien ne part, et aucun numéro n'est tiré.
        regler_confidentialite(&dossier, Some(true), Some(false)).unwrap();
        assert!(!signaler_ici());
        assert!(serveur.requetes().is_empty());
        let fichier = lire_reglages(&dossier, CONFIDENTIALITE).unwrap();
        assert!(fichier.contains(r#""installation": null"#), "{fichier}");

        // « Oui » : le premier signal annonce l'installation, les suivants des ouvertures.
        let accepte = regler_confidentialite(&dossier, None, Some(true)).unwrap();
        assert_eq!(accepte.statistiques, Some(true));
        assert!(accepte.mises_a_jour, "réglage des mises à jour gardé");
        assert!(signaler_ici());
        assert!(signaler_ici());
        let requetes = serveur.requetes();
        assert_eq!(evenements(&requetes), ["installation", "ouverture"]);
        let numero = |rang: usize| {
            let signal: serde_json::Value = serde_json::from_str(&requetes[rang].2).unwrap();
            signal["installation"].as_str().unwrap().to_string()
        };
        assert_eq!(numero(0), numero(1), "même installation");

        // Les mises à jour se coupent sans toucher aux statistiques.
        let coupees = regler_confidentialite(&dossier, Some(false), None).unwrap();
        assert!(!coupees.mises_a_jour);
        assert_eq!(coupees.statistiques, Some(true));
        std::fs::remove_dir_all(&dossier).unwrap();
    }

    #[test]
    fn garde_un_reglage_change_pendant_l_envoi() {
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("confidentialite-pendant");
        let _ = std::fs::remove_dir_all(&dossier);
        regler_confidentialite(&dossier, None, Some(true)).unwrap();
        // Le service répond lentement ; pendant ce temps, la recherche des mises à jour est coupée.
        let lent = serveur_local(|_, _| {
            std::thread::sleep(std::time::Duration::from_millis(600));
            (200, "", r#"{"ok":true}"#.to_string())
        });
        std::thread::scope(|fils| {
            let envoi = fils.spawn(|| signaler(&lent.adresse, &dossier, "fr", "Windows 11"));
            std::thread::sleep(std::time::Duration::from_millis(200));
            regler_confidentialite(&dossier, Some(false), None).unwrap();
            assert!(envoi.join().unwrap().unwrap());
        });
        let apres = reglages_de_confidentialite(&dossier).unwrap();
        assert!(
            !apres.mises_a_jour,
            "le réglage changé pendant l'envoi est gardé"
        );
        assert!(apres.installation_signalee);
        std::fs::remove_dir_all(&dossier).unwrap();
    }

    #[test]
    fn annonce_l_installation_tant_qu_elle_n_est_pas_arrivee() {
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("confidentialite-panne");
        let _ = std::fs::remove_dir_all(&dossier);
        regler_confidentialite(&dossier, None, Some(true)).unwrap();
        let en_panne = serveur_local(|_, _| (500, "", String::new()));
        let erreur = signaler(&en_panne.adresse, &dossier, "fr", "Windows 10").unwrap_err();
        assert!(erreur.message.contains("500"), "{}", erreur.message);
        let repare = serveur_local(|_, _| (200, "", r#"{"ok":true}"#.to_string()));
        assert!(signaler(&repare.adresse, &dossier, "fr", "Windows 10").unwrap());
        assert!(signaler(&repare.adresse, &dossier, "fr", "Windows 10").unwrap());
        assert_eq!(
            evenements(&repare.requetes()),
            ["installation", "ouverture"]
        );
        std::fs::remove_dir_all(&dossier).unwrap();
    }

    #[test]
    fn lit_les_fichiers_confies_par_l_explorateur() {
        let ligne = |arguments: &[&str]| recus_de(arguments.iter().map(|a| a.to_string()));
        assert_eq!(
            ligne(&[
                "Automat-PDF.exe",
                "--outil",
                "compresser",
                r"C:\Paie\octobre.pdf"
            ]),
            Some(Recus {
                outil: Some("compresser".into()),
                fichiers: vec![r"C:\Paie\octobre.pdf".into()]
            })
        );
        assert_eq!(
            ligne(&["Automat-PDF.exe", "a.pdf", "b.pdf"]).map(|r| (r.outil, r.fichiers.len())),
            Some((None, 2))
        );
        // Lancement ordinaire, ou option inconnue sans fichier : rien à ouvrir.
        assert_eq!(ligne(&["Automat-PDF.exe"]), None);
        assert_eq!(ligne(&["Automat-PDF.exe", "--outil", "fusionner"]), None);
    }

    #[test]
    fn garde_les_fichiers_arrives_avant_que_l_interface_soit_prete() {
        let recus = |fichier: &str| Recus {
            outil: Some("fusionner".into()),
            fichiers: vec![fichier.into()],
        };
        // Trois PDF choisis, l'application fermée : le premier lancement ouvre la fenêtre, les deux
        // autres lui confient leur fichier pendant qu'elle se charge.
        let mut reception = Reception::new(Some(recus("a.pdf")));
        assert_eq!(reception.recevoir(recus("b.pdf")), None);
        assert_eq!(reception.recevoir(recus("c.pdf")), None);
        assert_eq!(
            reception.remettre(),
            [recus("a.pdf"), recus("b.pdf"), recus("c.pdf")]
        );
        // L'interface écoute désormais : les suivants lui vont directement, rien n'est gardé.
        assert_eq!(reception.recevoir(recus("d.pdf")), Some(recus("d.pdf")));
        assert!(reception.remettre().is_empty());
        // Lancement ordinaire : rien à remettre.
        assert!(Reception::new(None).remettre().is_empty());
    }

    #[test]
    fn nomme_d_apres_le_chemin() {
        assert_eq!(nom_de("/tmp/Paie mars.pdf"), "Paie mars.pdf");
        assert_eq!(sans_extension("Paie mars.PDF"), "Paie mars");
        assert_eq!(sans_extension("notes.txt"), "notes.txt");
    }
}
