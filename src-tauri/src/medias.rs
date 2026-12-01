//! Vidéos et sons d'un PDF, pour le lecteur : leur cadre sur la page (là où les jouer), leur nom,
//! leur type, puis leur contenu. Un PDF les porte de quatre façons :
//! - un écran (`/Screen`) qu'une action `/Rendition` fait jouer : la norme PDF, celle d'Acrobat ;
//!   l'action peut venir de l'écran lui-même, d'un lien ou d'un bouton qui le désigne (`/AN`) ;
//! - un contenu riche (`/RichMedia`) : la vidéo est l'une de ses pièces (`/Assets`), jouée par
//!   Acrobat lui-même, ou par un lecteur Flash joint, que le lecteur laisse de côté ;
//! - un film (`/Movie`, ancien) ;
//! - un son (`/Sound`) : des échantillons bruts, rejoués en WAV.
//!
//! Seul un fichier intégré au PDF se joue : une vidéo sur Internet n'est pas chargée (le lecteur
//! propose de l'ouvrir dans le navigateur), un fichier à côté du PDF non plus. Rien ne se joue sans
//! un clic.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;

use crate::erreur::Erreur;
use crate::geometrie::{Cadre, boite, rectangle, resoudre};
use crate::navigation::adresse_sure;
use crate::pieces_jointes;

/// Médias listés au plus.
const MEDIAS_MAX: usize = 200;
/// Actions suivies au plus depuis une annotation (`/Next`) : un PDF piégé ne fait pas boucler.
const ACTIONS_MAX: usize = 32;
/// Profondeur au plus d'un choix de rendus (`/SR`) ou d'un extrait (`/MCS`).
const PROFONDEUR_MAX: usize = 8;
/// Taille d'un média décompressé au plus (une bombe de compression ne passe pas).
const TAILLE_MAX: usize = 1 << 30;

/// Une vidéo, ou un son.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SorteMedia {
    Video,
    Son,
}

/// Ce que le lecteur peut en faire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Intégré au PDF, dans un format que le lecteur joue.
    Lisible,
    /// Intégré au PDF, dans un format que le lecteur ne joue pas (Flash, AVI…) : il s'enregistre,
    /// pour l'ouvrir avec un autre logiciel.
    Format,
    /// Sur Internet : il s'ouvre dans le navigateur.
    Internet,
    /// Dans un fichier à côté du PDF : le lecteur ne va pas le chercher.
    Absent,
}

/// Une vidéo ou un son du PDF.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    /// Son rang dans le document : avec son nom, il le désigne pour le lire.
    pub rang: usize,
    /// Sa page (à partir de 0).
    pub page: usize,
    /// Le cadre où le jouer : en points de la page affichée, depuis son coin en haut à gauche
    /// (comme les liens).
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
    pub sorte: SorteMedia,
    pub nom: String,
    /// Son type, celui que le lecteur donne à la vidéo (« video/mp4 »).
    pub type_mime: String,
    pub taille: Option<u64>,
    pub source: Source,
    /// Son adresse, quand il est sur Internet.
    pub adresse: Option<String>,
    /// Le PDF dessine lui-même son affiche ; sinon le lecteur montre un cadre.
    pub dessine: bool,
}

/// Où est le contenu d'un média.
#[derive(Clone, Copy)]
enum Fichier<'a> {
    /// Une spécification de fichier : intégrée (`/EF`), sur Internet (`/FS /URL`) ou à côté.
    Specification(&'a Dictionary),
    /// Un nom de fichier seul : à côté du PDF, ou une adresse.
    Nom(&'a [u8]),
    /// Les échantillons d'un son (`/Sound`).
    Son(&'a Stream),
}

/// Un média trouvé : sa page, l'annotation où le jouer, son fichier et le type que le PDF lui
/// donne (`/CT`).
struct Trouve<'a> {
    page: usize,
    annotation: &'a Dictionary,
    fichier: Fichier<'a>,
    type_donne: Option<String>,
}

/// Le type d'un média d'après l'extension de son nom.
fn type_du_nom(nom: &str) -> Option<&'static str> {
    let (_, extension) = nom.rsplit_once('.')?;
    Some(match extension.to_ascii_lowercase().as_str() {
        // Un film QuickTime a la forme d'un MP4 : les deux moteurs le jouent sous ce type.
        "mp4" | "m4v" | "mov" | "qt" => "video/mp4",
        "webm" => "video/webm",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" | "oga" => "audio/ogg",
        "flv" | "f4v" => "video/x-flv",
        "swf" => "application/x-shockwave-flash",
        "avi" => "video/x-msvideo",
        "wmv" => "video/x-ms-wmv",
        "wma" => "audio/x-ms-wma",
        "mpg" | "mpeg" => "video/mpeg",
        "3gp" => "video/3gpp",
        "aif" | "aiff" => "audio/aiff",
        _ => return None,
    })
}

