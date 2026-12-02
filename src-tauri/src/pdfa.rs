//! Enregistrer en PDF/A, le PDF de l'archivage (ISO 19005) : niveau 2b, ou 3b quand les pièces
//! jointes sont gardées. Le PDF est réécrit pour s'y conformer :
//! - des métadonnées XMP, accordées aux informations du document ;
//! - un profil de couleur pour tout le document (sRGB, ou celui que le PDF déclare déjà), et un
//!   profil pour les couleurs qu'il ne couvre pas (CMJN, ou rouge-vert-bleu) ;
//! - les polices incorporées : les polices standard (Helvetica, Times, Courier, et Arial, Times New
//!   Roman, Courier New, qui en ont les mesures) le sont depuis celles du rendu (Foxit) ; une page
//!   dont une police ne peut pas l'être est remplacée par son image, avec son texte gardé invisible
//!   par-dessus (il se cherche et se copie encore) ;
//! - rien de ce que le PDF/A interdit : chiffrement, scripts et actions (lancer un programme, jouer
//!   un son…), sons, vidéos, objets 3D, pièces jointes (sauf en PDF/A-3), commentaires sans
//!   apparence, fonctions de transfert…
//!
//! veraPDF, le validateur de référence, vérifie le résultat dans les essais.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use hayro_font::StandardFont;
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::annotations::texte_pdf;
use crate::erreur::Erreur;
use crate::geometrie::{Cadre, resoudre};
use crate::{caviardage, codages, formulaires, icc, informations_cachees, ocr, pdf, rendu};
use crate::{signatures, texte};

/// Résolution des pages remplacées par leur image.
const PPP_IMAGE: u32 = 300;
/// Logiciel qui a écrit le PDF/A (« Produit par »).
const PRODUCTEUR: &str = concat!("Automat-PDF ", env!("CARGO_PKG_VERSION"));
/// Indicateurs des annotations (ISO 32000-1, 12.5.3).
const INVISIBLE: i64 = 1;
const CACHEE: i64 = 2;
const IMPRIMEE: i64 = 4;
const JAMAIS_VUE: i64 = 32;
const VUE_INVERSEE: i64 = 256;
/// Annotations définies par ISO 32000-1 ; les autres (et les sons, vidéos, objets 3D) sont
/// interdites en PDF/A-2 et 3.
const ANNOTATIONS_PERMISES: [&[u8]; 22] = [
    b"Text",
    b"Link",
    b"FreeText",
    b"Line",
    b"Square",
    b"Circle",
    b"Polygon",
    b"PolyLine",
    b"Highlight",
    b"Underline",
    b"Squiggly",
    b"StrikeOut",
    b"Stamp",
    b"Caret",
    b"Ink",
    b"Popup",
    b"FileAttachment",
    b"Widget",
    b"PrinterMark",
    b"TrapNet",
    b"Watermark",
    b"Redact",
];
/// Actions permises : aller à une page, ouvrir un autre PDF ou un site, suivre un article,
/// envoyer un formulaire ; les actions nommées seulement pour changer de page.
const ACTIONS_PERMISES: [&[u8]; 5] = [b"GoTo", b"GoToR", b"Thread", b"URI", b"SubmitForm"];
const NOMMEES_PERMISES: [&[u8]; 4] = [b"NextPage", b"PrevPage", b"FirstPage", b"LastPage"];
/// Boîtes d'une page, de 3 à 14 400 unités de côté en PDF/A.
const BOITES: [&[u8]; 5] = [b"MediaBox", b"CropBox", b"BleedBox", b"TrimBox", b"ArtBox"];
const COTE_PAGE: (f64, f64) = (3.0, 14_400.0);
/// Côté donné à une boîte trop petite : un peu plus de 3, qui le reste une fois écrit en nombre à
/// virgule simple précision.
const COTE_MIN_CORRIGE: f64 = 3.01;
/// Écart toléré entre la largeur d'un caractère dans le PDF et dans la police standard qui le
/// remplace, en millièmes de la taille : au-delà, le texte se décalerait.
const ECART_LARGEUR: f64 = 10.0;

/// Ce que l'utilisateur choisit.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsPdfa {
    /// Garder les pièces jointes : le PDF devient PDF/A-3b, le PDF/A-2b ne les acceptant pas.
    pub garder_pieces_jointes: bool,
}

/// Ce que la conversion change, dit avant (examen) et après.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Examen {
    /// « PDF/A-2b », ou « PDF/A-3b » quand des pièces jointes sont gardées.
    pub norme: String,
    /// Ce que le PDF déclare déjà être (« PDF/A-1b »…), d'après ses métadonnées.
    pub declare: Option<String>,
    /// Polices standard incorporées (nommées comme dans le PDF).
    pub polices_incorporees: Vec<String>,
    /// Polices qui ne peuvent pas l'être : leurs pages passent en image.
    pub polices_absentes: Vec<String>,
    /// Pages (à partir de 1) remplacées par leur image.
    pub pages_en_image: Vec<usize>,
    pub pieces_jointes: Vec<String>,
    /// Les pièces jointes sont gardées (PDF/A-3b) plutôt que retirées.
    pub pieces_jointes_gardees: bool,
    /// Scripts et actions que le PDF/A n'accepte pas (lancer un programme, un son…), retirés.
    pub actions_retirees: usize,
    /// Sons, vidéos, objets 3D, commentaires sans apparence : retirés.
    pub annotations_retirees: usize,
    /// Signé numériquement : la copie ne porte plus de signature valable.
    pub signe: bool,
    /// Restrictions (impression, copie…) retirées : un PDF/A n'est pas chiffré.
    pub restrictions_retirees: bool,
    /// Des couleurs CMJN, décrites par un profil.
    pub couleurs_cmjn: bool,
}

/// Ce que la conversion changerait, sans rien enregistrer (les pages à passer en image sont
/// seulement repérées).
pub fn examiner(octets: Arc<Vec<u8>>, nom: &str, options: OptionsPdfa) -> Result<Examen, Erreur> {
    transformer(octets, nom, options, false).map(|(_, examen)| examen)
}

/// Le PDF/A, et ce qui a changé.
pub fn convertir(
    octets: Arc<Vec<u8>>,
    nom: &str,
    options: OptionsPdfa,
) -> Result<(Vec<u8>, Examen), Erreur> {
    let (document, examen) = transformer(octets, nom, options, true)?;
    Ok((ecrire(document)?, examen))
}

fn transformer(
    octets: Arc<Vec<u8>>,
    nom: &str,
    options: OptionsPdfa,
    complet: bool,
) -> Result<(Document, Examen), Erreur> {
    let mut document = pdf::charger(&octets, nom)?;
    let pieces = informations_cachees::pieces_jointes(&document);
    let partie = if options.garder_pieces_jointes && !pieces.is_empty() {
        3
    } else {
        2
    };
    let mut examen = Examen {
        norme: format!("PDF/A-{partie}b"),
        declare: declaration(&document),
        pieces_jointes: pieces.into_iter().map(|piece| piece.nom).collect(),
        pieces_jointes_gardees: partie == 3,
        signe: signatures::a_des_signatures(&document, &octets),
        restrictions_retirees: document.was_encrypted(),
        ..Examen::default()
    };
    dechiffrer(&mut document);
    polices_en_references(&mut document);
    if partie == 2 {
        informations_cachees::retirer_pieces_jointes(&mut document);
    } else {
        associer_pieces_jointes(&mut document);
    }
    if examen.signe {
        retirer_signatures(&mut document);
    }
    examen.actions_retirees = nettoyer_actions(&mut document, partie);
    nettoyer_catalogue(&mut document);
    completer_formulaire(&mut document);
    examen.annotations_retirees = nettoyer_annotations(&mut document, partie);
    nettoyer_objets(&mut document);
    images_en_ligne(&mut document);
    calques(&mut document);
    cadres_des_pages(&mut document);

    let releve = relever(&document);
    let mut programmes = Programmes::default();
    let (incorporables, absentes) = classer_polices(&document, &releve, &mut programmes);
    let mut pages: BTreeSet<usize> = BTreeSet::new();
    for id in &absentes {
        if let Some(usage) = releve.polices.get(id) {
            pages.extend(usage.pages.iter().copied());
        }
    }
    examen.polices_absentes = noms_de_polices(
        &document,
        absentes.iter().filter(|id| {
            releve
                .polices
                .get(*id)
                .is_some_and(|usage| !usage.pages.is_empty())
        }),
    );
    examen.pages_en_image = pages.iter().map(|page| page + 1).collect();
    examen.polices_incorporees = noms_de_polices(&document, incorporables.keys());
    if complet {
        pages_en_image(&mut document, &octets, nom, &pages)?;
    }
    incorporer(&mut document, &incorporables, &mut programmes);
    corriger_polices_incorporees(&mut document);

    examen.couleurs_cmjn = couleurs(&mut document, &releve);
    unifier_separations(&mut document);
    metadonnees(&mut document, partie, &octets);
    Ok((document, examen))
}

/// Le PDF/A écrit : les objets inutiles retirés, les flux compressés (sauf les métadonnées).
fn ecrire(mut document: Document) -> Result<Vec<u8>, Erreur> {
    document.prune_objects();
    document.compress();
    let mut octets = Vec::new();
    document
        .save_to(&mut octets)
        .map_err(|erreur| Erreur::simple(format!("Le PDF/A n'a pas pu être écrit : {erreur}")))?;
    Ok(octets)
}

// ------------------------------------------------------------------------------- Outils

/// Chaque dictionnaire de `objet` (ceux des flux compris), pour le modifier.
fn chaque_dictionnaire(objet: &mut Object, action: &mut impl FnMut(&mut Dictionary)) {
    match objet {
        Object::Dictionary(dictionnaire) => {
            action(dictionnaire);
            for (_, valeur) in dictionnaire.iter_mut() {
                chaque_dictionnaire(valeur, action);
            }
        }
        Object::Stream(flux) => {
            action(&mut flux.dict);
            for (_, valeur) in flux.dict.iter_mut() {
                chaque_dictionnaire(valeur, action);
            }
        }
        Object::Array(liste) => {
            for valeur in liste.iter_mut() {
                chaque_dictionnaire(valeur, action);
            }
        }
        _ => {}
    }
}

/// La même chose, pour tout le document.
fn chaque_dictionnaire_du_document(
    document: &mut Document,
    mut action: impl FnMut(&mut Dictionary),
) {
    for objet in document.objects.values_mut() {
        chaque_dictionnaire(objet, &mut action);
    }
}

fn nom<'a>(document: &'a Document, dictionnaire: &'a Dictionary, cle: &[u8]) -> Option<&'a [u8]> {
    dictionnaire
        .get(cle)
        .ok()
        .and_then(|o| resoudre(document, o).as_name().ok())
}

fn nombre(document: &Document, objet: &Object) -> Option<f64> {
    match resoudre(document, objet) {
        Object::Integer(n) => Some(*n as f64),
        Object::Real(r) => Some(f64::from(*r)),
        _ => None,
    }
}

fn nombres(valeurs: impl IntoIterator<Item = f64>) -> Object {
    Object::Array(
        valeurs
            .into_iter()
            .map(|v| {
                if v.fract() == 0.0 && v.abs() < 1e9 {
                    Object::Integer(v as i64)
                } else {
                    Object::Real(v as f32)
                }
            })
            .collect(),
    )
}

fn texte_de(document: &Document, dictionnaire: &Dictionary, cle: &[u8]) -> Option<String> {
    let objet = resoudre(document, dictionnaire.get(cle).ok()?);
    let texte: String = lopdf::decode_text_string(objet)
        .ok()?
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n'))
        .collect();
    let texte = texte.trim().to_string();
    (!texte.is_empty()).then_some(texte)
}

/// Le dictionnaire d'un objet (direct ou par référence), à modifier : celui du document quand
/// c'est une référence.
fn dictionnaire_mut<'a>(
    document: &'a mut Document,
    objet: &'a mut Object,
) -> Option<&'a mut Dictionary> {
    match objet {
        Object::Reference(id) => document.get_dictionary_mut(*id).ok(),
        Object::Dictionary(dictionnaire) => Some(dictionnaire),
        _ => None,
    }
}

// ------------------------------------------------------------------------------- Nettoyage

/// Ce que le PDF déclare déjà être, d'après ses métadonnées XMP (`pdfaid:part`, `conformance`).
pub(crate) fn declaration(document: &Document) -> Option<String> {
    let catalogue = document.catalog().ok()?;
    let flux = resoudre(document, catalogue.get(b"Metadata").ok()?)
        .as_stream()
        .ok()?;
    let xmp = String::from_utf8_lossy(
        &flux
            .decompressed_content()
            .unwrap_or_else(|_| flux.content.clone()),
    )
    .into_owned();
    let valeur = |propriete: &str| -> Option<String> {
        let attribut = format!("pdfaid:{propriete}=");
        if let Some(debut) = xmp.find(&attribut) {
            let reste = &xmp[debut + attribut.len()..];
            let guillemet = reste.chars().next()?;
            let fin = reste[1..].find(guillemet)?;
            return Some(reste[1..=fin].trim().to_string());
        }
        let balise = format!("<pdfaid:{propriete}>");
        let debut = xmp.find(&balise)? + balise.len();
        let fin = xmp[debut..].find('<')?;
        Some(xmp[debut..debut + fin].trim().to_string())
    };
    let partie =
        valeur("part").filter(|p| p.len() == 1 && p.chars().all(|c| c.is_ascii_digit()))?;
    let niveau = valeur("conformance").unwrap_or_default().to_lowercase();
    Some(format!("PDF/A-{partie}{niveau}"))
}

/// Un PDF/A n'est pas chiffré : le PDF, déchiffré en mémoire à son ouverture, est écrit en clair.
fn dechiffrer(document: &mut Document) {
    if let Ok(id) = document
        .trailer
        .get(b"Encrypt")
        .and_then(Object::as_reference)
    {
        document.objects.remove(&id);
    }
    document.trailer.remove(b"Encrypt");
    document.encryption_state = None;
}

/// Les polices écrites directement dans les ressources deviennent des objets à part : chacune a
/// ainsi un numéro, qui sert à suivre son usage.
fn polices_en_references(document: &mut Document) {
    let mut prochain = document.max_id;
    let mut nouvelles: Vec<(ObjectId, Object)> = Vec::new();
    let mut dictionnaires_de_polices: Vec<ObjectId> = Vec::new();
    let mut sortir = |polices: &mut Dictionary, nouvelles: &mut Vec<(ObjectId, Object)>| {
        for (_, valeur) in polices.iter_mut() {
            if let Object::Dictionary(police) = valeur {
                prochain += 1;
                nouvelles.push(((prochain, 0), Object::Dictionary(std::mem::take(police))));
                *valeur = Object::Reference((prochain, 0));
            }
        }
    };
    for objet in document.objects.values_mut() {
        chaque_dictionnaire(
            objet,
            &mut |dictionnaire: &mut Dictionary| match dictionnaire.get_mut(b"Font") {
                Ok(Object::Dictionary(polices)) => sortir(polices, &mut nouvelles),
                Ok(Object::Reference(id)) => dictionnaires_de_polices.push(*id),
                _ => {}
            },
        );
    }
    for id in dictionnaires_de_polices {
        if let Some(Object::Dictionary(polices)) = document.objects.get_mut(&id) {
            sortir(polices, &mut nouvelles);
        }
    }
    document.max_id = prochain;
    document.objects.extend(nouvelles);
}