/// Le type donné par le PDF, ramené à celui que les moteurs du lecteur connaissent.
fn type_ramene(donne: &str) -> String {
    let donne = donne.trim().to_ascii_lowercase();
    match donne.as_str() {
        "video/quicktime" | "video/x-m4v" | "application/mp4" => "video/mp4".into(),
        "audio/mp3" | "audio/x-mp3" | "audio/mpeg3" => "audio/mpeg".into(),
        "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "audio/wav".into(),
        "audio/x-m4a" | "audio/aac" | "audio/x-aac" => "audio/mp4".into(),
        _ => donne,
    }
}

/// Un type que WebView2 (Windows) et WebKit (macOS) jouent tous deux.
fn lisible(type_mime: &str) -> bool {
    matches!(
        type_mime,
        "video/mp4" | "video/webm" | "audio/mpeg" | "audio/mp4" | "audio/wav"
    )
}

/// Un type de vidéo ou de son, même illisible (le reste n'est pas un média : un lecteur Flash).
fn est_un_media(type_mime: &str) -> bool {
    type_mime.starts_with("video/") || type_mime.starts_with("audio/")
}

fn sorte_de(type_mime: &str) -> SorteMedia {
    if type_mime.starts_with("audio/") {
        SorteMedia::Son
    } else {
        SorteMedia::Video
    }
}

/// Le nom d'un objet, résolu.
fn nom_de<'a>(document: &'a Document, objet: Option<&'a Object>) -> Option<&'a [u8]> {
    resoudre(document, objet?).as_name().ok()
}

/// Les actions d'une annotation : `/A` et celles de `/AA` (page ouverte, clic…), avec celles qui
/// les suivent (`/Next`).
fn actions<'a>(document: &'a Document, annotation: &'a Dictionary) -> Vec<&'a Dictionary> {
    let mut a_voir: Vec<&Object> = Vec::new();
    if let Ok(action) = annotation.get(b"A") {
        a_voir.push(action);
    }
    if let Ok(Object::Dictionary(supplementaires)) =
        annotation.get(b"AA").map(|o| resoudre(document, o))
    {
        a_voir.extend(supplementaires.iter().map(|(_, action)| action));
    }
    let mut trouvees: Vec<&Dictionary> = Vec::new();
    while let Some(objet) = a_voir.pop() {
        if trouvees.len() >= ACTIONS_MAX {
            break;
        }
        match resoudre(document, objet) {
            Object::Dictionary(action) => {
                if trouvees.iter().any(|vue| std::ptr::eq(*vue, action)) {
                    continue;
                }
                trouvees.push(action);
                if let Ok(suivante) = action.get(b"Next") {
                    a_voir.push(suivante);
                }
            }
            Object::Array(suite) => a_voir.extend(suite.iter()),
            _ => {}
        }
    }
    trouvees
}