/// PDF/A-3 : chaque pièce jointe est déclarée comme fichier associé du document, avec son type,
/// sa date et sa relation au document (« non précisée » quand le PDF ne la dit pas).
fn associer_pieces_jointes(document: &mut Document) {
    sortir_dictionnaires(document, |dictionnaire| dictionnaire.has(b"EF"));
    let mut specifications: Vec<ObjectId> = Vec::new();
    for (id, objet) in &document.objects {
        if let Ok(dictionnaire) = objet.as_dict()
            && dictionnaire.has(b"EF")
        {
            specifications.push(*id);
        }
    }
    let maintenant = Date::maintenant().pdf();
    for &id in &specifications {
        let Some(specification) = document.get_dictionary(id).ok().cloned() else {
            continue;
        };
        let nom = texte_de(document, &specification, b"UF")
            .or_else(|| texte_de(document, &specification, b"F"))
            .unwrap_or_else(|| "piece-jointe".to_string());
        let flux: Vec<ObjectId> = pdf::dictionnaire(document, &specification, b"EF")
            .map(|fichiers| {
                fichiers
                    .iter()
                    .filter_map(|(_, o)| o.as_reference().ok())
                    .collect()
            })
            .unwrap_or_default();
        for flux in flux {
            if let Ok(Object::Stream(fichier)) = document.get_object_mut(flux) {
                fichier.dict.set("Type", "EmbeddedFile");
                if !fichier.dict.has(b"Subtype") {
                    fichier
                        .dict
                        .set("Subtype", Object::Name(type_mime(&nom).as_bytes().to_vec()));
                }
                let mut parametres = match fichier.dict.get(b"Params") {
                    Ok(Object::Dictionary(p)) => p.clone(),
                    _ => Dictionary::new(),
                };
                if !parametres.has(b"ModDate") {
                    parametres.set("ModDate", Object::string_literal(maintenant.clone()));
                }
                fichier.dict.set("Params", parametres);
            }
        }
        if let Ok(specification) = document.get_dictionary_mut(id) {
            specification.set("Type", "Filespec");
            specification.set("F", texte_pdf(&nom));
            specification.set("UF", texte_pdf(&nom));
            if !specification.has(b"AFRelationship") {
                specification.set("AFRelationship", "Unspecified");
            }
        }
    }
    if let Ok(catalogue) = document.catalog_mut() {
        catalogue.set(
            "AF",
            specifications
                .into_iter()
                .map(Object::Reference)
                .collect::<Vec<_>>(),
        );
    }
}

/// Les dictionnaires écrits directement dans d'autres objets et qui répondent au critère deviennent
/// des objets à part (référencés à leur place).
fn sortir_dictionnaires(document: &mut Document, critere: impl Fn(&Dictionary) -> bool) {
    fn visiter(
        objet: &mut Object,
        critere: &impl Fn(&Dictionary) -> bool,
        prochain: &mut u32,
        nouveaux: &mut Vec<(ObjectId, Object)>,
    ) {
        let enfants: Vec<&mut Object> = match objet {
            Object::Dictionary(dictionnaire) => dictionnaire.iter_mut().map(|(_, o)| o).collect(),
            Object::Stream(flux) => flux.dict.iter_mut().map(|(_, o)| o).collect(),
            Object::Array(liste) => liste.iter_mut().collect(),
            _ => return,
        };
        for enfant in enfants {
            visiter(enfant, critere, prochain, nouveaux);
            if let Object::Dictionary(dictionnaire) = enfant
                && critere(dictionnaire)
            {
                *prochain += 1;
                let sorti = std::mem::replace(enfant, Object::Reference((*prochain, 0)));
                nouveaux.push(((*prochain, 0), sorti));
            }
        }
    }
    let mut prochain = document.max_id;
    let mut nouveaux = Vec::new();
    for objet in document.objects.values_mut() {
        visiter(objet, &critere, &mut prochain, &mut nouveaux);
    }
    document.max_id = prochain;
    document.objects.extend(nouveaux);
}

/// Type MIME d'une pièce jointe, d'après son extension.
fn type_mime(nom: &str) -> &'static str {
    let extension = nom
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pdf" => "application/pdf",
        "xml" => "text/xml",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
}

/// Une signature numérique ne vaut plus pour le PDF réécrit : sa valeur est retirée, son champ
/// et son apparence restent.
fn retirer_signatures(document: &mut Document) {
    chaque_dictionnaire_du_document(document, |dictionnaire| {
        if dictionnaire.get(b"FT").and_then(Object::as_name).ok() == Some(b"Sig") {
            dictionnaire.remove(b"V");
            dictionnaire.remove(b"Lock");
        }
    });
    let formulaire = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|f| f.as_reference().ok());
    if let Ok(catalogue) = document.catalog_mut() {
        catalogue.remove(b"Perms");
        catalogue.remove(b"DSS");
        if let Ok(Object::Dictionary(formulaire)) = catalogue.get_mut(b"AcroForm") {
            formulaire.remove(b"SigFlags");
        }
    }
    if let Some(id) = formulaire
        && let Ok(formulaire) = document.get_dictionary_mut(id)
    {
        formulaire.remove(b"SigFlags");
    }
}

/// L'action est-elle permise en PDF/A ? `GoToE` (aller dans un PDF joint) l'est en PDF/A-3.
fn action_permise(document: &Document, action: &Dictionary, partie: u8) -> bool {
    match nom(document, action, b"S") {
        Some(b"Named") => {
            nom(document, action, b"N").is_some_and(|n| NOMMEES_PERMISES.contains(&n))
        }
        Some(b"GoToE") => partie == 3,
        Some(sorte) => ACTIONS_PERMISES.contains(&sorte),
        None => false,
    }
}

/// Les clés qui mènent à une action : l'action d'un lien, d'un signet ou d'un bouton, celle de
/// l'ouverture du document, la suite d'une action.
const CLES_ACTION: [&[u8]; 3] = [b"A", b"OpenAction", b"Next"];

/// Retire les actions que le PDF/A n'accepte pas (le lien ou le bouton reste, sans action), les
/// actions automatiques (`/AA`) et les scripts du document. Renvoie le nombre d'actions retirées.
fn nettoyer_actions(document: &mut Document, partie: u8) -> usize {
    let mut retirees = 0;
    // Les actions écrites à part, désignées par une clé d'action : celles qui sont interdites. (Les
    // attributs d'un élément de structure, sous `/A` aussi, n'ont pas de `/S`.)
    let mut designees: HashSet<ObjectId> = HashSet::new();
    for objet in document.objects.values() {
        let dictionnaire = match objet {
            Object::Dictionary(d) => d,
            Object::Stream(flux) => &flux.dict,
            _ => continue,
        };
        for cle in CLES_ACTION {
            match dictionnaire.get(cle) {
                Ok(Object::Reference(id)) => {
                    designees.insert(*id);
                }
                Ok(Object::Array(suite)) if cle == b"Next" => {
                    designees.extend(suite.iter().filter_map(|a| a.as_reference().ok()));
                }
                _ => {}
            }
        }
    }
    let interdites: HashSet<ObjectId> = designees
        .into_iter()
        .filter(|id| {
            document
                .get_dictionary(*id)
                .is_ok_and(|action| action.has(b"S") && !action_permise(document, action, partie))
        })
        .collect();
    let scripts = informations_cachees::arbre(document, b"JavaScript").len();
    if scripts > 0 {
        retirees += scripts;
        informations_cachees::retirer_du_catalogue_noms(document, b"JavaScript");
    }
    informations_cachees::retirer_du_catalogue_noms(document, b"AlternatePresentations");
    let permis = |objet: &Object| -> bool {
        match objet {
            Object::Reference(id) => !interdites.contains(id),
            Object::Dictionary(action) if action.has(b"S") => {
                match action.get(b"S").and_then(Object::as_name).ok() {
                    Some(b"Named") => action
                        .get(b"N")
                        .and_then(Object::as_name)
                        .is_ok_and(|n| NOMMEES_PERMISES.contains(&n)),
                    Some(b"GoToE") => partie == 3,
                    Some(sorte) => ACTIONS_PERMISES.contains(&sorte),
                    None => false,
                }
            }
            // Une destination (tableau), des attributs de structure : pas une action.
            _ => true,
        }
    };
    chaque_dictionnaire_du_document(document, |dictionnaire| {
        match dictionnaire.remove(b"AA") {
            Some(Object::Dictionary(automatiques)) => retirees += automatiques.len().max(1),
            Some(_) => retirees += 1,
            None => {}
        }
        for cle in [b"A".as_slice(), b"OpenAction"] {
            if let Ok(action) = dictionnaire.get(cle)
                && !permis(action)
            {
                dictionnaire.remove(cle);
                retirees += 1;
            }
        }
        // La suite d'une action (`/Next`) : seulement ses actions permises.
        match dictionnaire.get_mut(b"Next") {
            Ok(Object::Array(suite)) => {
                let avant = suite.len();
                suite.retain(|action| permis(action));
                retirees += avant - suite.len();
            }
            Ok(action) => {
                if !permis(action) {
                    dictionnaire.remove(b"Next");
                    retirees += 1;
                }
            }
            Err(_) => {}
        }
    });
    retirees
}

/// Ce que le catalogue ne doit pas porter en PDF/A, et le formulaire XFA.
fn nettoyer_catalogue(document: &mut Document) {
    let formulaire = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|f| f.as_reference().ok());
    if let Ok(catalogue) = document.catalog_mut() {
        for cle in [
            b"Requirements".as_slice(),
            b"NeedsRendering",
            b"Perms",
            b"Version",
            b"Collection",
        ] {
            catalogue.remove(cle);
        }
        if let Ok(Object::Dictionary(formulaire)) = catalogue.get_mut(b"AcroForm") {
            formulaire.remove(b"XFA");
        }
    }
    if let Some(id) = formulaire
        && let Ok(formulaire) = document.get_dictionary_mut(id)
    {
        formulaire.remove(b"XFA");
    }
}

/// Le dictionnaire du formulaire (AcroForm), à modifier.
fn formulaire_mut(document: &mut Document) -> Option<&mut Dictionary> {
    let reference = document
        .catalog()
        .ok()?
        .get(b"AcroForm")
        .ok()
        .and_then(|f| f.as_reference().ok());
    match reference {
        Some(id) => document.get_dictionary_mut(id).ok(),
        None => document
            .catalog_mut()
            .ok()?
            .get_mut(b"AcroForm")
            .ok()?
            .as_dict_mut()
            .ok(),
    }
}

/// Les champs reçoivent l'apparence que le formulaire laissait dessiner au lecteur
/// (`/NeedAppearances`, interdit en PDF/A).
fn completer_formulaire(document: &mut Document) {
    let a_completer = document.catalog().ok().is_some_and(|c| c.has(b"AcroForm"));
    if !a_completer {
        return;
    }
    formulaires::completer_apparences(document);
    if let Some(formulaire) = formulaire_mut(document) {
        formulaire.remove(b"NeedAppearances");
    }
}

/// Une apparence vide (rien à dessiner) de la taille de l'annotation.
fn apparence_vide(document: &mut Document, rectangle: [f64; 4]) -> ObjectId {
    let (largeur, hauteur) = (
        (rectangle[2] - rectangle[0]).abs(),
        (rectangle[3] - rectangle[1]).abs(),
    );
    document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => nombres([0.0, 0.0, largeur, hauteur]),
        },
        Vec::new(),
    ))
}

/// Les annotations de chaque page, mises aux règles du PDF/A : imprimées et visibles, une seule
/// apparence (« normale ») ; les interdites, les cachées et celles sans apparence qu'on ne sait pas
/// dessiner sont retirées (avec leur bulle). Renvoie le nombre d'annotations visibles retirées.
fn nettoyer_annotations(document: &mut Document, partie: u8) -> usize {
    let mut retirees = 0;
    for page in document.get_pages().into_values() {
        let Some(liste) = document
            .get_dictionary(page)
            .ok()
            .and_then(|p| p.get(b"Annots").ok())
            .and_then(|a| resoudre(document, a).as_array().ok())
            .cloned()
        else {
            continue;
        };
        let mut gardees = Vec::new();
        let mut parties: HashSet<ObjectId> = HashSet::new();
        for mut entree in liste {
            let Some(annotation) = resoudre(document, &entree).as_dict().ok().cloned() else {
                continue;
            };
            let sorte = nom(document, &annotation, b"Subtype")
                .unwrap_or(b"")
                .to_vec();
            let indicateurs = annotation
                .get(b"F")
                .ok()
                .and_then(|f| resoudre(document, f).as_i64().ok())
                .unwrap_or(0);
            let rectangle = annotation
                .get(b"Rect")
                .ok()
                .and_then(|r| crate::geometrie::rectangle(document, r))
                .unwrap_or([0.0; 4]);
            let widget = sorte == b"Widget";
            let cachee = indicateurs & (INVISIBLE | CACHEE | JAMAIS_VUE) != 0;
            let interdite = !ANNOTATIONS_PERMISES.contains(&sorte.as_slice())
                || (sorte == b"FileAttachment" && partie == 2);
            if interdite || (cachee && !widget) {
                if !cachee {
                    retirees += 1;
                }
                if let Object::Reference(id) = entree {
                    parties.insert(id);
                }
                continue;
            }
            let vide = rectangle[0] == rectangle[2] && rectangle[1] == rectangle[3];
            let sans_apparence_permise = sorte == b"Link" || sorte == b"Popup" || vide;
            // Apparence normale à garder, ou à dessiner.
            let normale = apparence_normale(document, &annotation);
            let normale = match normale {
                Some(normale) => Some(normale),
                None if sans_apparence_permise => None,
                None if widget => Some(Object::Reference(apparence_vide(document, rectangle))),
                None => match dessiner_apparence(document, &annotation, &sorte, rectangle) {
                    Some(id) => Some(Object::Reference(id)),
                    None => {
                        retirees += 1;
                        if let Object::Reference(id) = entree {
                            parties.insert(id);
                        }
                        continue;
                    }
                },
            };
            let normale = if cachee {
                // Un champ caché le reste : il ne dessine plus rien.
                Some(Object::Reference(apparence_vide(document, rectangle)))
            } else {
                normale
            };
            if let Some(annotation) = dictionnaire_mut(document, &mut entree) {
                let indicateurs =
                    (indicateurs | IMPRIMEE) & !(INVISIBLE | CACHEE | JAMAIS_VUE | VUE_INVERSEE);
                if sorte != b"Popup" || annotation.has(b"F") {
                    annotation.set("F", indicateurs);
                }
                annotation.remove(b"AA");
                match normale {
                    Some(normale) => {
                        annotation.set("AP", dictionary! { "N" => normale });
                    }
                    None => {
                        annotation.remove(b"AP");
                    }
                }
            }
            gardees.push(entree);
        }
        // Les bulles (« Popup ») des annotations retirées partent avec elles.
        let gardees: Vec<Object> = gardees
            .into_iter()
            .filter(|entree| {
                let Ok(annotation) = resoudre(document, entree).as_dict() else {
                    return true;
                };
                !(nom(document, annotation, b"Subtype") == Some(b"Popup")
                    && annotation
                        .get(b"Parent")
                        .and_then(Object::as_reference)
                        .is_ok_and(|parent| parties.contains(&parent)))
            })
            .collect();
        if let Ok(page) = document.get_dictionary_mut(page) {
            if gardees.is_empty() {
                page.remove(b"Annots");
            } else {
                page.set("Annots", gardees);
            }
        }
    }
    retirees
}

/// L'apparence normale d'une annotation, telle que le PDF/A la veut : un flux, ou pour une case à
/// cocher et un bouton radio, le dictionnaire de ses états.
fn apparence_normale(document: &Document, annotation: &Dictionary) -> Option<Object> {
    let apparences = annotation
        .get(b"AP")
        .ok()
        .and_then(|a| resoudre(document, a).as_dict().ok())?;
    let normale = apparences.get(b"N").ok()?;
    match resoudre(document, normale) {
        Object::Stream(_) => Some(normale.clone()),
        Object::Dictionary(etats) => {
            if bouton(document, annotation) {
                return Some(normale.clone());
            }
            // Plusieurs états pour autre chose qu'un bouton : celui qui s'affiche.
            let etat = nom(document, annotation, b"AS").map(<[u8]>::to_vec);
            etat.and_then(|etat| etats.get(&etat).ok().cloned())
                .or_else(|| etats.iter().next().map(|(_, o)| o.clone()))
                .filter(|o| resoudre(document, o).as_stream().is_ok())
        }
        _ => None,
    }
}

/// Le champ de cette annotation est-il un bouton (case à cocher, bouton radio, bouton) ?
fn bouton(document: &Document, annotation: &Dictionary) -> bool {
    let mut noeud = Some(annotation);
    for _ in 0..32 {
        let Some(courant) = noeud else {
            return false;
        };
        if let Some(sorte) = nom(document, courant, b"FT") {
            return sorte == b"Btn";
        }
        noeud = courant
            .get(b"Parent")
            .ok()
            .and_then(|p| resoudre(document, p).as_dict().ok());
    }
    false
}

/// Couleur d'une annotation (`/C`, `/IC`) en opérateur PDF, en gris ou en rouge-vert-bleu (le CMJN
/// est converti comme le font les lecteurs).
fn couleur(
    document: &Document,
    annotation: &Dictionary,
    cle: &[u8],
    trait_: bool,
) -> Option<String> {
    let valeurs: Vec<f64> = annotation
        .get(cle)
        .ok()
        .and_then(|c| resoudre(document, c).as_array().ok())?
        .iter()
        .filter_map(|v| nombre(document, v))
        .collect();
    let (gris, rvb) = if trait_ { ("G", "RG") } else { ("g", "rg") };
    match valeurs.as_slice() {
        [g] => Some(format!("{g:.3} {gris}")),
        [r, v, b] => Some(format!("{r:.3} {v:.3} {b:.3} {rvb}")),
        [c, m, j, n] => {
            let [r, v, b] = [c, m, j].map(|x| (1.0 - x) * (1.0 - n));
            Some(format!("{r:.3} {v:.3} {b:.3} {rvb}"))
        }
        _ => None,
    }
}

/// Épaisseur du trait d'une annotation (`/BS /W`, ou `/Border`), 1 d'office.
fn epaisseur(document: &Document, annotation: &Dictionary) -> f64 {
    annotation
        .get(b"BS")
        .ok()
        .and_then(|b| resoudre(document, b).as_dict().ok())
        .and_then(|b| b.get(b"W").ok())
        .and_then(|w| nombre(document, w))
        .or_else(|| {
            annotation
                .get(b"Border")
                .ok()
                .and_then(|b| resoudre(document, b).as_array().ok())
                .and_then(|b| b.get(2))
                .and_then(|w| nombre(document, w))
        })
        .unwrap_or(1.0)
        .clamp(0.0, 100.0)
}

fn points(document: &Document, annotation: &Dictionary, cle: &[u8]) -> Vec<f64> {
    annotation
        .get(cle)
        .ok()
        .and_then(|p| resoudre(document, p).as_array().ok())
        .map(|p| p.iter().filter_map(|v| nombre(document, v)).collect())
        .unwrap_or_default()
}

/// Une apparence simple pour une annotation qui n'en a pas : la note (icône), le surlignage, le
/// soulignement, le texte barré, les formes et les traits. `None` pour les autres.
fn dessiner_apparence(
    document: &mut Document,
    annotation: &Dictionary,
    sorte: &[u8],
    [x0, y0, x1, y1]: [f64; 4],
) -> Option<ObjectId> {
    let (gauche, bas, droite, haut) = (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
    let trait_ = couleur(document, annotation, b"C", true).unwrap_or_else(|| "0 G".into());
    let fond = couleur(document, annotation, b"C", false).unwrap_or_else(|| "1 1 0 rg".into());
    let largeur = epaisseur(document, annotation);
    let mut ressources = Dictionary::new();
    let mut boite = [gauche, bas, droite, haut];
    let dessin = match sorte {
        b"Text" => {
            boite = [0.0, 0.0, 20.0, 20.0];
            "q 1 0.82 0.2 rg 0.55 0.42 0.05 RG 1 w 1 1 18 18 re B \
             0.42 0.32 0.04 RG 1.2 w 5 13.5 m 15 13.5 l S 5 10 m 15 10 l S 5 6.5 m 11.5 6.5 l S Q"
                .to_string()
        }
        b"Highlight" | b"Underline" | b"StrikeOut" | b"Squiggly" => {
            let quadrilateres = points(document, annotation, b"QuadPoints");
            if quadrilateres.len() < 8 {
                return None;
            }
            let mut dessin = String::new();
            if sorte == b"Highlight" {
                ressources.set(
                    "ExtGState",
                    dictionary! { "Surligneur" => dictionary! { "Type" => "ExtGState", "BM" => "Multiply" } },
                );
                dessin.push_str(&format!("/Surligneur gs {fond}\n"));
            } else {
                dessin.push_str(&format!("{trait_}\n"));
            }
            for q in quadrilateres.as_chunks::<8>().0 {
                // Ordre d'Acrobat : haut gauche, haut droite, bas gauche, bas droite.
                let (hg, hd, bg, bd) = ((q[0], q[1]), (q[2], q[3]), (q[4], q[5]), (q[6], q[7]));
                let hauteur = ((hg.1 - bg.1).powi(2) + (hg.0 - bg.0).powi(2))
                    .sqrt()
                    .max(1.0);
                match sorte {
                    b"Highlight" => dessin.push_str(&format!(
                        "{:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l {:.2} {:.2} l h f\n",
                        hg.0, hg.1, hd.0, hd.1, bd.0, bd.1, bg.0, bg.1
                    )),
                    b"StrikeOut" => {
                        let milieu =
                            |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                        let (g, d) = (milieu(hg, bg), milieu(hd, bd));
                        dessin.push_str(&format!(
                            "{:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n",
                            hauteur * 0.07,
                            g.0,
                            g.1,
                            d.0,
                            d.1
                        ));
                    }
                    _ => {
                        let decalage = hauteur * 0.1;
                        dessin.push_str(&format!(
                            "{:.2} w {:.2} {:.2} m {:.2} {:.2} l S\n",
                            hauteur * 0.07,
                            bg.0,
                            bg.1 + decalage,
                            bd.0,
                            bd.1 + decalage
                        ));
                    }
                }
            }
            dessin
        }
        b"Square" | b"Circle" => {
            let demi = largeur / 2.0;
            let (l, b, d, h) = (gauche + demi, bas + demi, droite - demi, haut - demi);
            let remplissage = couleur(document, annotation, b"IC", false);
            let chemin = if sorte == b"Square" {
                format!("{l:.2} {b:.2} {:.2} {:.2} re", d - l, h - b)
            } else {
                ellipse(l, b, d, h)
            };
            let operateur = match (&remplissage, largeur > 0.0) {
                (Some(_), true) => "B",
                (Some(_), false) => "f",
                (None, _) => "S",
            };
            format!(
                "{} {trait_} {largeur:.2} w {chemin} {operateur}",
                remplissage.unwrap_or_default()
            )
        }
        b"Line" | b"Ink" | b"Polygon" | b"PolyLine" => {
            let traces: Vec<Vec<f64>> = match sorte {
                b"Line" => vec![points(document, annotation, b"L")],
                b"Ink" => annotation
                    .get(b"InkList")
                    .ok()
                    .and_then(|l| resoudre(document, l).as_array().ok())
                    .map(|l| {
                        l.iter()
                            .filter_map(|t| resoudre(document, t).as_array().ok())
                            .map(|t| t.iter().filter_map(|v| nombre(document, v)).collect())
                            .collect()
                    })
                    .unwrap_or_default(),
                _ => vec![points(document, annotation, b"Vertices")],
            };
            let mut dessin = format!("{trait_} {largeur:.2} w 1 J 1 j\n");
            for trace in traces.iter().filter(|t| t.len() >= 4) {
                for (rang, p) in trace.as_chunks::<2>().0.iter().enumerate() {
                    dessin.push_str(&format!(
                        "{:.2} {:.2} {} ",
                        p[0],
                        p[1],
                        if rang == 0 { "m" } else { "l" }
                    ));
                }
                dessin.push_str(if sorte == b"Polygon" { "s\n" } else { "S\n" });
            }
            if traces.iter().all(|t| t.len() < 4) {
                return None;
            }
            dessin
        }
        _ => return None,
    };
    Some(document.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => nombres(boite),
            "Resources" => ressources,
        },
        dessin.into_bytes(),
    )))
}

/// Une ellipse inscrite dans un rectangle, en quatre courbes.
fn ellipse(gauche: f64, bas: f64, droite: f64, haut: f64) -> String {
    let (cx, cy) = ((gauche + droite) / 2.0, (bas + haut) / 2.0);
    let (rx, ry) = ((droite - gauche) / 2.0, (haut - bas) / 2.0);
    let k = 0.552_284_75;
    format!(
        "{:.2} {cy:.2} m {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c \
         {:.2} {:.2} {:.2} {:.2} {cx:.2} {:.2} c {:.2} {:.2} {:.2} {:.2} {:.2} {cy:.2} c h",
        cx + rx,
        cx + rx,
        cy + k * ry,
        cx + k * rx,
        cy + ry,
        cy + ry,
        cx - k * rx,
        cy + ry,
        cx - rx,
        cy + k * ry,
        cx - rx,
        cx - rx,
        cy - k * ry,
        cx - k * rx,
        cy - ry,
        cy - ry,
        cx + k * rx,
        cy - ry,
        cx + rx,
        cy - k * ry,
        cx + rx,
    )
}

/// Les objets mis aux règles : flux sans fichier externe ni compression LZW, images sans
/// interpolation ni variantes, formulaires sans PostScript ni référence externe, états graphiques
/// sans fonction de transfert, et pas d'autres métadonnées que celles du document.
fn nettoyer_objets(document: &mut Document) {
    for objet in document.objects.values_mut() {
        if let Object::Stream(flux) = objet {
            for cle in [b"F".as_slice(), b"FFilter", b"FDecodeParms"] {
                flux.dict.remove(cle);
            }
            let lzw = match flux.dict.get(b"Filter") {
                Ok(Object::Name(filtre)) => filtre == b"LZWDecode",
                Ok(Object::Array(filtres)) => filtres
                    .iter()
                    .any(|f| f.as_name().ok() == Some(b"LZWDecode")),
                _ => false,
            };
            if lzw && let Ok(contenu) = flux.decompressed_content() {
                flux.dict.remove(b"DecodeParms");
                flux.set_plain_content(contenu);
            }
            match flux.dict.get(b"Subtype").and_then(Object::as_name).ok() {
                Some(b"Image") => {
                    for cle in [b"Interpolate".as_slice(), b"Alternates", b"OPI"] {
                        flux.dict.remove(cle);
                    }
                    if flux
                        .dict
                        .get(b"Intent")
                        .and_then(Object::as_name)
                        .is_ok_and(|i| !intention_permise(i))
                    {
                        flux.dict.remove(b"Intent");
                    }
                }
                Some(b"Form") => {
                    for cle in [b"OPI".as_slice(), b"Ref", b"PS", b"Subtype2"] {
                        flux.dict.remove(cle);
                    }
                }
                Some(b"PS") => {
                    // Un dessin en PostScript, interdit : il ne dessine plus rien.
                    flux.dict = dictionary! {
                        "Type" => "XObject", "Subtype" => "Form",
                        "BBox" => nombres([0.0, 0.0, 0.0, 0.0]),
                    };
                    flux.set_plain_content(Vec::new());
                }
                _ => {}
            }
        }
    }
    chaque_dictionnaire_du_document(document, |dictionnaire| {
        dictionnaire.remove(b"Metadata");
    });
    // Les états graphiques : ceux des ressources (`/ExtGState`), écrits dedans ou à part.
    let mut a_part: Vec<ObjectId> = Vec::new();
    // Surimpression : le mode 1 (OPM) est interdit avec un profil CMJN ; il ne change rien à
    // l'écran.
    let corriger = |etat: &mut Dictionary| {
        etat.remove(b"TR");
        if etat.get(b"OPM").and_then(Object::as_i64).ok() == Some(1) {
            etat.set("OPM", 0);
        }
        if etat.get(b"TR2").and_then(Object::as_name).ok() != Some(b"Default") {
            etat.remove(b"TR2");
        }
        etat.remove(b"HT");
        if etat
            .get(b"RI")
            .and_then(Object::as_name)
            .is_ok_and(|i| !intention_permise(i))
        {
            etat.remove(b"RI");
        }
    };
    let mut listes_a_part: Vec<ObjectId> = Vec::new();
    for objet in document.objects.values_mut() {
        chaque_dictionnaire(
            objet,
            &mut |dictionnaire: &mut Dictionary| match dictionnaire.get_mut(b"ExtGState") {
                Ok(Object::Dictionary(etats)) => {
                    for (_, etat) in etats.iter_mut() {
                        match etat {
                            Object::Dictionary(etat) => corriger(etat),
                            Object::Reference(id) => a_part.push(*id),
                            _ => {}
                        }
                    }
                }
                Ok(Object::Reference(id)) => listes_a_part.push(*id),
                _ => {}
            },
        );
    }
    for id in listes_a_part {
        if let Some(Object::Dictionary(etats)) = document.objects.get_mut(&id) {
            for (_, etat) in etats.iter_mut() {
                match etat {
                    Object::Dictionary(etat) => corriger(etat),
                    Object::Reference(id) => a_part.push(*id),
                    _ => {}
                }
            }
        }
    }
    for id in a_part {
        if let Some(Object::Dictionary(etat)) = document.objects.get_mut(&id) {
            corriger(etat);
        }
    }
}

/// Les images écrites dans le contenu même (`BI … ID … EI`) ne sont pas interpolées : leur clé
/// `/I` (ou `/Interpolate`) est retirée, et le contenu réécrit, seulement s'il le faut.
fn images_en_ligne(document: &mut Document) {
    let mut contenus: HashSet<ObjectId> = HashSet::new();
    for page in document.get_pages().into_values() {
        match document
            .get_dictionary(page)
            .ok()
            .and_then(|p| p.get(b"Contents").ok())
        {
            Some(Object::Reference(id)) => match document.get_object(*id) {
                Ok(Object::Array(flux)) => {
                    contenus.extend(flux.iter().filter_map(|f| f.as_reference().ok()))
                }
                _ => {
                    contenus.insert(*id);
                }
            },
            Some(Object::Array(flux)) => {
                contenus.extend(flux.iter().filter_map(|f| f.as_reference().ok()))
            }
            _ => {}
        }
    }
    for (id, objet) in &document.objects {
        if let Ok(flux) = objet.as_stream()
            && (flux.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Form")
                || flux.dict.has(b"PatternType"))
        {
            contenus.insert(*id);
        }
    }
    for id in contenus {
        let Some(Object::Stream(flux)) = document.objects.get_mut(&id) else {
            continue;
        };
        let Ok(octets) = flux.decompressed_content() else {
            continue;
        };
        // Pas d'image en ligne interpolée sans « ID » et « true » : rien à lire de plus.
        if !octets.windows(2).any(|f| f == b"ID") || !octets.windows(4).any(|f| f == b"true") {
            continue;
        }
        let Ok(mut contenu) = Content::decode(&octets) else {
            continue;
        };
        let mut change = false;
        for operation in &mut contenu.operations {
            if operation.operator == "BI"
                && let Some(Object::Stream(image)) = operation.operands.first_mut()
            {
                for cle in [b"I".as_slice(), b"Interpolate"] {
                    change |= image.dict.remove(cle).is_some();
                }
            }
        }
        if change && let Ok(nouveau) = contenu.encode() {
            flux.dict.remove(b"Filter");
            flux.dict.remove(b"DecodeParms");
            flux.set_plain_content(nouveau);
        }
    }
}

fn intention_permise(intention: &[u8]) -> bool {
    matches!(
        intention,
        b"RelativeColorimetric" | b"AbsoluteColorimetric" | b"Perceptual" | b"Saturation"
    )
}