/// Les extraits de média (`/MCD`) d'un rendu : un rendu de média (`/MR`), ou un choix de rendus
/// (`/SR`), dans l'ordre où le PDF les préfère.
fn extraits<'a>(
    document: &'a Document,
    rendu: &'a Dictionary,
    profondeur: usize,
    sortie: &mut Vec<&'a Dictionary>,
) {
    if profondeur > PROFONDEUR_MAX {
        return;
    }
    match nom_de(document, rendu.get(b"S").ok()) {
        Some(b"MR") => {
            let mut extrait = rendu
                .get(b"C")
                .ok()
                .and_then(|c| resoudre(document, c).as_dict().ok());
            // Une section d'extrait (`/MCS`) renvoie à l'extrait entier (`/D`).
            for _ in 0..PROFONDEUR_MAX {
                let Some(actuel) = extrait else { break };
                match nom_de(document, actuel.get(b"S").ok()) {
                    Some(b"MCS") => {
                        extrait = actuel
                            .get(b"D")
                            .ok()
                            .and_then(|d| resoudre(document, d).as_dict().ok());
                    }
                    _ => {
                        sortie.push(actuel);
                        break;
                    }
                }
            }
        }
        Some(b"SR") => {
            if let Ok(Object::Array(rendus)) = rendu.get(b"R").map(|o| resoudre(document, o)) {
                for rendu in rendus {
                    if let Object::Dictionary(rendu) = resoudre(document, rendu) {
                        extraits(document, rendu, profondeur + 1, sortie);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Le fichier désigné par un objet : une spécification de fichier, ou un nom.
fn fichier_de<'a>(document: &'a Document, objet: &'a Object) -> Option<Fichier<'a>> {
    match resoudre(document, objet) {
        Object::Dictionary(specification) => Some(Fichier::Specification(specification)),
        Object::String(nom, _) => Some(Fichier::Nom(nom)),
        _ => None,
    }
}

/// Le type que le PDF donne à un extrait (`/CT`).
fn type_donne(document: &Document, extrait: &Dictionary) -> Option<String> {
    let objet = resoudre(document, extrait.get(b"CT").ok()?);
    lopdf::decode_text_string(objet)
        .ok()
        .or_else(|| {
            objet
                .as_name()
                .ok()
                .map(|n| String::from_utf8_lossy(n).into_owned())
        })
        .filter(|texte| texte.contains('/'))
}

/// Les médias de chaque page, dans l'ordre des pages et de leurs annotations ; chacun une fois,
/// même si plusieurs actions le jouent.
fn trouver(document: &Document) -> Vec<Trouve<'_>> {
    let pages: Vec<(usize, &Dictionary)> = document
        .get_pages()
        .into_values()
        .enumerate()
        .filter_map(|(rang, id)| Some((rang, document.get_dictionary(id).ok()?)))
        .collect();
    // La page de chaque annotation désignée par une référence (la cible d'une action /AN).
    let mut annotations: HashMap<ObjectId, (usize, &Dictionary)> = HashMap::new();
    for &(rang, page) in &pages {
        if let Ok(Object::Array(liste)) = page.get(b"Annots").map(|o| resoudre(document, o)) {
            for reference in liste {
                if let (Ok(id), Object::Dictionary(annotation)) =
                    (reference.as_reference(), resoudre(document, reference))
                {
                    annotations.insert(id, (rang, annotation));
                }
            }
        }
    }
    let mut trouves: Vec<Trouve<'_>> = Vec::new();
    // Un écran joué par plusieurs actions (sa page ouverte, un bouton) : une seule fois.
    let mut vus: HashSet<(usize, usize)> = HashSet::new();
    for &(rang, page) in &pages {
        let Ok(Object::Array(liste)) = page.get(b"Annots").map(|o| resoudre(document, o)) else {
            continue;
        };
        for annotation in liste {
            if trouves.len() >= MEDIAS_MAX {
                return trouves;
            }
            let Object::Dictionary(annotation) = resoudre(document, annotation) else {
                continue;
            };
            match nom_de(document, annotation.get(b"Subtype").ok()) {
                Some(b"Screen" | b"Link" | b"Widget") => {
                    for action in actions(document, annotation) {
                        if nom_de(document, action.get(b"S").ok()) != Some(b"Rendition") {
                            continue;
                        }
                        // Où jouer : l'écran que l'action désigne, sinon l'annotation elle-même.
                        let (page_cible, cible) = action
                            .get(b"AN")
                            .ok()
                            .and_then(|an| an.as_reference().ok())
                            .and_then(|id| annotations.get(&id).copied())
                            .unwrap_or((rang, annotation));
                        let Some(rendu) = action
                            .get(b"R")
                            .ok()
                            .and_then(|r| resoudre(document, r).as_dict().ok())
                        else {
                            continue;
                        };
                        let mut liste_extraits = Vec::new();
                        extraits(document, rendu, 0, &mut liste_extraits);
                        for extrait in liste_extraits {
                            let Some(fichier) =
                                extrait.get(b"D").ok().and_then(|d| fichier_de(document, d))
                            else {
                                continue;
                            };
                            let cle = (std::ptr::from_ref(cible) as usize, cle_du_fichier(fichier));
                            if vus.insert(cle) {
                                trouves.push(Trouve {
                                    page: page_cible,
                                    annotation: cible,
                                    fichier,
                                    type_donne: type_donne(document, extrait),
                                });
                            }
                        }
                    }
                }
                Some(b"RichMedia") => {
                    if let Some(fichier) = piece_du_contenu_riche(document, annotation) {
                        trouves.push(Trouve {
                            page: rang,
                            annotation,
                            fichier,
                            type_donne: None,
                        });
                    }
                }
                Some(b"Movie") => {
                    let fichier = annotation
                        .get(b"Movie")
                        .ok()
                        .and_then(|m| resoudre(document, m).as_dict().ok())
                        .and_then(|film| film.get(b"F").ok())
                        .and_then(|f| fichier_de(document, f));
                    if let Some(fichier) = fichier {
                        trouves.push(Trouve {
                            page: rang,
                            annotation,
                            fichier,
                            type_donne: None,
                        });
                    }
                }
                Some(b"Sound") => {
                    if let Ok(Object::Stream(son)) =
                        annotation.get(b"Sound").map(|o| resoudre(document, o))
                    {
                        trouves.push(Trouve {
                            page: rang,
                            annotation,
                            fichier: Fichier::Son(son),
                            type_donne: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }
    trouves
}

/// Ce qui désigne un fichier, pour ne pas le compter deux fois.
fn cle_du_fichier(fichier: Fichier<'_>) -> usize {
    match fichier {
        Fichier::Specification(dictionnaire) => std::ptr::from_ref(dictionnaire) as usize,
        Fichier::Nom(nom) => nom.as_ptr() as usize,
        Fichier::Son(flux) => std::ptr::from_ref(flux) as usize,
    }
}

/// La pièce d'un contenu riche à jouer : celle d'une instance vidéo ou son, sinon la première
/// pièce jointe qui est une vidéo ou un son (un lecteur Flash joue souvent un MP4 joint, que le
/// lecteur joue lui-même) ; une vidéo qu'il sait lire d'abord.
fn piece_du_contenu_riche<'a>(
    document: &'a Document,
    annotation: &'a Dictionary,
) -> Option<Fichier<'a>> {
    let contenu = annotation
        .get(b"RichMediaContent")
        .ok()
        .and_then(|c| resoudre(document, c).as_dict().ok())?;
    let mut candidates: Vec<&Dictionary> = Vec::new();
    if let Ok(Object::Array(configurations)) = contenu
        .get(b"Configurations")
        .map(|o| resoudre(document, o))
    {
        for configuration in configurations {
            let Object::Dictionary(configuration) = resoudre(document, configuration) else {
                continue;
            };
            let Ok(Object::Array(instances)) = configuration
                .get(b"Instances")
                .map(|o| resoudre(document, o))
            else {
                continue;
            };
            for instance in instances {
                if let Some(piece) = resoudre(document, instance)
                    .as_dict()
                    .ok()
                    .and_then(|i| i.get(b"Asset").ok())
                    .and_then(|a| resoudre(document, a).as_dict().ok())
                {
                    candidates.push(piece);
                }
            }
        }
    }
    if let Some(pieces) = contenu
        .get(b"Assets")
        .ok()
        .and_then(|a| resoudre(document, a).as_dict().ok())
    {
        let mut feuilles = Vec::new();
        pieces_jointes::feuilles(document, pieces, &mut feuilles, 0);
        candidates.extend(
            feuilles
                .into_iter()
                .filter_map(|f| resoudre(document, f).as_dict().ok()),
        );
    }
    let type_de =
        |piece: &Dictionary| type_du_nom(&pieces_jointes::nom(document, piece)).map(str::to_string);
    candidates
        .iter()
        .find(|piece| type_de(piece).is_some_and(|t| lisible(&t)))
        .or_else(|| {
            candidates
                .iter()
                .find(|piece| type_de(piece).is_some_and(|t| est_un_media(&t)))
        })
        .map(|piece| Fichier::Specification(piece))
}

/// Le cadre de l'annotation `annotation` de la page `page`, sur la page affichée ; au moins 12
/// points de côté, pour le viser.
fn cadre(document: &Document, page: usize, annotation: &Dictionary) -> Option<[f64; 4]> {
    let id = document.get_pages().into_values().nth(page)?;
    let page = document.get_dictionary(id).ok()?;
    let [x0, y0, x1, y1] = rectangle(document, annotation.get(b"Rect").ok()?)?;
    let cadre = Cadre::de_page(document, page);
    let (_, hauteur) = cadre.taille_vue();
    let [gauche, bas, droite, haut] =
        boite(cadre.vers_vue(), &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    let (largeur, hauteur_cadre) = ((droite - gauche).max(12.0), (haut - bas).max(12.0));
    let (cx, cy) = ((gauche + droite) / 2.0, hauteur - (bas + haut) / 2.0);
    Some([
        cx - largeur / 2.0,
        cy - hauteur_cadre / 2.0,
        largeur,
        hauteur_cadre,
    ])
}

/// Le texte d'un nom de fichier (une chaîne du PDF).
fn texte_du_nom(nom: &[u8]) -> String {
    lopdf::decode_text_string(&Object::String(nom.to_vec(), lopdf::StringFormat::Literal))
        .unwrap_or_else(|_| String::from_utf8_lossy(nom).into_owned())
}

/// Nom, type, taille, source et adresse d'un média trouvé.
fn decrire(
    document: &Document,
    trouve: &Trouve<'_>,
) -> (String, String, Option<u64>, Source, Option<String>) {
    match trouve.fichier {
        Fichier::Son(son) => {
            let taille = son.content.len() as u64;
            (
                "Son".into(),
                "audio/wav".into(),
                Some(taille + 44),
                Source::Lisible,
                None,
            )
        }
        Fichier::Nom(nom) => {
            let nom = texte_du_nom(nom);
            let type_mime = trouve
                .type_donne
                .as_deref()
                .map(type_ramene)
                .or_else(|| type_du_nom(&nom).map(str::to_string))
                .unwrap_or_else(|| "video/mp4".into());
            let adresse = adresse_sure(&nom);
            let source = if adresse.is_some() {
                Source::Internet
            } else {
                Source::Absent
            };
            let nom = nom.rsplit(['/', '\\']).next().unwrap_or(&nom).to_string();
            (nom, type_mime, None, source, adresse)
        }
        Fichier::Specification(specification) => {
            let nom = pieces_jointes::nom(document, specification);
            let type_mime = trouve
                .type_donne
                .as_deref()
                .map(type_ramene)
                .or_else(|| type_du_nom(&nom).map(str::to_string))
                .unwrap_or_else(|| "video/mp4".into());
            if let Some((flux, _)) = pieces_jointes::fichier(document, specification) {
                let taille = pdf_taille(document, flux);
                let source = if lisible(&type_mime) {
                    Source::Lisible
                } else {
                    Source::Format
                };
                return (nom, type_mime, taille, source, None);
            }
            // Sur Internet (`/FS /URL`), ou à côté du PDF.
            let url = nom_de(document, specification.get(b"FS").ok()) == Some(b"URL");
            let adresse = specification
                .get(b"F")
                .ok()
                .and_then(|f| lopdf::decode_text_string(resoudre(document, f)).ok())
                .filter(|_| url)
                .and_then(|adresse| adresse_sure(&adresse));
            let source = if adresse.is_some() {
                Source::Internet
            } else {
                Source::Absent
            };
            (nom, type_mime, None, source, adresse)
        }
    }
}

/// La taille d'un fichier intégré : celle que le PDF donne, sinon celle du flux s'il n'est pas
/// compressé (rien n'est décompressé pour la liste).
fn pdf_taille(document: &Document, flux: &Stream) -> Option<u64> {
    flux.dict
        .get(b"Params")
        .ok()
        .and_then(|p| resoudre(document, p).as_dict().ok())
        .and_then(|p| p.get(b"Size").ok())
        .and_then(|t| resoudre(document, t).as_i64().ok())
        .and_then(|t| u64::try_from(t).ok())
        .or_else(|| (!flux.dict.has(b"Filter")).then_some(flux.content.len() as u64))
}

/// Les vidéos et les sons du PDF, dans l'ordre des pages.
pub fn lister(document: &Document) -> Vec<Media> {
    trouver(document)
        .into_iter()
        .enumerate()
        .filter_map(|(rang, trouve)| {
            let [x, y, largeur, hauteur] = cadre(document, trouve.page, trouve.annotation)?;
            let (nom, type_mime, taille, source, adresse) = decrire(document, &trouve);
            Some(Media {
                rang,
                page: trouve.page,
                x,
                y,
                largeur,
                hauteur,
                sorte: sorte_de(&type_mime),
                nom,
                type_mime,
                taille,
                source,
                adresse,
                dessine: trouve.annotation.has(b"AP"),
            })
        })
        .collect()
}

/// Le contenu du média de rang `rang`, qui doit s'appeler `nom` (sinon le PDF a changé depuis la
/// liste) : le fichier intégré, ou le son en WAV.
pub fn contenu(document: &Document, rang: usize, nom_attendu: &str) -> Result<Vec<u8>, Erreur> {
    let absent = || {
        Erreur::simple(format!(
            "« {nom_attendu} » n'est plus dans ce PDF : il a changé depuis son ouverture."
        ))
    };
    let trouve = trouver(document).into_iter().nth(rang).ok_or_else(absent)?;
    let (nom, ..) = decrire(document, &trouve);
    if nom != nom_attendu {
        return Err(absent());
    }
    let illisible = || {
        Erreur::simple(format!(
            "« {nom_attendu} » n'a pas pu être lu : il est trop grand, ou compressé d'une façon qu'Automat-PDF ne lit pas."
        ))
    };
    match trouve.fichier {
        Fichier::Son(son) => wav(document, son),
        Fichier::Specification(specification) => {
            let (flux, _) = pieces_jointes::fichier(document, specification).ok_or_else(|| {
                Erreur::simple(format!(
                    "« {nom_attendu} » n'est pas dans le PDF : il est sur Internet ou dans un fichier à côté."
                ))
            })?;
            flux.get_plain_content_with_limit(TAILLE_MAX)
                .map_err(|_| illisible())
        }
        Fichier::Nom(_) => Err(Erreur::simple(format!(
            "« {nom_attendu} » n'est pas dans le PDF : il est sur Internet ou dans un fichier à côté."
        ))),
    }
}

/// Un échantillon µ-law (G.711) en 16 bits.
fn mu_law(octet: u8) -> i16 {
    let u = !octet;
    let exposant = (u >> 4) & 0x07;
    let mantisse = i32::from(u & 0x0F);
    let valeur = (((mantisse << 3) + 0x84) << exposant) - 0x84;
    (if u & 0x80 != 0 { -valeur } else { valeur }) as i16
}

/// Un échantillon A-law (G.711) en 16 bits.
fn a_law(octet: u8) -> i16 {
    let a = octet ^ 0x55;
    let exposant = (a >> 4) & 0x07;
    let mantisse = i32::from(a & 0x0F);
    let valeur = if exposant == 0 {
        (mantisse << 4) + 8
    } else {
        ((mantisse << 4) + 0x108) << (exposant - 1)
    };
    (if a & 0x80 != 0 { valeur } else { -valeur }) as i16
}

/// Un son du PDF (`/Sound`) en fichier WAV : ses échantillons (`/B` bits, poids fort d'abord),
/// non signés (`/Raw`), signés (`/Signed`), µ-law ou A-law, à `/R` échantillons par seconde sur
/// `/C` canaux.
fn wav(document: &Document, son: &Stream) -> Result<Vec<u8>, Erreur> {
    let nombre = |cle: &[u8], defaut: f64| {
        son.dict
            .get(cle)
            .ok()
            .map(|o| resoudre(document, o))
            .and_then(|o| {
                o.as_float()
                    .ok()
                    .map(f64::from)
                    .or_else(|| o.as_i64().ok().map(|n| n as f64))
            })
            .unwrap_or(defaut)
    };
    let frequence = nombre(b"R", 0.0).round();
    let canaux = nombre(b"C", 1.0).round();
    let bits = nombre(b"B", 8.0).round();
    let codage = nom_de(document, son.dict.get(b"E").ok()).unwrap_or(b"Raw");
    if !(1000.0..=192_000.0).contains(&frequence) || !(1.0..=2.0).contains(&canaux) {
        return Err(Erreur::simple(
            "Ce son n'a pas pu être lu : sa fréquence ou son nombre de canaux est invalide.",
        ));
    }
    let echantillons = son
        .get_plain_content_with_limit(TAILLE_MAX)
        .map_err(|_| Erreur::simple("Ce son n'a pas pu être lu."))?;
    let (bits_wav, donnees): (u16, Vec<u8>) = match (codage, bits as u16) {
        (b"muLaw", _) => (
            16,
            echantillons
                .iter()
                .flat_map(|&o| mu_law(o).to_le_bytes())
                .collect(),
        ),
        (b"ALaw", _) => (
            16,
            echantillons
                .iter()
                .flat_map(|&o| a_law(o).to_le_bytes())
                .collect(),
        ),
        (b"Signed", 8) => (8, echantillons.iter().map(|&o| o ^ 0x80).collect()),
        (_, 8) => (8, echantillons),
        (b"Signed", 16) => (
            16,
            echantillons
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[fort, faible]| [faible, fort])
                .collect(),
        ),
        (_, 16) => (
            16,
            echantillons
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[fort, faible]| [faible, fort ^ 0x80])
                .collect(),
        ),
        _ => {
            return Err(Erreur::simple(
                "Ce son n'a pas pu être lu : ses échantillons ne sont ni de 8 ni de 16 bits.",
            ));
        }
    };
    let (frequence, canaux) = (frequence as u32, canaux as u16);
    let octets_par_bloc = canaux * bits_wav / 8;
    let taille = u32::try_from(donnees.len())
        .map_err(|_| Erreur::simple("Ce son est trop long pour être lu."))?;
    let mut fichier = Vec::with_capacity(donnees.len() + 44);
    fichier.extend_from_slice(b"RIFF");
    fichier.extend_from_slice(&(36 + taille).to_le_bytes());
    fichier.extend_from_slice(b"WAVEfmt ");
    fichier.extend_from_slice(&16u32.to_le_bytes());
    fichier.extend_from_slice(&1u16.to_le_bytes());
    fichier.extend_from_slice(&canaux.to_le_bytes());
    fichier.extend_from_slice(&frequence.to_le_bytes());
    fichier.extend_from_slice(&(frequence * u32::from(octets_par_bloc)).to_le_bytes());
    fichier.extend_from_slice(&octets_par_bloc.to_le_bytes());
    fichier.extend_from_slice(&bits_wav.to_le_bytes());
    fichier.extend_from_slice(b"data");
    fichier.extend_from_slice(&taille.to_le_bytes());
    fichier.extend_from_slice(&donnees);
    Ok(fichier)
}

#[cfg(test)]
mod tests {
    use lopdf::{Stream, dictionary};

    use super::*;

    /// Une spécification de fichier intégrée : `nom`, et son contenu.
    fn integre(document: &mut Document, nom: &str, contenu: &[u8]) -> ObjectId {
        let flux = document.add_object(Stream::new(
            dictionary! { "Type" => "EmbeddedFile" },
            contenu.to_vec(),
        ));
        document.add_object(dictionary! {
            "Type" => "Filespec", "F" => Object::string_literal(nom),
            "UF" => Object::string_literal(nom), "EF" => dictionary! { "F" => flux },
        })
    }

    /// Une action qui joue `fichier` (une spécification ou un nom) sur l'écran `ecran`.
    fn jouer(fichier: Object, type_mime: Option<&str>, ecran: Option<ObjectId>) -> Dictionary {
        let mut extrait = dictionary! { "Type" => "MediaClip", "S" => "MCD", "D" => fichier };
        if let Some(type_mime) = type_mime {
            extrait.set("CT", Object::string_literal(type_mime));
        }
        let mut action = dictionary! {
            "Type" => "Action", "S" => "Rendition", "OP" => 0,
            "R" => dictionary! { "Type" => "Rendition", "S" => "MR", "C" => extrait },
        };
        if let Some(ecran) = ecran {
            action.set("AN", ecran);
        }
        action
    }

    fn rect(x0: i64, y0: i64, x1: i64, y1: i64) -> Object {
        vec![x0.into(), y0.into(), x1.into(), y1.into()].into()
    }

    /// Deux pages A4. La première : un écran avec son affiche, que jouent son action et celle
    /// d'un lien (film.mp4, une seule fois) ; un son de quatre échantillons signés. La seconde :
    /// un contenu riche (un lecteur Flash et clip.mp4), un film hors du PDF, une vidéo sur
    /// Internet, une vidéo Flash intégrée.
    fn pdf_medias() -> Document {
        let mut document = Document::with_version("1.7");
        let arbre = document.new_object_id();
        let film = integre(&mut document, "film.mp4", b"VIDEO");
        let ecran = document.new_object_id();
        let affiche = document.add_object(Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect(0, 0, 300, 200) },
            b"0 0 0 rg 0 0 300 200 re f".to_vec(),
        ));
        let jouer_film = jouer(film.into(), Some("video/mp4"), Some(ecran));
        document.objects.insert(
            ecran,
            Object::Dictionary(dictionary! {
                "Type" => "Annot", "Subtype" => "Screen", "Rect" => rect(100, 500, 400, 700),
                "AP" => dictionary! { "N" => affiche },
                "A" => jouer_film.clone(),
                "AA" => dictionary! { "PO" => jouer_film.clone() },
            }),
        );
        let lien = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Link", "Rect" => rect(100, 450, 200, 480),
            "A" => jouer_film,
        });
        let echantillons = document.add_object(Stream::new(
            dictionary! { "Type" => "Sound", "R" => 8000, "B" => 8, "C" => 1, "E" => "Signed" },
            vec![0x00, 0x7F, 0x80, 0xFF],
        ));
        let son = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Sound", "Rect" => rect(450, 750, 470, 770),
            "Sound" => echantillons,
        });
        let premiere = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => arbre,
            "Annots" => vec![ecran.into(), lien.into(), son.into()],
        });
        let lecteur = integre(&mut document, "player.swf", b"FWS");
        let clip = integre(&mut document, "clip.mp4", b"CLIP");
        let riche = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "RichMedia", "Rect" => rect(50, 400, 350, 600),
            "RichMediaContent" => dictionary! {
                "Assets" => dictionary! { "Names" => vec![
                    Object::string_literal("player.swf"), lecteur.into(),
                    Object::string_literal("clip.mp4"), clip.into(),
                ] },
                "Configurations" => vec![dictionary! {
                    "Subtype" => "Flash",
                    "Instances" => vec![dictionary! { "Subtype" => "Flash", "Asset" => lecteur }.into()],
                }.into()],
            },
        });
        let ancien = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Movie", "Rect" => rect(50, 300, 150, 380),
            "Movie" => dictionary! { "F" => Object::string_literal("ancien.avi") },
        });
        let internet = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Screen", "Rect" => rect(200, 300, 300, 380),
            "A" => jouer(
                dictionary! {
                    "Type" => "Filespec", "FS" => "URL",
                    "F" => Object::string_literal("https://exemple.com/video.mp4"),
                }.into(),
                None,
                None,
            ),
        });
        let flv = integre(&mut document, "vieux.flv", b"FLV");
        let flash = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Screen", "Rect" => rect(350, 300, 450, 380),
            "A" => jouer(flv.into(), Some("video/x-flv"), None),
        });
        let seconde = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => arbre,
            "Annots" => vec![riche.into(), ancien.into(), internet.into(), flash.into()],
        });
        document.objects.insert(
            arbre,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![premiere.into(), seconde.into()], "Count" => 2,
                "MediaBox" => rect(0, 0, 595, 842),
            }),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        // Chargé comme le lecteur le charge (la taille des pages héritée de l'arbre).
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        crate::pdf::charger(&octets, "medias.pdf").unwrap()
    }

    #[test]
    fn trouve_les_videos_et_les_sons_de_chaque_page() {
        let document = pdf_medias();
        let medias = lister(&document);
        let vus: Vec<(usize, &str, Source)> = medias
            .iter()
            .map(|m| (m.page, m.nom.as_str(), m.source))
            .collect();
        assert_eq!(
            vus,
            [
                (0, "film.mp4", Source::Lisible),
                (0, "Son", Source::Lisible),
                (1, "clip.mp4", Source::Lisible),
                (1, "ancien.avi", Source::Absent),
                (1, "video.mp4", Source::Internet),
                (1, "vieux.flv", Source::Format),
            ]
        );
        // L'écran : son cadre sur la page affichée (comme les liens), son affiche, son type.
        let film = &medias[0];
        assert_eq!(
            (film.rang, film.x, film.y, film.largeur, film.hauteur),
            (0, 100.0, 142.0, 300.0, 200.0)
        );
        assert_eq!(
            (film.sorte, film.type_mime.as_str(), film.taille),
            (SorteMedia::Video, "video/mp4", Some(5))
        );
        assert!(film.dessine);
        // Le son : 4 échantillons et l'en-tête WAV ; son cadre de 20 points.
        let son = &medias[1];
        assert_eq!(
            (son.sorte, son.type_mime.as_str(), son.taille),
            (SorteMedia::Son, "audio/wav", Some(48))
        );
        assert_eq!((son.largeur, son.hauteur, son.dessine), (20.0, 20.0, false));
        // Le film hors du PDF, la vidéo sur Internet et son adresse, la vidéo Flash.
        assert_eq!(medias[3].type_mime, "video/x-msvideo");
        assert_eq!(
            medias[4].adresse.as_deref(),
            Some("https://exemple.com/video.mp4")
        );
        assert_eq!(medias[5].type_mime, "video/x-flv");
    }

    #[test]
    fn rend_le_fichier_integre_ou_le_son_en_wav() {
        let document = pdf_medias();
        assert_eq!(contenu(&document, 0, "film.mp4").unwrap(), b"VIDEO");
        assert_eq!(contenu(&document, 2, "clip.mp4").unwrap(), b"CLIP");
        // La vidéo Flash s'enregistre ; le PDF qui a changé, ou un média hors du PDF, non.
        assert_eq!(contenu(&document, 5, "vieux.flv").unwrap(), b"FLV");
        assert!(
            contenu(&document, 0, "autre.mp4")
                .unwrap_err()
                .message
                .contains("a changé")
        );
        assert!(
            contenu(&document, 4, "video.mp4")
                .unwrap_err()
                .message
                .contains("Internet")
        );
        let wav = contenu(&document, 1, "Son").unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        // PCM, un canal, 8 000 Hz, 8 bits ; les échantillons signés deviennent non signés.
        assert_eq!(u16::from_le_bytes([wav[20], wav[21]]), 1);
        assert_eq!(u16::from_le_bytes([wav[22], wav[23]]), 1);
        assert_eq!(
            u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]),
            8000
        );
        assert_eq!(u16::from_le_bytes([wav[34], wav[35]]), 8);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(&wav[44..], &[0x80, 0xFF, 0x00, 0x7F]);
    }

    #[test]
    fn decode_les_sons_mu_law_a_law_et_16_bits() {
        assert_eq!(mu_law(0xFF), 0);
        assert_eq!(mu_law(0x00), -32124);
        assert_eq!(mu_law(0x80), 32124);
        assert_eq!(a_law(0xD5), 8);
        assert_eq!(a_law(0x55), -8);
        let document = Document::with_version("1.7");
        // 16 bits signés, poids fort d'abord : le WAV les veut poids faible d'abord.
        let son = Stream::new(
            dictionary! { "R" => 22050, "B" => 16, "C" => 2, "E" => "Signed" },
            vec![0x12, 0x34, 0xFF, 0xFE],
        );
        let fichier = wav(&document, &son).unwrap();
        assert_eq!(u16::from_le_bytes([fichier[22], fichier[23]]), 2);
        assert_eq!(
            u32::from_le_bytes([fichier[28], fichier[29], fichier[30], fichier[31]]),
            22050 * 4
        );
        assert_eq!(&fichier[44..], &[0x34, 0x12, 0xFE, 0xFF]);
        // Une fréquence absente : pas de son.
        let muet = Stream::new(dictionary! { "B" => 8 }, vec![1, 2]);
        assert!(wav(&document, &muet).is_err());
    }

    #[test]
    fn ramene_les_types_a_ceux_que_le_lecteur_joue() {
        assert_eq!(type_du_nom("Présentation.MOV"), Some("video/mp4"));
        assert_eq!(type_du_nom("son.m4a"), Some("audio/mp4"));
        assert_eq!(type_du_nom("sans-extension"), None);
        assert_eq!(type_ramene(" Video/QuickTime "), "video/mp4");
        assert_eq!(type_ramene("audio/x-wav"), "audio/wav");
        assert!(lisible("video/webm") && !lisible("video/x-flv") && !lisible("video/ogg"));
    }
}