/// Calques : chaque configuration a un nom, n'a pas de réglages automatiques (`/AS`) et, si elle
/// les ordonne, cite tous les calques.
fn calques(document: &mut Document) {
    let Some(proprietes) = document
        .catalog()
        .ok()
        .and_then(|c| pdf::dictionnaire(document, c, b"OCProperties"))
        .cloned()
    else {
        return;
    };
    let tous: Vec<Object> = proprietes
        .get(b"OCGs")
        .ok()
        .and_then(|o| resoudre(document, o).as_array().ok())
        .cloned()
        .unwrap_or_default();
    let mut configurations: Vec<Object> = Vec::new();
    if let Ok(defaut) = proprietes.get(b"D") {
        configurations.push(defaut.clone());
    }
    if let Ok(autres) = proprietes.get(b"Configs").map(|c| resoudre(document, c))
        && let Ok(autres) = autres.as_array()
    {
        configurations.extend(autres.iter().cloned());
    }
    let mut noms_vus: HashSet<String> = HashSet::new();
    let mut modifiees: Vec<(usize, Dictionary)> = Vec::new();
    for (rang, configuration) in configurations.iter().enumerate() {
        let Ok(mut dictionnaire) = resoudre(document, configuration).as_dict().cloned() else {
            continue;
        };
        dictionnaire.remove(b"AS");
        let mut nom = texte_de(document, &dictionnaire, b"Name").unwrap_or_default();
        if nom.is_empty() || noms_vus.contains(&nom) {
            nom = if rang == 0 {
                "Par défaut".to_string()
            } else {
                format!("Configuration {}", rang + 1)
            };
        }
        noms_vus.insert(nom.clone());
        dictionnaire.set("Name", texte_pdf(&nom));
        if let Ok(Object::Array(ordre)) = dictionnaire
            .get(b"Order")
            .map(|o| resoudre(document, o))
            .cloned()
        {
            let mut cites: HashSet<ObjectId> = HashSet::new();
            fn citer(objet: &Object, cites: &mut HashSet<ObjectId>) {
                match objet {
                    Object::Reference(id) => {
                        cites.insert(*id);
                    }
                    Object::Array(liste) => liste.iter().for_each(|o| citer(o, cites)),
                    _ => {}
                }
            }
            ordre.iter().for_each(|o| citer(o, &mut cites));
            let mut ordre = ordre;
            for calque in &tous {
                if let Object::Reference(id) = calque
                    && !cites.contains(id)
                {
                    ordre.push(calque.clone());
                }
            }
            dictionnaire.set("Order", ordre);
        }
        modifiees.push((rang, dictionnaire));
    }
    for (rang, dictionnaire) in modifiees {
        if let Object::Reference(id) = configurations[rang] {
            document
                .objects
                .insert(id, Object::Dictionary(dictionnaire));
        } else {
            configurations[rang] = Object::Dictionary(dictionnaire);
        }
    }
    let mut proprietes = proprietes;
    if let Some(defaut) = configurations.first() {
        proprietes.set("D", defaut.clone());
    }
    if configurations.len() > 1 {
        proprietes.set("Configs", configurations[1..].to_vec());
    }
    let reference = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"OCProperties").ok())
        .and_then(|o| o.as_reference().ok());
    match reference {
        Some(id) => {
            document.objects.insert(id, Object::Dictionary(proprietes));
        }
        None => {
            if let Ok(catalogue) = document.catalog_mut() {
                catalogue.set("OCProperties", proprietes);
            }
        }
    }
}

/// Les boîtes des pages, entre 3 et 14 400 unités de côté.
fn cadres_des_pages(document: &mut Document) {
    for page in document.get_pages().into_values() {
        let Ok(dictionnaire) = document.get_dictionary(page) else {
            continue;
        };
        let mut corrigees = Vec::new();
        for cle in BOITES {
            let Some([x0, y0, x1, y1]) = dictionnaire
                .get(cle)
                .ok()
                .and_then(|b| crate::geometrie::rectangle(document, b))
            else {
                continue;
            };
            let borne = |debut: f64, fin: f64| {
                let (debut, fin) = (debut.min(fin), debut.max(fin));
                let cote = fin - debut;
                if cote < COTE_PAGE.0 {
                    let milieu = (debut + fin) / 2.0;
                    (
                        milieu - COTE_MIN_CORRIGE / 2.0,
                        milieu + COTE_MIN_CORRIGE / 2.0,
                        true,
                    )
                } else if cote > COTE_PAGE.1 {
                    (debut, debut + COTE_PAGE.1, true)
                } else {
                    (debut, fin, x0 > x1 || y0 > y1)
                }
            };
            let (gauche, droite, change_x) = borne(x0, x1);
            let (bas, haut, change_y) = borne(y0, y1);
            if change_x || change_y {
                corrigees.push((cle, [gauche, bas, droite, haut]));
            }
        }
        if let Ok(dictionnaire) = document.get_dictionary_mut(page) {
            dictionnaire.remove(b"PresSteps");
            dictionnaire.remove(b"AA");
            for (cle, boite) in corrigees {
                dictionnaire.set(cle, nombres(boite));
            }
        }
    }
}

// ------------------------------------------------------------------------------- Relevé

/// Où une police sert : les pages où elle dessine (mode de rendu autre qu'invisible), et les
/// codes qu'elle y montre.
#[derive(Debug, Default)]
struct UsagePolice {
    pages: BTreeSet<usize>,
    codes: BTreeSet<u8>,
}

/// Ce que dessinent les pages (contenu, formulaires PDF, apparences des annotations).
#[derive(Debug, Default)]
struct Releve {
    polices: HashMap<ObjectId, UsagePolice>,
    /// Couleurs CMJN, ou rouge-vert-bleu, choisies par les opérateurs (`k`, `rg`…) ou des images
    /// en ligne.
    cmjn: bool,
    rvb: bool,
}

#[derive(Debug, Clone, Copy)]
struct EtatTexte {
    mode: i64,
    police: Option<ObjectId>,
}

const ETAT_INITIAL: EtatTexte = EtatTexte {
    mode: 0,
    police: None,
};

fn relever(document: &Document) -> Releve {
    let mut releveur = Releveur {
        document,
        releve: Releve::default(),
    };
    for (rang, page) in document.get_pages().into_values().enumerate() {
        let Ok(dictionnaire) = document.get_dictionary(page) else {
            continue;
        };
        let ressources = pdf::dictionnaire(document, dictionnaire, b"Resources");
        let mut vues = HashSet::new();
        if let Some(contenu) = pdf::contenu_page(document, dictionnaire) {
            releveur.lire(&contenu, ressources, rang, ETAT_INITIAL, 0, &mut vues);
        }
        let annotations = dictionnaire
            .get(b"Annots")
            .ok()
            .and_then(|a| resoudre(document, a).as_array().ok());
        for annotation in annotations.into_iter().flatten() {
            let Some(apparence) = resoudre(document, annotation)
                .as_dict()
                .ok()
                .and_then(|a| pdf::dictionnaire(document, a, b"AP"))
                .and_then(|a| a.get(b"N").ok())
                .map(|n| resoudre(document, n))
            else {
                continue;
            };
            let flux: Vec<&Stream> = match apparence {
                Object::Stream(flux) => vec![flux],
                Object::Dictionary(etats) => etats
                    .iter()
                    .filter_map(|(_, e)| resoudre(document, e).as_stream().ok())
                    .collect(),
                _ => Vec::new(),
            };
            for flux in flux {
                let ressources = pdf::dictionnaire(document, &flux.dict, b"Resources");
                if let Ok(contenu) = flux.decompressed_content() {
                    releveur.lire(&contenu, ressources, rang, ETAT_INITIAL, 0, &mut vues);
                }
            }
        }
    }
    releveur.releve
}

struct Releveur<'a> {
    document: &'a Document,
    releve: Releve,
}

impl<'a> Releveur<'a> {
    fn ressource(
        &self,
        ressources: Option<&'a Dictionary>,
        categorie: &[u8],
        nom: &[u8],
    ) -> Option<ObjectId> {
        pdf::dictionnaire(self.document, ressources?, categorie)?
            .get(nom)
            .ok()?
            .as_reference()
            .ok()
    }

    fn texte(&mut self, etat: EtatTexte, chaine: Option<&Object>, page: usize) {
        let (Some(police), Some(Object::String(octets, _))) = (etat.police, chaine) else {
            return;
        };
        let usage = self.releve.polices.entry(police).or_default();
        if etat.mode != 3 {
            usage.pages.insert(page);
            usage.codes.extend(octets.iter().copied());
        }
    }

    fn lire(
        &mut self,
        contenu: &[u8],
        ressources: Option<&'a Dictionary>,
        page: usize,
        etat: EtatTexte,
        profondeur: usize,
        vues: &mut HashSet<ObjectId>,
    ) {
        let Ok(contenu) = Content::decode(contenu) else {
            return;
        };
        let mut etat = etat;
        let mut pile: Vec<EtatTexte> = Vec::new();
        for operation in &contenu.operations {
            let operandes = &operation.operands;
            match operation.operator.as_str() {
                "q" => pile.push(etat),
                "Q" => etat = pile.pop().unwrap_or(etat),
                "Tr" => {
                    if let Some(mode) = operandes.first().and_then(|o| o.as_i64().ok()) {
                        etat.mode = mode;
                    }
                }
                "Tf" => {
                    etat.police = operandes
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|n| self.ressource(ressources, b"Font", n));
                }
                "Tj" | "'" | "\"" => self.texte(etat, operandes.last(), page),
                "TJ" => {
                    if let Some(Object::Array(elements)) = operandes.first() {
                        for element in elements {
                            self.texte(etat, Some(element), page);
                        }
                    }
                }
                "k" | "K" => self.releve.cmjn = true,
                "rg" | "RG" => self.releve.rvb = true,
                "cs" | "CS" => match operandes.first().and_then(|o| o.as_name().ok()) {
                    Some(b"DeviceCMYK") => self.releve.cmjn = true,
                    Some(b"DeviceRGB") => self.releve.rvb = true,
                    _ => {}
                },
                "BI" => {
                    if let Some(Object::Stream(image)) = operandes.first() {
                        let espace = image
                            .dict
                            .get(b"CS")
                            .or_else(|_| image.dict.get(b"ColorSpace"))
                            .and_then(Object::as_name)
                            .ok();
                        match espace {
                            Some(b"CMYK" | b"DeviceCMYK") => self.releve.cmjn = true,
                            Some(b"RGB" | b"DeviceRGB") => self.releve.rvb = true,
                            _ => {}
                        }
                    }
                }
                "Do" if profondeur < 16 => {
                    let Some(id) = operandes
                        .first()
                        .and_then(|o| o.as_name().ok())
                        .and_then(|n| self.ressource(ressources, b"XObject", n))
                    else {
                        continue;
                    };
                    let Ok(flux) = self.document.get_object(id).and_then(Object::as_stream) else {
                        continue;
                    };
                    if flux.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form") {
                        continue;
                    }
                    // Un formulaire déjà lu sur cette page, dans le même mode, n'apprend rien.
                    if etat.mode != 3 && !vues.insert(id) {
                        continue;
                    }
                    let propres =
                        pdf::dictionnaire(self.document, &flux.dict, b"Resources").or(ressources);
                    if let Ok(contenu) = flux.decompressed_content() {
                        self.lire(&contenu, propres, page, etat, profondeur + 1, vues);
                    }
                }
                _ => {}
            }
        }
    }
}

// ------------------------------------------------------------------------------- Polices

/// Une police standard incorporée : son programme (Foxit, au format CFF), son descripteur, la
/// largeur de chaque glyphe et le codage propre au programme.
struct Programme {
    nom: &'static str,
    descripteur: Option<ObjectId>,
    donnees: Vec<u8>,
    largeurs: HashMap<String, f64>,
    codage_propre: Vec<String>,
    boite: [f64; 4],
    angle: f64,
}

/// Les programmes déjà lus, par nom de police standard.
#[derive(Default)]
struct Programmes(HashMap<&'static str, Option<Programme>>);

impl Programmes {
    fn de(&mut self, police: StandardFont) -> Option<&mut Programme> {
        self.0
            .entry(police.postscript_name())
            .or_insert_with(|| programme(police))
            .as_mut()
    }
}

/// Lit le programme d'une police standard : ses glyphes, leurs largeurs, son codage, son cadre.
fn programme(police: StandardFont) -> Option<Programme> {
    let (donnees, _) = police.get_font_data();
    let octets: &[u8] = (*donnees).as_ref();
    let lue = skrifa::Font::new(donnees.clone(), 0)?;
    let skrifa::font::Kind::Cff(cff, _) = lue.kind() else {
        return None;
    };
    let unites = f64::from(lue.units_per_em().max(1));
    let metriques = lue.glyph_metrics();
    let largeurs: HashMap<String, f64> = lue
        .glyph_names()
        .map(|(glyphe, nom)| {
            (
                nom.as_str().to_string(),
                (f64::from(metriques.h_advance(glyphe)) * 1000.0 / unites).round(),
            )
        })
        .collect();
    // Le codage propre : celui de la norme pour Symbol et ZapfDingbats (le programme n'en porte
    // qu'une partie ; il est alors écrit dans le PDF), celui du programme pour les autres.
    let mut codage_propre = vec![String::new(); 256];
    match police {
        StandardFont::Symbol | StandardFont::ZapfDingBats => {
            let table = if matches!(police, StandardFont::Symbol) {
                &codages::SYMBOL
            } else {
                &codages::ZAPF_DINGBATS
            };
            codage_propre = table.iter().map(|n| n.to_string()).collect();
        }
        _ => {
            if let Some(codage) = cff.encoding() {
                for (code, nom) in codage_propre.iter_mut().enumerate() {
                    if let Some(glyphe) = codage.map(code as u8)
                        && let Some(lu) = lue.glyph_name(glyphe)
                    {
                        *nom = lu.as_str().to_string();
                    }
                }
            }
        }
    }
    let metadonnees = cff.metadata();
    let boite = metadonnees
        .as_ref()
        .map(|m| {
            let b = m.bbox();
            [b.x_min, b.y_min, b.x_max, b.y_max].map(|v| f64::from(v.to_f32()).round())
        })
        .filter(|b| b[2] > b[0] && b[3] > b[1])
        .unwrap_or([-200.0, -250.0, 1100.0, 950.0]);
    let angle = metadonnees
        .map(|m| f64::from(m.italic_angle().to_f32()))
        .unwrap_or(0.0);
    Some(Programme {
        nom: police.postscript_name(),
        descripteur: None,
        donnees: octets.to_vec(),
        largeurs,
        codage_propre,
        boite,
        angle,
    })
}

/// Le nom de la police sans le préfixe de ses sous-ensembles (« ABCDEF+Arial » → « Arial »).
fn sans_prefixe(nom: &str) -> &str {
    match nom.split_once('+') {
        Some((prefixe, reste))
            if prefixe.len() == 6 && prefixe.chars().all(|c| c.is_ascii_uppercase()) =>
        {
            reste
        }
        _ => nom,
    }
}

/// La police standard qui a les mesures de la police nommée (Helvetica pour Arial…), dans le
/// style voulu ; `None` si aucune n'a ses mesures.
fn police_standard(nom: &str, gras: bool, italique: bool) -> Option<StandardFont> {
    const FAMILLES: [(&str, u8); 18] = [
        ("helvetica", 0),
        ("arial", 0),
        ("liberationsans", 0),
        ("arimo", 0),
        ("nimbussans", 0),
        ("nimbussansl", 0),
        ("times", 1),
        ("timesnewroman", 1),
        ("liberationserif", 1),
        ("tinos", 1),
        ("nimbusroman", 1),
        ("courier", 2),
        ("couriernew", 2),
        ("liberationmono", 2),
        ("cousine", 2),
        ("nimbusmono", 2),
        ("symbol", 3),
        ("zapfdingbats", 4),
    ];
    const STYLES: [&str; 11] = [
        "bolditalic",
        "boldoblique",
        "italic",
        "oblique",
        "bold",
        "regular",
        "roman",
        "normal",
        "psmt",
        "mt",
        "ps",
    ];
    let mut reste: String = sans_prefixe(nom)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let (mut gras, mut italique) = (gras, italique);
    let famille = loop {
        if let Some(&(_, famille)) = FAMILLES.iter().find(|(nom, _)| *nom == reste) {
            break famille;
        }
        let style = STYLES.iter().find(|style| reste.ends_with(*style))?;
        gras |= style.contains("bold");
        italique |= style.contains("italic") || style.contains("oblique");
        reste.truncate(reste.len() - style.len());
    };
    use StandardFont::*;
    Some(match (famille, gras, italique) {
        (0, false, false) => Helvetica,
        (0, true, false) => HelveticaBold,
        (0, false, true) => HelveticaOblique,
        (0, true, true) => HelveticaBoldOblique,
        (1, false, false) => TimesRoman,
        (1, true, false) => TimesBold,
        (1, false, true) => TimesItalic,
        (1, true, true) => TimesBoldItalic,
        (2, false, false) => Courier,
        (2, true, false) => CourierBold,
        (2, false, true) => CourierOblique,
        (2, true, true) => CourierBoldOblique,
        (3, _, _) => Symbol,
        _ => ZapfDingBats,
    })
}

/// Le nom du glyphe de chaque code d'une police simple : son codage (nommé, ou un dictionnaire de
/// différences), à défaut celui de son programme ; une police TrueType sans codage prend
/// WinAnsiEncoding (celui des logiciels de bureau).
fn noms_des_codes(document: &Document, police: &Dictionary, propre: &[String]) -> Vec<String> {
    let table = |nom: &[u8]| -> Option<Vec<String>> {
        let table = match nom {
            b"StandardEncoding" => &codages::STANDARD,
            b"WinAnsiEncoding" => &codages::WIN_ANSI,
            b"MacRomanEncoding" => &codages::MAC_ROMAN,
            _ => return None,
        };
        Some(table.iter().map(|n| n.to_string()).collect())
    };
    let truetype = nom(document, police, b"Subtype") == Some(b"TrueType");
    let defaut = || {
        if truetype {
            table(b"WinAnsiEncoding").unwrap_or_default()
        } else {
            propre.to_vec()
        }
    };
    match police.get(b"Encoding").map(|e| resoudre(document, e)) {
        Ok(Object::Name(nom)) => table(nom).unwrap_or_else(defaut),
        Ok(Object::Dictionary(codage)) => {
            let mut noms = nom(document, codage, b"BaseEncoding")
                .and_then(table)
                .unwrap_or_else(defaut);
            if let Ok(Object::Array(differences)) =
                codage.get(b"Differences").map(|d| resoudre(document, d))
            {
                let mut code = 0usize;
                for element in differences {
                    match resoudre(document, element) {
                        Object::Integer(n) => code = (*n).clamp(0, 255) as usize,
                        Object::Name(nom) => {
                            if code < 256 {
                                noms[code] = String::from_utf8_lossy(nom).into_owned();
                            }
                            code += 1;
                        }
                        _ => {}
                    }
                }
            }
            noms
        }
        _ => defaut(),
    }
}

/// Le descripteur d'une police porte-t-il son programme ?
fn incorporee(document: &Document, police: &Dictionary) -> bool {
    let descripteur = if nom(document, police, b"Subtype") == Some(b"Type0") {
        police
            .get(b"DescendantFonts")
            .ok()
            .and_then(|d| resoudre(document, d).as_array().ok())
            .and_then(|d| d.first())
            .and_then(|d| resoudre(document, d).as_dict().ok())
            .and_then(|d| pdf::dictionnaire(document, d, b"FontDescriptor"))
    } else {
        pdf::dictionnaire(document, police, b"FontDescriptor")
    };
    descripteur.is_some_and(|d| d.has(b"FontFile") || d.has(b"FontFile2") || d.has(b"FontFile3"))
}

/// Les polices du document, triées : celles à incorporer (et leur police standard), et celles qui
/// ne peuvent pas l'être. Les polices Type 3 se dessinent elles-mêmes : rien à faire.
fn classer_polices(
    document: &Document,
    releve: &Releve,
    programmes: &mut Programmes,
) -> (HashMap<ObjectId, StandardFont>, Vec<ObjectId>) {
    let mut polices: BTreeSet<ObjectId> = releve.polices.keys().copied().collect();
    for objet in document.objects.values() {
        if let Ok(dictionnaire) = objet
            .as_dict()
            .or_else(|_| objet.as_stream().map(|f| &f.dict))
            && let Ok(liste) = dictionnaire.get(b"Font").map(|f| resoudre(document, f))
            && let Ok(liste) = liste.as_dict()
        {
            polices.extend(liste.iter().filter_map(|(_, p)| p.as_reference().ok()));
        }
    }
    let mut incorporables = HashMap::new();
    let mut absentes = Vec::new();
    for id in polices {
        let Ok(police) = document.get_dictionary(id) else {
            continue;
        };
        let sorte = nom(document, police, b"Subtype").unwrap_or(b"");
        if sorte == b"Type3" || incorporee(document, police) {
            continue;
        }
        let standard = (sorte != b"Type0")
            .then(|| {
                let nom_police = nom(document, police, b"BaseFont")
                    .map(|n| String::from_utf8_lossy(n).into_owned())
                    .unwrap_or_default();
                let descripteur = pdf::dictionnaire(document, police, b"FontDescriptor");
                let drapeaux = descripteur
                    .and_then(|d| d.get(b"Flags").ok())
                    .and_then(|f| f.as_i64().ok())
                    .unwrap_or(0);
                let poids = descripteur
                    .and_then(|d| d.get(b"FontWeight").ok())
                    .and_then(|p| nombre(document, p))
                    .unwrap_or(400.0);
                police_standard(
                    &nom_police,
                    drapeaux & 262_144 != 0 || poids >= 600.0,
                    drapeaux & 64 != 0,
                )
            })
            .flatten();
        let convient = standard.is_some_and(|standard| {
            let Some(programme) = programmes.de(standard) else {
                return false;
            };
            let noms = noms_des_codes(document, police, &programme.codage_propre);
            let premier = police
                .get(b"FirstChar")
                .ok()
                .and_then(|f| nombre(document, f))
                .unwrap_or(0.0) as usize;
            let largeurs: Vec<f64> = police
                .get(b"Widths")
                .ok()
                .and_then(|w| resoudre(document, w).as_array().ok())
                .map(|w| {
                    w.iter()
                        .map(|v| nombre(document, v).unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default();
            // Chaque caractère montré a son glyphe dans la police standard, à la même largeur.
            releve.polices.get(&id).is_none_or(|usage| {
                usage.codes.iter().all(|&code| {
                    let nom_glyphe = &noms[usize::from(code)];
                    let Some(&largeur) = programme.largeurs.get(nom_glyphe.as_str()) else {
                        return nom_glyphe.is_empty() && code < 32;
                    };
                    match usize::from(code)
                        .checked_sub(premier)
                        .and_then(|i| largeurs.get(i))
                    {
                        Some(&voulue) if voulue > 0.0 => (voulue - largeur).abs() <= ECART_LARGEUR,
                        _ => true,
                    }
                })
            })
        });
        match standard {
            Some(standard) if convient => {
                incorporables.insert(id, standard);
            }
            _ => absentes.push(id),
        }
    }
    (incorporables, absentes)
}

/// Les noms des polices, chacun une fois, sans préfixe de sous-ensemble.
fn noms_de_polices<'a>(
    document: &Document,
    ids: impl Iterator<Item = &'a ObjectId>,
) -> Vec<String> {
    let noms: BTreeSet<String> = ids
        .filter_map(|id| document.get_dictionary(*id).ok())
        .map(|police| {
            nom(document, police, b"BaseFont")
                .map(|n| {
                    sans_prefixe(&String::from_utf8_lossy(n))
                        .replace(',', " ")
                        .to_string()
                })
                .unwrap_or_else(|| "sans nom".to_string())
        })
        .collect();
    noms.into_iter().collect()
}

/// Mesures des familles standard pour leur descripteur : montée, descente, hauteur des capitales,
/// des minuscules, épaisseur des fûts, indicateurs.
fn mesures(police: StandardFont) -> (f64, f64, f64, f64, f64, i64) {
    use StandardFont::*;
    let gras = matches!(
        police,
        HelveticaBold
            | HelveticaBoldOblique
            | TimesBold
            | TimesBoldItalic
            | CourierBold
            | CourierBoldOblique
    );
    let italique = matches!(
        police,
        HelveticaOblique
            | HelveticaBoldOblique
            | TimesItalic
            | TimesBoldItalic
            | CourierOblique
            | CourierBoldOblique
    );
    let penche = if italique { 64 } else { 0 };
    match police {
        Helvetica | HelveticaBold | HelveticaOblique | HelveticaBoldOblique => (
            718.0,
            -207.0,
            718.0,
            523.0,
            if gras { 140.0 } else { 88.0 },
            32 | penche,
        ),
        TimesRoman | TimesBold | TimesItalic | TimesBoldItalic => (
            683.0,
            -217.0,
            662.0,
            450.0,
            if gras { 139.0 } else { 84.0 },
            2 | 32 | penche,
        ),
        Courier | CourierBold | CourierOblique | CourierBoldOblique => (
            629.0,
            -157.0,
            562.0,
            426.0,
            if gras { 106.0 } else { 51.0 },
            1 | 2 | 32 | penche,
        ),
        Symbol => (1010.0, -293.0, 673.0, 500.0, 85.0, 4),
        ZapfDingBats => (820.0, -143.0, 692.0, 500.0, 90.0, 4),
    }
}

/// Incorpore les polices standard (Helvetica, Times, Courier…) que le PDF nomme sans les contenir
/// (Rendre accessible, 1.6.0, comme pour un PDF/A) : les noms des polices incorporées.
pub(crate) fn incorporer_polices_standard(document: &mut Document) -> Vec<String> {
    let releve = relever(document);
    let mut programmes = Programmes::default();
    let (incorporables, _) = classer_polices(document, &releve, &mut programmes);
    let noms = noms_de_polices(document, incorporables.keys());
    incorporer(document, &incorporables, &mut programmes);
    corriger_polices_incorporees(document);
    noms
}

/// Incorpore les polices standard : chaque police devient une police Type 1 avec son programme,
/// son descripteur et les largeurs du programme.
fn incorporer(
    document: &mut Document,
    incorporables: &HashMap<ObjectId, StandardFont>,
    programmes: &mut Programmes,
) {
    for (&id, &standard) in incorporables {
        let Some(police) = document.get_dictionary(id).ok().cloned() else {
            continue;
        };
        let Some(programme) = programmes.de(standard) else {
            continue;
        };
        let descripteur = match programme.descripteur {
            Some(descripteur) => descripteur,
            None => {
                let fichier = document.add_object(Stream::new(
                    dictionary! { "Subtype" => "Type1C" },
                    programme.donnees.clone(),
                ));
                let (montee, descente, capitales, minuscules, fut, drapeaux) = mesures(standard);
                let descripteur = document.add_object(dictionary! {
                    "Type" => "FontDescriptor",
                    "FontName" => Object::Name(programme.nom.as_bytes().to_vec()),
                    "Flags" => drapeaux,
                    "FontBBox" => nombres(programme.boite),
                    "ItalicAngle" => programme.angle as f32,
                    "Ascent" => montee,
                    "Descent" => descente,
                    "CapHeight" => capitales,
                    "XHeight" => minuscules,
                    "StemV" => fut,
                    "FontFile3" => fichier,
                });
                programme.descripteur = Some(descripteur);
                descripteur
            }
        };
        let truetype = nom(document, &police, b"Subtype") == Some(b"TrueType");
        let noms = noms_des_codes(document, &police, &programme.codage_propre);
        let largeurs: Vec<f64> = noms
            .iter()
            .map(|nom| programme.largeurs.get(nom.as_str()).copied().unwrap_or(0.0))
            .collect();
        let mut nouvelle = police;
        nouvelle.set("Subtype", "Type1");
        nouvelle.set("BaseFont", Object::Name(programme.nom.as_bytes().to_vec()));
        nouvelle.set("FontDescriptor", descripteur);
        nouvelle.set("FirstChar", 0);
        nouvelle.set("LastChar", 255);
        nouvelle.set("Widths", nombres(largeurs));
        if truetype && !nouvelle.has(b"Encoding") {
            nouvelle.set("Encoding", "WinAnsiEncoding");
        }
        if matches!(standard, StandardFont::Symbol | StandardFont::ZapfDingBats)
            && !nouvelle.has(b"Encoding")
        {
            nouvelle.set(
                "Encoding",
                dictionary! { "Type" => "Encoding", "Differences" => differences(&noms) },
            );
        }
        document.objects.insert(id, Object::Dictionary(nouvelle));
    }
}

/// Un codage écrit en entier (`/Differences`) : chaque suite de codes qui ont un glyphe, après
/// son premier code.
fn differences(noms: &[String]) -> Object {
    let mut liste = Vec::new();
    let mut precedent: Option<usize> = None;
    for (code, nom) in noms.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
        if precedent != code.checked_sub(1) || precedent.is_none() {
            liste.push(Object::Integer(code as i64));
        }
        liste.push(Object::Name(nom.as_bytes().to_vec()));
        precedent = Some(code);
    }
    Object::Array(liste)
}

/// Les polices déjà incorporées, mises aux règles : une police CID TrueType dit comment ses codes
/// mènent aux glyphes (`/CIDToGIDMap`), et les listes de glyphes facultatives (souvent fausses) sont
/// retirées.
fn corriger_polices_incorporees(document: &mut Document) {
    chaque_dictionnaire_du_document(document, |dictionnaire| {
        let sorte = dictionnaire.get(b"Subtype").and_then(Object::as_name).ok();
        if sorte == Some(b"CIDFontType2") && !dictionnaire.has(b"CIDToGIDMap") {
            dictionnaire.set("CIDToGIDMap", "Identity");
        }
        if dictionnaire.get(b"Type").and_then(Object::as_name).ok() == Some(b"FontDescriptor") {
            dictionnaire.remove(b"CIDSet");
            dictionnaire.remove(b"CharSet");
        }
    });
}

// ------------------------------------------------------------------------------- Pages en image

/// Remplace chaque page par son image (rendue d'après le PDF d'origine), avec son texte posé
/// par-dessus, invisible.
fn pages_en_image(
    document: &mut Document,
    octets: &Arc<Vec<u8>>,
    nom: &str,
    pages: &BTreeSet<usize>,
) -> Result<(), Erreur> {
    let ids: Vec<ObjectId> = document.get_pages().into_values().collect();
    for &rang in pages {
        let Some(&page) = ids.get(rang) else {
            continue;
        };
        let pixels = rendu::pixels_page(octets.clone(), nom, rang, PPP_IMAGE)?;
        caviardage::page_en_image(document, page, pixels, &[])?;
        let mots = texte::mots(octets.clone(), nom, rang).unwrap_or_default();
        let dictionnaire = document
            .get_dictionary(page)
            .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
            .clone();
        let (largeur, hauteur) = Cadre::de_page(document, &dictionnaire).taille_vue();
        let lignes = lignes_invisibles(&mots, largeur, hauteur);
        if !lignes.is_empty() {
            ocr::poser(document, page, &lignes)?;
        }
    }
    Ok(())
}

/// Les mots de la page, en lignes, à poser comme le texte reconnu d'un scan : leur boîte en
/// fractions de la page affichée. Seuls les mots écrits de gauche à droite sont gardés.
fn lignes_invisibles(mots: &[texte::Mot], largeur: f64, hauteur: f64) -> Vec<ocr::Ligne> {
    let mut lignes: Vec<ocr::Ligne> = Vec::new();
    for mot in mots {
        if mot.debut_ligne || lignes.is_empty() {
            lignes.push(Vec::new());
        }
        if mot.sens != 0 || mot.texte.trim().is_empty() || largeur <= 0.0 || hauteur <= 0.0 {
            continue;
        }
        if let Some(ligne) = lignes.last_mut() {
            ligne.push(ocr::Mot {
                texte: mot.texte.clone(),
                boite: [
                    mot.x / largeur,
                    mot.y / hauteur,
                    mot.longueur / largeur,
                    mot.taille / hauteur,
                ],
            });
        }
    }
    lignes.retain(|ligne| !ligne.is_empty());
    lignes
}

// ------------------------------------------------------------------------------- Couleurs

/// Le profil de couleur du document (« OutputIntent ») et ce qu'il couvre ; les couleurs qu'il ne
/// couvre pas reçoivent leur profil (sRGB, ou CMJN simple). Renvoie vrai si le PDF a des couleurs
/// CMJN décrites par le profil CMJN simple.
fn couleurs(document: &mut Document, releve: &Releve) -> bool {
    let (profil, composantes, identifiant) = match profil_existant(document) {
        Some(existant) => existant,
        None => {
            let profil = document.add_object(Stream::new(
                dictionary! { "N" => 3, "Alternate" => "DeviceRGB" },
                icc::srgb(),
            ));
            (profil, 3, "sRGB IEC61966-2.1".to_string())
        }
    };
    let intention = dictionary! {
        "Type" => "OutputIntent",
        "S" => "GTS_PDFA1",
        "OutputConditionIdentifier" => texte_pdf(&identifiant),
        "Info" => texte_pdf(&identifiant),
        "RegistryName" => Object::string_literal("http://www.color.org"),
        "DestOutputProfile" => profil,
    };
    let intention = document.add_object(intention);
    if let Ok(catalogue) = document.catalog_mut() {
        catalogue.set("OutputIntents", vec![Object::Reference(intention)]);
    }
    // Les espaces que le profil ne couvre pas : un profil pour chacun, s'il sert.
    let mut cmjn_utilise = releve.cmjn;
    let mut rvb_utilise = releve.rvb;
    for objet in document.objects.values() {
        espaces_utilises(objet, &mut cmjn_utilise, &mut rvb_utilise);
    }
    let cmjn = (composantes != 4 && cmjn_utilise).then(|| {
        let profil = document.add_object(Stream::new(
            dictionary! { "N" => 4, "Alternate" => "DeviceCMYK" },
            icc::cmjn_simple(),
        ));
        Object::Array(vec!["ICCBased".into(), Object::Reference(profil)])
    });
    let rvb = (composantes != 3 && rvb_utilise).then(|| {
        let profil = document.add_object(Stream::new(
            dictionary! { "N" => 3, "Alternate" => "DeviceRGB" },
            icc::srgb(),
        ));
        Object::Array(vec!["ICCBased".into(), Object::Reference(profil)])
    });
    if cmjn.is_none() && rvb.is_none() {
        return false;
    }
    // Dans les objets : les images, les dégradés, les groupes de transparence, les espaces nommés
    // des ressources et ceux qui en dérivent (indexés, tons directs).
    for objet in document.objects.values_mut() {
        chaque_dictionnaire(objet, &mut |dictionnaire: &mut Dictionary| {
            for cle in [b"ColorSpace".as_slice(), b"CS"] {
                if let Ok(espace) = dictionnaire.get_mut(cle) {
                    match espace {
                        // Le dictionnaire des espaces nommés d'une ressource.
                        Object::Dictionary(espaces) if cle == b"ColorSpace" => {
                            for (_, espace) in espaces.iter_mut() {
                                remplacer_espace(espace, cmjn.as_ref(), rvb.as_ref());
                            }
                        }
                        espace => remplacer_espace(espace, cmjn.as_ref(), rvb.as_ref()),
                    }
                }
            }
        });
        // Les espaces écrits à part, en objet (tableau référencé).
        if let Object::Array(_) = objet {
            remplacer_espace(objet, cmjn.as_ref(), rvb.as_ref());
        }
    }
    // Dans le contenu (opérateurs `k`, `rg`…, images en ligne) : l'espace par défaut de chaque
    // ressource.
    let defauts: Vec<(&[u8], Object)> = [
        (
            b"DefaultCMYK".as_slice(),
            cmjn.clone().filter(|_| releve.cmjn),
        ),
        (b"DefaultRGB".as_slice(), rvb.clone().filter(|_| releve.rvb)),
    ]
    .into_iter()
    .filter_map(|(cle, espace)| espace.map(|e| (cle, e)))
    .collect();
    if !defauts.is_empty() {
        ajouter_aux_ressources(document, &defauts);
    }
    cmjn.is_some()
}

/// Le profil que le PDF déclare déjà (PDF/A, ou PDF/X pour l'impression), s'il convient : sa
/// référence, son nombre de composantes et son nom.
fn profil_existant(document: &Document) -> Option<(ObjectId, i64, String)> {
    let intentions = document
        .catalog()
        .ok()?
        .get(b"OutputIntents")
        .ok()
        .and_then(|i| resoudre(document, i).as_array().ok())?;
    let mut candidats: Vec<(bool, ObjectId, i64, String)> = Vec::new();
    for intention in intentions {
        let Ok(intention) = resoudre(document, intention).as_dict() else {
            continue;
        };
        let Some(id) = intention
            .get(b"DestOutputProfile")
            .ok()
            .and_then(|p| p.as_reference().ok())
        else {
            continue;
        };
        let Ok(flux) = document.get_object(id).and_then(Object::as_stream) else {
            continue;
        };
        let Ok(profil) = flux.decompressed_content() else {
            continue;
        };
        let Some((version, classe, espace)) = icc::entete(&profil) else {
            continue;
        };
        let composantes = match &espace {
            b"RGB " => 3,
            b"CMYK" => 4,
            b"GRAY" => 1,
            _ => continue,
        };
        if version > 4 || !(classe == *b"prtr" || classe == *b"mntr") {
            continue;
        }
        let nom = texte_de(document, intention, b"OutputConditionIdentifier")
            .unwrap_or_else(|| "Custom".to_string());
        let pdfa = nom_dans(intention, b"S") == Some(b"GTS_PDFA1");
        candidats.push((pdfa, id, composantes, nom));
    }
    candidats.sort_by_key(|(pdfa, ..)| !pdfa);
    candidats
        .into_iter()
        .next()
        .map(|(_, id, composantes, nom)| (id, composantes, nom))
}

fn nom_dans<'a>(dictionnaire: &'a Dictionary, cle: &[u8]) -> Option<&'a [u8]> {
    dictionnaire.get(cle).and_then(Object::as_name).ok()
}

/// Les espaces de couleur nommés dans les objets (images, dégradés, ressources…).
fn espaces_utilises(objet: &Object, cmjn: &mut bool, rvb: &mut bool) {
    match objet {
        Object::Name(nom) => match nom.as_slice() {
            b"DeviceCMYK" => *cmjn = true,
            b"DeviceRGB" => *rvb = true,
            _ => {}
        },
        Object::Array(liste) => liste.iter().for_each(|o| espaces_utilises(o, cmjn, rvb)),
        Object::Dictionary(dictionnaire) => {
            for (cle, valeur) in dictionnaire.iter() {
                // L'espace de remplacement d'un profil ICC n'est pas utilisé.
                if cle != b"Alternate" {
                    espaces_utilises(valeur, cmjn, rvb);
                }
            }
        }
        Object::Stream(flux) => espaces_utilises(&Object::Dictionary(flux.dict.clone()), cmjn, rvb),
        _ => {}
    }
}

/// Remplace un espace de couleur `DeviceCMYK` ou `DeviceRGB` par son profil, là où il est écrit :
/// directement, ou comme base d'un espace indexé, d'un motif, ou espace de remplacement d'un ton
/// direct (Separation, DeviceN).
fn remplacer_espace(espace: &mut Object, cmjn: Option<&Object>, rvb: Option<&Object>) {
    match espace {
        Object::Name(nom) => {
            let remplacement = match nom.as_slice() {
                b"DeviceCMYK" => cmjn,
                b"DeviceRGB" => rvb,
                _ => None,
            };
            if let Some(remplacement) = remplacement {
                *espace = remplacement.clone();
            }
        }
        Object::Array(liste) => {
            let sorte = liste
                .first()
                .and_then(|s| s.as_name().ok())
                .map(<[u8]>::to_vec);
            let rangs: &[usize] = match sorte.as_deref() {
                Some(b"Indexed" | b"Pattern") => &[1],
                Some(b"Separation" | b"DeviceN") => &[2],
                _ => &[],
            };
            for &rang in rangs {
                if let Some(element) = liste.get_mut(rang) {
                    remplacer_espace(element, cmjn, rvb);
                }
            }
            if sorte.as_deref() == Some(b"DeviceN")
                && let Some(Object::Dictionary(attributs)) = liste.get_mut(4)
            {
                if let Ok(Object::Dictionary(processus)) = attributs.get_mut(b"Process")
                    && let Ok(espace) = processus.get_mut(b"ColorSpace")
                {
                    remplacer_espace(espace, cmjn, rvb);
                }
                if let Ok(Object::Dictionary(colorants)) = attributs.get_mut(b"Colorants") {
                    for (_, colorant) in colorants.iter_mut() {
                        remplacer_espace(colorant, cmjn, rvb);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Ajoute les espaces par défaut aux ressources des pages, des formulaires PDF, des motifs et des
/// polices Type 3.
fn ajouter_aux_ressources(document: &mut Document, defauts: &[(&[u8], Object)]) {
    let mut a_modifier: Vec<ObjectId> = Vec::new();
    let ajouter = |ressources: &mut Dictionary, a_modifier: &mut Vec<ObjectId>| match ressources
        .get_mut(b"ColorSpace")
    {
        Ok(Object::Dictionary(espaces)) => {
            for (cle, espace) in defauts {
                espaces.set(*cle, espace.clone());
            }
        }
        Ok(Object::Reference(id)) => a_modifier.push(*id),
        _ => {
            let mut espaces = Dictionary::new();
            for (cle, espace) in defauts {
                espaces.set(*cle, espace.clone());
            }
            ressources.set("ColorSpace", espaces);
        }
    };
    let mut ressources_a_part: Vec<ObjectId> = Vec::new();
    for objet in document.objects.values_mut() {
        let dictionnaire = match objet {
            Object::Dictionary(d) => d,
            Object::Stream(flux) => &mut flux.dict,
            _ => continue,
        };
        let porteur = matches!(
            dictionnaire.get(b"Type").and_then(Object::as_name).ok(),
            Some(b"Page")
        ) || matches!(
            dictionnaire.get(b"Subtype").and_then(Object::as_name).ok(),
            Some(b"Form" | b"Type3")
        ) || dictionnaire.has(b"PatternType");
        if !porteur {
            continue;
        }
        match dictionnaire.get_mut(b"Resources") {
            Ok(Object::Dictionary(ressources)) => ajouter(ressources, &mut a_modifier),
            Ok(Object::Reference(id)) => ressources_a_part.push(*id),
            _ => {}
        }
    }
    for id in ressources_a_part {
        if let Some(Object::Dictionary(ressources)) = document.objects.get_mut(&id) {
            ajouter(ressources, &mut a_modifier);
        }
    }
    for id in a_modifier {
        if let Some(Object::Dictionary(espaces)) = document.objects.get_mut(&id) {
            for (cle, espace) in defauts {
                espaces.set(*cle, espace.clone());
            }
        }
    }
}

/// Les tons directs (Separation) de même nom ont tous le même espace de remplacement et la même
/// fonction (exigé par le PDF/A) : ceux du premier rencontré.
fn unifier_separations(document: &mut Document) {
    fn relever(objet: &Object, premiers: &mut HashMap<Vec<u8>, (Object, Object)>) {
        match objet {
            Object::Array(liste) => {
                if liste.len() == 4
                    && liste[0].as_name().ok() == Some(b"Separation")
                    && let Ok(nom) = liste[1].as_name()
                {
                    premiers
                        .entry(nom.to_vec())
                        .or_insert_with(|| (liste[2].clone(), liste[3].clone()));
                }
                liste.iter().for_each(|o| relever(o, premiers));
            }
            Object::Dictionary(dictionnaire) => {
                dictionnaire.iter().for_each(|(_, o)| relever(o, premiers))
            }
            Object::Stream(flux) => flux.dict.iter().for_each(|(_, o)| relever(o, premiers)),
            _ => {}
        }
    }
    fn unifier(objet: &mut Object, premiers: &HashMap<Vec<u8>, (Object, Object)>) {
        match objet {
            Object::Array(liste) => {
                if liste.len() == 4
                    && liste[0].as_name().ok() == Some(b"Separation")
                    && let Some((espace, fonction)) =
                        liste[1].as_name().ok().and_then(|n| premiers.get(n))
                {
                    liste[2] = espace.clone();
                    liste[3] = fonction.clone();
                }
                liste.iter_mut().for_each(|o| unifier(o, premiers));
            }
            Object::Dictionary(dictionnaire) => dictionnaire
                .iter_mut()
                .for_each(|(_, o)| unifier(o, premiers)),
            Object::Stream(flux) => flux.dict.iter_mut().for_each(|(_, o)| unifier(o, premiers)),
            _ => {}
        }
    }
    let mut premiers = HashMap::new();
    for objet in document.objects.values() {
        relever(objet, &mut premiers);
    }
    if premiers.is_empty() {
        return;
    }
    for objet in document.objects.values_mut() {
        unifier(objet, &premiers);
    }
}

// ------------------------------------------------------------------------------- Métadonnées

/// Une date, à la seconde, et son décalage horaire en minutes (`None` : temps universel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Date {
    annee: i64,
    mois: u32,
    jour: u32,
    heure: u32,
    minute: u32,
    seconde: u32,
    decalage: Option<i32>,
}

impl Date {
    /// Maintenant, en temps universel.
    fn maintenant() -> Date {
        let secondes = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Date::depuis_epoque(secondes)
    }

    fn depuis_epoque(secondes: i64) -> Date {
        let (jours, reste) = (secondes.div_euclid(86_400), secondes.rem_euclid(86_400));
        // Jours depuis 1970 vers la date civile (algorithme de Howard Hinnant).
        let z = jours + 719_468;
        let ere = z.div_euclid(146_097);
        let jour_ere = z.rem_euclid(146_097);
        let annee_ere =
            (jour_ere - jour_ere / 1_460 + jour_ere / 36_524 - jour_ere / 146_096) / 365;
        let jour_annee = jour_ere - (365 * annee_ere + annee_ere / 4 - annee_ere / 100);
        let mp = (5 * jour_annee + 2) / 153;
        let jour = (jour_annee - (153 * mp + 2) / 5 + 1) as u32;
        let mois = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let annee = annee_ere + ere * 400 + i64::from(mois <= 2);
        Date {
            annee,
            mois,
            jour,
            heure: (reste / 3_600) as u32,
            minute: (reste % 3_600 / 60) as u32,
            seconde: (reste % 60) as u32,
            decalage: None,
        }
    }

    /// Une date des informations du document (« D:20261129103000+01'00' »), lue avec indulgence.
    fn lire(texte: &str) -> Option<Date> {
        let texte = texte.trim().trim_start_matches("D:");
        let chiffres: String = texte.chars().take_while(char::is_ascii_digit).collect();
        if chiffres.len() < 4 {
            return None;
        }
        let partie = |debut: usize, defaut: u32| -> u32 {
            chiffres
                .get(debut..debut + 2)
                .and_then(|p| p.parse().ok())
                .unwrap_or(defaut)
        };
        let date = Date {
            annee: chiffres[..4].parse().ok()?,
            mois: partie(4, 1),
            jour: partie(6, 1),
            heure: partie(8, 0),
            minute: partie(10, 0),
            seconde: partie(12, 0),
            decalage: None,
        };
        if !(1..=12).contains(&date.mois)
            || !(1..=31).contains(&date.jour)
            || date.heure > 23
            || date.minute > 59
            || date.seconde > 59
        {
            return None;
        }
        let reste = &texte[chiffres.len()..];
        let decalage = match reste.chars().next() {
            Some(signe @ ('+' | '-')) => {
                let nombres: Vec<i32> = reste[1..]
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|p| !p.is_empty())
                    .filter_map(|p| p.parse().ok())
                    .collect();
                let minutes = nombres.first().copied().unwrap_or(0) * 60
                    + nombres.get(1).copied().unwrap_or(0);
                (minutes <= 14 * 60).then_some(if signe == '-' { -minutes } else { minutes })
            }
            _ => None,
        };
        Some(Date {
            decalage: decalage.filter(|d| *d != 0),
            ..date
        })
    }

    fn pdf(&self) -> String {
        let zone = match self.decalage {
            None => "Z".to_string(),
            Some(d) => format!(
                "{}{:02}'{:02}'",
                if d < 0 { '-' } else { '+' },
                d.abs() / 60,
                d.abs() % 60
            ),
        };
        format!(
            "D:{:04}{:02}{:02}{:02}{:02}{:02}{zone}",
            self.annee, self.mois, self.jour, self.heure, self.minute, self.seconde
        )
    }

    fn xmp(&self) -> String {
        let zone = match self.decalage {
            None => "Z".to_string(),
            Some(d) => format!(
                "{}{:02}:{:02}",
                if d < 0 { '-' } else { '+' },
                d.abs() / 60,
                d.abs() % 60
            ),
        };
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{zone}",
            self.annee, self.mois, self.jour, self.heure, self.minute, self.seconde
        )
    }
}

fn echapper_xml(texte: &str) -> String {
    texte
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Les métadonnées XMP du PDF/A et les informations du document, qui disent la même chose ; la
/// version du PDF, son identifiant et les octets de son en-tête.
fn metadonnees(document: &mut Document, partie: u8, octets: &[u8]) {
    let informations = document
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|i| resoudre(document, i).as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let champ = |cle: &[u8]| texte_de(document, &informations, cle);
    let (titre, auteur, sujet, mots_cles, createur) = (
        champ(b"Title"),
        champ(b"Author"),
        champ(b"Subject"),
        champ(b"Keywords"),
        champ(b"Creator"),
    );
    let creation = champ(b"CreationDate").and_then(|d| Date::lire(&d));
    let maintenant = Date::maintenant();

    let mut info = Dictionary::new();
    let mut proprietes = String::new();
    if let Some(titre) = &titre {
        info.set("Title", texte_pdf(titre));
        proprietes.push_str(&format!(
            "   <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n",
            echapper_xml(titre)
        ));
    }
    if let Some(auteur) = &auteur {
        info.set("Author", texte_pdf(auteur));
        proprietes.push_str(&format!(
            "   <dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>\n",
            echapper_xml(auteur)
        ));
    }
    if let Some(sujet) = &sujet {
        info.set("Subject", texte_pdf(sujet));
        proprietes.push_str(&format!(
            "   <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>\n",
            echapper_xml(sujet)
        ));
    }
    if let Some(mots_cles) = &mots_cles {
        info.set("Keywords", texte_pdf(mots_cles));
        proprietes.push_str(&format!(
            "   <pdf:Keywords>{}</pdf:Keywords>\n",
            echapper_xml(mots_cles)
        ));
    }
    if let Some(createur) = &createur {
        info.set("Creator", texte_pdf(createur));
        proprietes.push_str(&format!(
            "   <xmp:CreatorTool>{}</xmp:CreatorTool>\n",
            echapper_xml(createur)
        ));
    }
    info.set("Producer", texte_pdf(PRODUCTEUR));
    proprietes.push_str(&format!(
        "   <pdf:Producer>{}</pdf:Producer>\n",
        echapper_xml(PRODUCTEUR)
    ));
    if let Some(creation) = creation {
        info.set("CreationDate", Object::string_literal(creation.pdf()));
        proprietes.push_str(&format!(
            "   <xmp:CreateDate>{}</xmp:CreateDate>\n",
            creation.xmp()
        ));
    }
    info.set("ModDate", Object::string_literal(maintenant.pdf()));
    proprietes.push_str(&format!(
        "   <xmp:ModifyDate>{}</xmp:ModifyDate>\n",
        maintenant.xmp()
    ));
    proprietes.push_str(&format!(
        "   <xmp:MetadataDate>{}</xmp:MetadataDate>\n",
        maintenant.xmp()
    ));

    // Identifiant : le premier, permanent, est gardé ; le second est celui de cette version.
    let mut empreinte = Sha256::new();
    empreinte.update(octets);
    empreinte.update(maintenant.xmp().as_bytes());
    let empreinte = empreinte.finalize();
    let nouveau = empreinte[..16].to_vec();
    let permanent = match document
        .trailer
        .get(b"ID")
        .ok()
        .and_then(|i| i.as_array().ok())
        .and_then(|i| i.first())
    {
        Some(Object::String(octets, _)) if octets.len() >= 16 => octets[..16].to_vec(),
        _ => nouveau.clone(),
    };
    let uuid = |octets: &[u8]| {
        let hexa: String = octets.iter().take(16).map(|o| format!("{o:02x}")).collect();
        format!(
            "uuid:{}-{}-{}-{}-{}",
            &hexa[..8],
            &hexa[8..12],
            &hexa[12..16],
            &hexa[16..20],
            &hexa[20..32]
        )
    };
    proprietes.push_str(&format!(
        "   <xmpMM:DocumentID>{}</xmpMM:DocumentID>\n",
        uuid(&permanent)
    ));
    proprietes.push_str(&format!(
        "   <xmpMM:InstanceID>{}</xmpMM:InstanceID>\n",
        uuid(&nouveau)
    ));

    let xmp = format!(
        "<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n \
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n  \
         <rdf:Description rdf:about=\"\"\n    \
         xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\"\n    \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n    \
         xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n    \
         xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"\n    \
         xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\">\n   \
         <pdfaid:part>{partie}</pdfaid:part>\n   \
         <pdfaid:conformance>B</pdfaid:conformance>\n   \
         <dc:format>application/pdf</dc:format>\n\
         {proprietes}  \
         </rdf:Description>\n \
         </rdf:RDF>\n\
         </x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    );
    let flux = Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        xmp.into_bytes(),
    )
    .with_compression(false);
    let flux = document.add_object(flux);
    if let Ok(catalogue) = document.catalog_mut() {
        catalogue.set("Metadata", flux);
    }
    let info = document.add_object(info);
    document.trailer.set("Info", info);
    document.trailer.set(
        "ID",
        vec![
            Object::String(permanent, StringFormat::Hexadecimal),
            Object::String(nouveau, StringFormat::Hexadecimal),
        ],
    );
    document.version = "1.7".to_string();
    document.binary_mark = vec![0xE2, 0xE3, 0xCF, 0xD3];
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::police;

    fn nombres_entiers(valeurs: &[i64]) -> Object {
        Object::Array(valeurs.iter().map(|v| Object::Integer(*v)).collect())
    }

    /// Un PDF d'essai d'une page A4 : son contenu, ses ressources, ses annotations ; le catalogue et
    /// les informations du document reçoivent en plus ce qui est donné.
    fn pdf_essai(
        mut document: Document,
        contenu: &str,
        ressources: Dictionary,
        annotations: Vec<Dictionary>,
        catalogue: Dictionary,
        informations: Option<Dictionary>,
    ) -> Vec<u8> {
        let arbre = document.new_object_id();
        let flux = document.add_object(Stream::new(dictionary! {}, contenu.as_bytes().to_vec()));
        let annotations: Vec<Object> = annotations
            .into_iter()
            .map(|a| Object::Reference(document.add_object(a)))
            .collect();
        let mut page = dictionary! {
            "Type" => "Page", "Parent" => arbre, "Contents" => flux, "Resources" => ressources,
            "MediaBox" => nombres_entiers(&[0, 0, 595, 842]),
        };
        if !annotations.is_empty() {
            page.set("Annots", annotations);
        }
        let page = document.add_object(page);
        document.objects.insert(
            arbre,
            Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1 }),
        );
        let mut racine = dictionary! { "Type" => "Catalog", "Pages" => arbre };
        for (cle, valeur) in catalogue.iter() {
            racine.set(cle.clone(), valeur.clone());
        }
        let racine = document.add_object(racine);
        document.trailer.set("Root", racine);
        if let Some(informations) = informations {
            let informations = document.add_object(informations);
            document.trailer.set("Info", informations);
        }
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// Un PDF qui a presque tout ce que le PDF/A refuse : polices non incorporées (Helvetica, et
    /// Arial gras en TrueType), couleurs CMJN, image interpolée, fonction de transfert, script à
    /// l'ouverture, lien qui lance un programme, son, note cachée, rectangle sans apparence, pièce
    /// jointe, calque sans nom.
    fn pdf_complet() -> Vec<u8> {
        let mut document = Document::with_version("1.4");
        let image = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 1,
                "ColorSpace" => "DeviceCMYK", "BitsPerComponent" => 8, "Interpolate" => true,
            },
            vec![0, 255, 255, 0, 255, 0, 255, 0],
        );
        let image = document.add_object(image);
        let ressources = dictionary! {
            "Font" => dictionary! {
                "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" },
                "F2" => dictionary! {
                    "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "Arial,Bold",
                    "Encoding" => "WinAnsiEncoding",
                    "FontDescriptor" => dictionary! {
                        "Type" => "FontDescriptor", "FontName" => "Arial,Bold", "Flags" => 32,
                        "FontBBox" => nombres_entiers(&[-628, -376, 2000, 1010]), "ItalicAngle" => 0,
                        "Ascent" => 905, "Descent" => -212, "CapHeight" => 716, "StemV" => 153,
                    },
                },
            },
            "ExtGState" => dictionary! { "GS1" => dictionary! { "Type" => "ExtGState", "TR" => "Identity", "OP" => true, "OPM" => 1 } },
            "XObject" => dictionary! { "Im1" => image },
            "Properties" => dictionary! {},
        };
        let contenu = format!(
            "BT /F1 12 Tf 72 760 Td {} Tj ET\nBT /F2 14 Tf 72 730 Td (Total : 1 250 EUR) Tj ET\n\
             /GS1 gs 0 0 0 1 k 72 700 100 20 re f\nq 40 0 0 20 300 700 cm /Im1 Do Q\n",
            police::chaine("Contrat de location : été, à régler")
        );
        let annotations = vec![
            dictionary! {
                "Type" => "Annot", "Subtype" => "Square", "Rect" => nombres_entiers(&[72, 600, 200, 650]),
                "C" => nombres_entiers(&[1, 0, 0]), "Contents" => "Rectangle sans apparence",
            },
            dictionary! { "Type" => "Annot", "Subtype" => "Sound", "Rect" => nombres_entiers(&[72, 550, 92, 570]) },
            dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => nombres_entiers(&[300, 550, 320, 570]), "F" => 2 },
            dictionary! {
                "Type" => "Annot", "Subtype" => "Link", "Rect" => nombres_entiers(&[72, 500, 200, 520]),
                "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://exemple.fr") },
            },
            dictionary! {
                "Type" => "Annot", "Subtype" => "Link", "Rect" => nombres_entiers(&[72, 470, 200, 490]),
                "A" => dictionary! { "S" => "Launch", "F" => Object::string_literal("calc.exe") },
            },
        ];
        let calque = document.add_object(
            dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Brouillon") },
        );
        let piece = document.add_object(Stream::new(
            dictionary! { "Type" => "EmbeddedFile" },
            b"<facture/>".to_vec(),
        ));
        let catalogue = dictionary! {
            "OpenAction" => dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("app.alert('Bonjour')") },
            "Names" => dictionary! {
                "JavaScript" => dictionary! { "Names" => vec![
                    Object::string_literal("ouverture"),
                    Object::Dictionary(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("1") }),
                ] },
                "EmbeddedFiles" => dictionary! { "Names" => vec![
                    Object::string_literal("facture.xml"),
                    Object::Dictionary(dictionary! {
                        "Type" => "Filespec", "F" => Object::string_literal("facture.xml"),
                        "EF" => dictionary! { "F" => piece },
                    }),
                ] },
            },
            "OCProperties" => dictionary! {
                "OCGs" => vec![Object::Reference(calque)],
                "D" => dictionary! { "AS" => vec![], "Order" => vec![] },
            },
        };
        let informations = dictionary! {
            "Title" => texte_pdf("Contrat de location – été"),
            "Author" => texte_pdf("Eau sèche"),
            "CreationDate" => Object::string_literal("D:20261128093000+01'00'"),
            "Trapped" => "False",
        };
        pdf_essai(
            document,
            &contenu,
            ressources,
            annotations,
            catalogue,
            Some(informations),
        )
    }

    fn relire(octets: &[u8]) -> Document {
        Document::load_mem(octets).unwrap()
    }

    fn police_de<'a>(document: &'a Document, page: &'a Dictionary, nom: &[u8]) -> &'a Dictionary {
        let ressources = pdf::dictionnaire(document, page, b"Resources").unwrap();
        let polices = pdf::dictionnaire(document, ressources, b"Font").unwrap();
        resoudre(document, polices.get(nom).unwrap())
            .as_dict()
            .unwrap()
    }

    #[test]
    fn polices_standard_reconnues() {
        use StandardFont::*;
        let cas: [(&str, bool, Option<&str>); 12] = [
            ("Helvetica", false, Some("Helvetica")),
            ("Arial,Bold", false, Some("Helvetica-Bold")),
            ("ABCDEF+ArialMT", false, Some("Helvetica")),
            ("Arial-BoldItalicMT", false, Some("Helvetica-BoldOblique")),
            ("Arial", true, Some("Helvetica-Bold")),
            (
                "TimesNewRomanPS-BoldItalicMT",
                false,
                Some("Times-BoldItalic"),
            ),
            ("Times-Roman", false, Some("Times-Roman")),
            ("CourierNewPSMT", false, Some("Courier")),
            ("Symbol", false, Some("Symbol")),
            ("ZapfDingbats", false, Some("ZapfDingbats")),
            ("Calibri", false, None),
            ("ArialNarrow", false, None),
        ];
        for (nom, gras, attendu) in cas {
            assert_eq!(
                police_standard(nom, gras, false).map(|p| p.postscript_name()),
                attendu,
                "{nom}"
            );
        }
        assert_eq!(sans_prefixe("ABCDEF+Arial"), "Arial");
        assert_eq!(sans_prefixe("Abc+Arial"), "Abc+Arial");
        let _ = Helvetica;
    }

    #[test]
    fn programmes_des_polices_standard() {
        for police in [
            StandardFont::Helvetica,
            StandardFont::HelveticaBold,
            StandardFont::TimesRoman,
            StandardFont::CourierOblique,
        ] {
            let programme = programme(police).unwrap();
            // Tout le codage des logiciels de bureau (accents, euro, guillemets…).
            for nom in codages::WIN_ANSI.iter().filter(|n| !n.is_empty()) {
                assert!(programme.largeurs.contains_key(*nom), "{police:?} : {nom}");
            }
            assert_eq!(programme.codage_propre[32], "space");
        }
        // Les mêmes largeurs que les mesures publiées d'Helvetica.
        let helvetica = programme(StandardFont::Helvetica).unwrap();
        for code in 32u8..127 {
            let nom = codages::WIN_ANSI[usize::from(code)];
            assert_eq!(
                helvetica.largeurs.get(nom).copied(),
                police::largeur_standard("Helvetica", code),
                "{nom}"
            );
        }
        // Symbol et ZapfDingbats : tous les glyphes de leur codage.
        for (police, table) in [
            (StandardFont::Symbol, &codages::SYMBOL),
            (StandardFont::ZapfDingBats, &codages::ZAPF_DINGBATS),
        ] {
            let programme = programme(police).unwrap();
            assert!(
                table
                    .iter()
                    .filter(|n| !n.is_empty())
                    .all(|n| programme.largeurs.contains_key(*n))
            );
        }
        assert_eq!(
            differences(&["".into(), "a".into(), "b".into(), "".into(), "c".into()]),
            Object::Array(vec![1.into(), "a".into(), "b".into(), 4.into(), "c".into()])
        );
    }

    #[test]
    fn dates_du_document() {
        let date = Date::lire("D:20261128093000+01'00'").unwrap();
        assert_eq!(date.pdf(), "D:20261128093000+01'00'");
        assert_eq!(date.xmp(), "2026-11-28T09:30:00+01:00");
        let ouest = Date::lire("D:20260105231500-05'30").unwrap();
        assert_eq!(ouest.xmp(), "2026-01-05T23:15:00-05:30");
        // Sans heure ni fuseau : minuit, temps universel.
        assert_eq!(Date::lire("D:2026").unwrap().pdf(), "D:20260101000000Z");
        assert_eq!(
            Date::lire("D:20261128093000Z").unwrap().xmp(),
            "2026-11-28T09:30:00Z"
        );
        assert_eq!(Date::lire("hier"), None);
        assert_eq!(Date::lire("D:20261328"), None);
        assert_eq!(Date::depuis_epoque(0).xmp(), "1970-01-01T00:00:00Z");
        assert_eq!(
            Date::depuis_epoque(1_795_867_200).xmp(),
            "2026-11-28T12:00:00Z"
        );
        assert_eq!(
            Date::depuis_epoque(951_782_400).xmp(),
            "2000-02-29T00:00:00Z"
        );
    }

    #[test]
    fn met_un_pdf_aux_regles_du_pdf_a_2b() {
        let (octets, examen) = convertir(
            Arc::new(pdf_complet()),
            "Contrat.pdf",
            OptionsPdfa::default(),
        )
        .unwrap();
        assert_eq!(examen.norme, "PDF/A-2b");
        assert_eq!(examen.polices_incorporees, ["Arial Bold", "Helvetica"]);
        assert!(examen.polices_absentes.is_empty() && examen.pages_en_image.is_empty());
        assert_eq!(examen.pieces_jointes, ["facture.xml"]);
        assert!(!examen.pieces_jointes_gardees);
        // Le script d'ouverture, celui du document et le lien qui lance un programme.
        assert_eq!(examen.actions_retirees, 3);
        // Le son ; la note cachée ne se voyait pas.
        assert_eq!(examen.annotations_retirees, 1);
        assert!(examen.couleurs_cmjn);

        let document = relire(&octets);
        assert!(octets.starts_with(b"%PDF-1.7\n%"));
        assert!(octets[10..14].iter().all(|o| *o >= 128));
        let catalogue = document.catalog().unwrap();
        for cle in [b"OpenAction".as_slice(), b"Names"] {
            assert!(!catalogue.has(cle), "{}", String::from_utf8_lossy(cle));
        }
        // Métadonnées XMP, accordées aux informations du document.
        let xmp = resoudre(&document, catalogue.get(b"Metadata").unwrap())
            .as_stream()
            .unwrap();
        assert!(!xmp.dict.has(b"Filter"));
        let xmp = String::from_utf8(xmp.content.clone()).unwrap();
        for attendu in [
            "<pdfaid:part>2</pdfaid:part>",
            "<pdfaid:conformance>B</pdfaid:conformance>",
            "<rdf:li xml:lang=\"x-default\">Contrat de location – été</rdf:li>",
            "<rdf:li>Eau sèche</rdf:li>",
            "<xmp:CreateDate>2026-11-28T09:30:00+01:00</xmp:CreateDate>",
            "<pdf:Producer>Automat-PDF",
        ] {
            assert!(xmp.contains(attendu), "{attendu}\n{xmp}");
        }
        let informations = resoudre(&document, document.trailer.get(b"Info").unwrap())
            .as_dict()
            .unwrap();
        assert_eq!(
            texte_de(&document, informations, b"Title").as_deref(),
            Some("Contrat de location – été")
        );
        assert!(!informations.has(b"Trapped"));
        assert_eq!(
            document
                .trailer
                .get(b"ID")
                .unwrap()
                .as_array()
                .unwrap()
                .len(),
            2
        );
        // Le profil sRGB du document.
        let intention = catalogue.get(b"OutputIntents").unwrap().as_array().unwrap();
        let intention = resoudre(&document, &intention[0]).as_dict().unwrap();
        assert_eq!(
            intention.get(b"S").unwrap().as_name().unwrap(),
            b"GTS_PDFA1"
        );
        let profil = resoudre(&document, intention.get(b"DestOutputProfile").unwrap())
            .as_stream()
            .unwrap();
        assert_eq!(profil.dict.get(b"N").unwrap().as_i64().unwrap(), 3);
        // Le calque a un nom, sans réglage automatique.
        let calques = pdf::dictionnaire(&document, catalogue, b"OCProperties").unwrap();
        let defaut = pdf::dictionnaire(&document, calques, b"D").unwrap();
        assert!(defaut.has(b"Name") && !defaut.has(b"AS"));
        assert_eq!(defaut.get(b"Order").unwrap().as_array().unwrap().len(), 1);

        let page = document
            .get_dictionary(*document.get_pages().get(&1).unwrap())
            .unwrap();
        // Les polices incorporées depuis les polices standard, avec leurs largeurs.
        let helvetica = police_de(&document, page, b"F1");
        assert_eq!(
            helvetica.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Type1"
        );
        let descripteur = pdf::dictionnaire(&document, helvetica, b"FontDescriptor").unwrap();
        let programme = resoudre(&document, descripteur.get(b"FontFile3").unwrap())
            .as_stream()
            .unwrap();
        assert_eq!(
            programme.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"Type1C"
        );
        let largeurs = helvetica.get(b"Widths").unwrap().as_array().unwrap();
        assert_eq!(largeurs.len(), 256);
        assert_eq!(largeurs[usize::from(b'a')], Object::Integer(556));
        let arial = police_de(&document, page, b"F2");
        assert_eq!(
            arial.get(b"BaseFont").unwrap().as_name().unwrap(),
            b"Helvetica-Bold"
        );
        assert_eq!(arial.get(b"Subtype").unwrap().as_name().unwrap(), b"Type1");
        // Les couleurs CMJN : un profil dans l'image, un espace par défaut pour le contenu.
        let ressources = pdf::dictionnaire(&document, page, b"Resources").unwrap();
        let espaces = pdf::dictionnaire(&document, ressources, b"ColorSpace").unwrap();
        assert!(espaces.has(b"DefaultCMYK"));
        let images = pdf::dictionnaire(&document, ressources, b"XObject").unwrap();
        let image = resoudre(&document, images.get(b"Im1").unwrap())
            .as_stream()
            .unwrap();
        assert!(!image.dict.has(b"Interpolate"));
        let espace = resoudre(&document, image.dict.get(b"ColorSpace").unwrap())
            .as_array()
            .unwrap();
        assert_eq!(espace[0].as_name().unwrap(), b"ICCBased");
        let etats = pdf::dictionnaire(&document, ressources, b"ExtGState").unwrap();
        let etat = resoudre(&document, etats.get(b"GS1").unwrap())
            .as_dict()
            .unwrap();
        assert!(!etat.has(b"TR"));
        assert_eq!(etat.get(b"OPM").unwrap().as_i64().unwrap(), 0);
        // Les annotations : le rectangle a son apparence, les liens sont imprimés, celui qui
        // lançait un programme n'a plus d'action ; le son et la note cachée sont partis.
        let annotations: Vec<&Dictionary> = page
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|a| resoudre(&document, a).as_dict().unwrap())
            .collect();
        let sortes: Vec<&[u8]> = annotations
            .iter()
            .map(|a| a.get(b"Subtype").unwrap().as_name().unwrap())
            .collect();
        assert_eq!(sortes, [b"Square".as_slice(), b"Link", b"Link"]);
        assert!(
            annotations
                .iter()
                .all(|a| a.get(b"F").unwrap().as_i64().unwrap() == 4)
        );
        let apparence = pdf::dictionnaire(&document, annotations[0], b"AP").unwrap();
        let dessin = resoudre(&document, apparence.get(b"N").unwrap())
            .as_stream()
            .unwrap();
        let dessin = String::from_utf8(dessin.decompressed_content().unwrap()).unwrap();
        assert!(
            dessin.contains("1.000 0.000 0.000 RG") && dessin.contains(" re S"),
            "{dessin}"
        );
        assert!(annotations[1].has(b"A") && !annotations[2].has(b"A"));
    }

    #[test]
    fn garde_les_pieces_jointes_en_pdf_a_3b() {
        let options = OptionsPdfa {
            garder_pieces_jointes: true,
        };
        let (octets, examen) = convertir(Arc::new(pdf_complet()), "Contrat.pdf", options).unwrap();
        assert_eq!(examen.norme, "PDF/A-3b");
        assert!(examen.pieces_jointes_gardees);
        let document = relire(&octets);
        let catalogue = document.catalog().unwrap();
        let associes = catalogue.get(b"AF").unwrap().as_array().unwrap();
        assert_eq!(associes.len(), 1);
        let specification = resoudre(&document, &associes[0]).as_dict().unwrap();
        assert_eq!(
            specification
                .get(b"AFRelationship")
                .unwrap()
                .as_name()
                .unwrap(),
            b"Unspecified"
        );
        assert!(specification.has(b"UF"));
        let fichiers = pdf::dictionnaire(&document, specification, b"EF").unwrap();
        let fichier = resoudre(&document, fichiers.get(b"F").unwrap())
            .as_stream()
            .unwrap();
        assert_eq!(
            fichier.dict.get(b"Subtype").unwrap().as_name().unwrap(),
            b"text/xml"
        );
        assert!(
            pdf::dictionnaire(&document, &fichier.dict, b"Params")
                .unwrap()
                .has(b"ModDate")
        );
        let xmp = resoudre(&document, catalogue.get(b"Metadata").unwrap())
            .as_stream()
            .unwrap();
        assert!(String::from_utf8_lossy(&xmp.content).contains("<pdfaid:part>3</pdfaid:part>"));
        // Sans pièce jointe, le PDF reste en PDF/A-2b.
        let (_, examen) = convertir(
            Arc::new(crate::essais::pdf_herite(1, "Rien")),
            "r.pdf",
            options,
        )
        .unwrap();
        assert_eq!(examen.norme, "PDF/A-2b");
    }

    /// Une page en « Calibri » (TrueType, non incorporée), visible ou invisible (texte reconnu).
    fn pdf_calibri(mode: u8) -> Vec<u8> {
        let ressources = dictionary! {
            "Font" => dictionary! {
                "F1" => dictionary! {
                    "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "Calibri",
                    "Encoding" => "WinAnsiEncoding", "FirstChar" => 32, "LastChar" => 126,
                    "Widths" => Object::Array((32..127).map(|_| Object::Integer(500)).collect()),
                    "FontDescriptor" => dictionary! {
                        "Type" => "FontDescriptor", "FontName" => "Calibri", "Flags" => 32,
                        "FontBBox" => nombres_entiers(&[-503, -312, 1240, 1026]), "ItalicAngle" => 0,
                        "Ascent" => 750, "Descent" => -250, "CapHeight" => 632, "StemV" => 80,
                    },
                },
            },
        };
        let contenu =
            format!("BT {mode} Tr /F1 24 Tf 72 720 Td (Facture 2026-118 du 28 novembre) Tj ET");
        pdf_essai(
            Document::with_version("1.4"),
            &contenu,
            ressources,
            Vec::new(),
            Dictionary::new(),
            None,
        )
    }

    #[test]
    fn une_police_introuvable_met_sa_page_en_image() {
        let source = Arc::new(pdf_calibri(0));
        let examen = examiner(source.clone(), "Facture.pdf", OptionsPdfa::default()).unwrap();
        assert_eq!(examen.polices_absentes, ["Calibri"]);
        assert_eq!(examen.pages_en_image, [1]);
        let (octets, _) = convertir(source, "Facture.pdf", OptionsPdfa::default()).unwrap();
        let document = relire(&octets);
        let page = document
            .get_dictionary(*document.get_pages().get(&1).unwrap())
            .unwrap();
        let ressources = pdf::dictionnaire(&document, page, b"Resources").unwrap();
        assert!(pdf::dictionnaire(&document, ressources, b"XObject").is_some());
        // Calibri n'est plus là ; le texte, posé invisible, se lit encore.
        assert!(!String::from_utf8_lossy(&octets).contains("/Calibri"));
        let textes = texte::textes(Arc::new(octets), "Facture.pdf").unwrap();
        assert!(
            textes[0].contains("Facture 2026-118 du 28 novembre"),
            "{textes:?}"
        );
    }

    #[test]
    fn un_texte_invisible_n_a_pas_besoin_de_sa_police() {
        let examen =
            examiner(Arc::new(pdf_calibri(3)), "Scan.pdf", OptionsPdfa::default()).unwrap();
        assert!(examen.pages_en_image.is_empty() && examen.polices_absentes.is_empty());
    }

    /// Le PDF chiffré sans mot de passe d'ouverture : il ne fait qu'interdire la copie.
    fn avec_restrictions(octets: &[u8]) -> Vec<u8> {
        use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
        use lopdf::{EncryptionState, EncryptionVersion, Permissions};
        let mut document = Document::load_mem(octets).unwrap();
        let filtre: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let version = EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: std::collections::BTreeMap::from([(b"StdCF".to_vec(), filtre)]),
            file_encryption_key: &[7u8; 32],
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: "proprietaire",
            user_password: "",
            permissions: Permissions::PRINTABLE,
        };
        document
            .encrypt(&EncryptionState::try_from(version).unwrap())
            .unwrap();
        let mut sortie = Vec::new();
        document.save_to(&mut sortie).unwrap();
        sortie
    }

    /// Une image écrite dans le contenu même, interpolée.
    fn pdf_image_en_ligne() -> Vec<u8> {
        pdf_essai(
            Document::with_version("1.4"),
            "q 100 0 0 50 72 700 cm BI /W 2 /H 1 /CS /RGB /BPC 8 /I true ID abcdef EI Q",
            Dictionary::new(),
            Vec::new(),
            Dictionary::new(),
            None,
        )
    }

    #[test]
    fn retire_les_restrictions_et_l_interpolation() {
        let source = avec_restrictions(&crate::essais::pdf_herite(2, "Restreint"));
        assert!(Document::load_mem(&source).unwrap().was_encrypted());
        let (octets, examen) =
            convertir(Arc::new(source), "r.pdf", OptionsPdfa::default()).unwrap();
        assert!(examen.restrictions_retirees);
        let document = relire(&octets);
        assert!(!document.trailer.has(b"Encrypt") && !document.was_encrypted());
        let textes = texte::textes(Arc::new(octets), "r.pdf").unwrap();
        assert!(textes[1].contains("Restreint 2"), "{textes:?}");

        let (octets, _) = convertir(
            Arc::new(pdf_image_en_ligne()),
            "i.pdf",
            OptionsPdfa::default(),
        )
        .unwrap();
        let document = relire(&octets);
        let page = document
            .get_dictionary(*document.get_pages().get(&1).unwrap())
            .unwrap();
        let contenu =
            String::from_utf8_lossy(&pdf::contenu_page(&document, page).unwrap()).into_owned();
        assert!(
            contenu.contains("BI") && !contenu.contains("/I true"),
            "{contenu}"
        );
    }

    #[test]
    fn dit_ce_que_le_pdf_declare_deja() {
        let (octets, _) = convertir(
            Arc::new(crate::essais::pdf_herite(1, "A")),
            "a.pdf",
            OptionsPdfa::default(),
        )
        .unwrap();
        let examen = examiner(Arc::new(octets), "a.pdf", OptionsPdfa::default()).unwrap();
        assert_eq!(examen.declare.as_deref(), Some("PDF/A-2b"));
        assert_eq!(examen.polices_incorporees, Vec::<String>::new());
    }

    /// Les PDF d'essai, convertis, passent veraPDF (le validateur de référence, installé à part :
    /// `~/.local/share/automat-pdf-compilation/verapdf-valider`, ou `AUTOMAT_VERAPDF`).
    #[test]
    #[ignore]
    fn valides_pour_verapdf() {
        let verapdf = std::env::var("AUTOMAT_VERAPDF").unwrap_or_else(|_| {
            format!(
                "{}/.local/share/automat-pdf-compilation/verapdf-valider",
                std::env::var("HOME").unwrap_or_default()
            )
        });
        if !std::path::Path::new(&verapdf).exists() {
            eprintln!("veraPDF absent : {verapdf}");
            return;
        }
        let garder = OptionsPdfa {
            garder_pieces_jointes: true,
        };
        let essais: Vec<(&str, Vec<u8>, OptionsPdfa, &str)> = vec![
            (
                "complet-2b.pdf",
                pdf_complet(),
                OptionsPdfa::default(),
                "2b",
            ),
            ("complet-3b.pdf", pdf_complet(), garder, "3b"),
            ("calibri.pdf", pdf_calibri(0), OptionsPdfa::default(), "2b"),
            (
                "calibri-invisible.pdf",
                pdf_calibri(3),
                OptionsPdfa::default(),
                "2b",
            ),
            (
                "formulaire.pdf",
                crate::essais::pdf_formulaire(),
                OptionsPdfa::default(),
                "2b",
            ),
            (
                "lien.pdf",
                crate::essais::pdf_avec_lien(3, "Lien"),
                OptionsPdfa::default(),
                "2b",
            ),
            (
                "scan.pdf",
                crate::essais::scan("Scan"),
                OptionsPdfa::default(),
                "2b",
            ),
            (
                "restrictions.pdf",
                avec_restrictions(&crate::essais::pdf_herite(2, "Restreint")),
                OptionsPdfa::default(),
                "2b",
            ),
            (
                "image-en-ligne.pdf",
                pdf_image_en_ligne(),
                OptionsPdfa::default(),
                "2b",
            ),
        ];
        for (nom, source, options, niveau) in essais {
            let (octets, _) = convertir(Arc::new(source), nom, options).unwrap();
            let chemin = crate::essais::fichier_temporaire("pdfa", nom, &octets);
            let sortie = std::process::Command::new(&verapdf)
                .args(["-f", niveau, "--format", "text", &chemin])
                .output()
                .unwrap();
            let rapport = String::from_utf8_lossy(&sortie.stdout);
            assert!(rapport.starts_with("PASS"), "{nom} : {rapport}");
        }
    }

    /// Convertit chaque PDF du dossier `AUTOMAT_PDFA_CORPUS` dans son sous-dossier `pdfa` (essai à
    /// la demande, suivi de veraPDF).
    #[test]
    #[ignore]
    fn corpus() {
        let Ok(dossier) = std::env::var("AUTOMAT_PDFA_CORPUS") else {
            return;
        };
        let sortie = std::path::Path::new(&dossier).join("pdfa");
        std::fs::create_dir_all(&sortie).unwrap();
        let mut fichiers: Vec<_> = std::fs::read_dir(&dossier)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "pdf"))
            .collect();
        fichiers.sort();
        for chemin in fichiers {
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            let octets = Arc::new(std::fs::read(&chemin).unwrap());
            let debut = std::time::Instant::now();
            match convertir(octets, &nom, OptionsPdfa::default()) {
                Ok((pdf, examen)) => {
                    std::fs::write(sortie.join(&nom), pdf).unwrap();
                    println!("{nom} ({:?}) : {examen:?}", debut.elapsed());
                }
                Err(erreur) => println!("{nom} : ERREUR {}", erreur.message),
            }
        }
    }
}
