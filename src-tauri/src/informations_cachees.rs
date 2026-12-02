//! Les informations cachées d'un PDF : ce qu'il garde en plus de ce que montrent ses pages
//! (informations du document et métadonnées, pièces jointes, scripts et actions automatiques,
//! calques masqués, données privées des logiciels, commentaires, liens vers des sites, signets,
//! anciennes versions). L'inventaire les montre ; le retrait enlève ce que l'utilisateur choisit,
//! avant d'envoyer le PDF. Le PDF est réécrit d'un seul tenant : ses anciennes versions disparaissent.

use std::collections::{BTreeSet, HashSet};

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

use crate::commentaires;
use crate::erreur::Erreur;
use crate::geometrie::resoudre;
use crate::pdf;
use crate::signatures;

/// Les champs des informations du document, nommés pour l'utilisateur, dans l'ordre affiché.
const CHAMPS: [(&[u8], &str); 8] = [
    (b"Title", "Titre"),
    (b"Author", "Auteur"),
    (b"Subject", "Sujet"),
    (b"Keywords", "Mots-clés"),
    (b"Creator", "Créé avec"),
    (b"Producer", "Produit par"),
    (b"CreationDate", "Créé le"),
    (b"ModDate", "Modifié le"),
];
/// Actions qui font plus que montrer une page ou un site : scripts, programmes lancés, données
/// envoyées ou importées, fichiers incorporés ouverts.
const ACTIONS_ACTIVES: [&[u8]; 7] = [
    b"JavaScript",
    b"Launch",
    b"SubmitForm",
    b"ImportData",
    b"RichMediaExecute",
    b"GoToE",
    b"Rendition",
];
/// Données privées des logiciels qui ont fait le PDF (données d'application, capture web) et
/// miniatures des pages (qui peuvent montrer une ancienne version de la page).
const DONNEES_PRIVEES: [&[u8]; 3] = [b"PieceInfo", b"Thumb", b"SpiderInfo"];
/// Signets lus au plus : un arbre en boucle ne bloque pas l'inventaire.
const SIGNETS_MAX: usize = 100_000;
/// Longueur gardée d'une information du document, en caractères.
const TEXTE_MAX: usize = 300;
/// Auteurs de commentaires montrés au plus.
const AUTEURS_MAX: usize = 20;
/// Ce qu'un commentaire dit de son auteur : son nom, ses dates de création et de modification.
const AUTEUR_COMMENTAIRE: [&[u8]; 3] = [b"T", b"M", b"CreationDate"];

/// Un champ des informations du document : « Auteur », « Jean Dupont ».
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Information {
    pub champ: String,
    pub valeur: String,
}

/// Une pièce jointe : son nom, et sa taille quand on la connaît.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceJointe {
    pub nom: String,
    pub taille: Option<u64>,
}

/// Ce que le PDF garde en plus de ce que montrent ses pages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventaire {
    pub informations: Vec<Information>,
    /// Les auteurs des commentaires (chacun une fois) : le commentaire se voit, pas son auteur.
    pub auteurs_commentaires: Vec<String>,
    /// Métadonnées XMP (du document, de ses pages, de ses images…).
    pub metadonnees: usize,
    pub pieces_jointes: Vec<PieceJointe>,
    /// Scripts (JavaScript) et actions qui se déclenchent seules, lancent un programme ou envoient
    /// des données.
    pub scripts: usize,
    /// Noms des calques masqués : leur contenu ne s'affiche pas, mais il est dans le fichier.
    pub calques_masques: Vec<String>,
    /// Données privées des logiciels, miniatures des pages.
    pub donnees_privees: usize,
    pub commentaires: usize,
    pub liens_internet: usize,
    pub signets: usize,
    /// Enregistrements successifs du fichier : plus d'un, ses anciennes versions peuvent être relues.
    pub versions: usize,
    /// Le PDF porte des signatures numériques : le réécrire les rend invalides.
    pub signe: bool,
}

/// Ce qu'il faut retirer.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choix {
    pub informations: bool,
    pub pieces_jointes: bool,
    pub scripts: bool,
    pub calques_masques: bool,
    pub donnees_privees: bool,
    pub commentaires: bool,
    pub liens_internet: bool,
    pub signets: bool,
}

/// Le PDF une fois réécrit : ce qu'il garde encore, et les pages où une partie d'un calque masqué
/// est restée (son texte est mêlé à celui de la page : le retirer décalerait le texte qui suit).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Retrait {
    pub apres: Inventaire,
    pub calques_restants: Vec<usize>,
}

fn nom<'a>(document: &'a Document, dictionnaire: &'a Dictionary, cle: &[u8]) -> Option<&'a [u8]> {
    dictionnaire
        .get(cle)
        .ok()
        .and_then(|o| resoudre(document, o).as_name().ok())
}

/// Un texte sur une ligne, sans caractères de contrôle, de longueur raisonnable.
fn propre(texte: &str) -> String {
    let une_ligne: String = texte
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    une_ligne
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(TEXTE_MAX)
        .collect()
}

fn texte(document: &Document, dictionnaire: &Dictionary, cle: &[u8]) -> Option<String> {
    let objet = resoudre(document, dictionnaire.get(cle).ok()?);
    let texte = propre(&lopdf::decode_text_string(objet).ok()?);
    (!texte.is_empty()).then_some(texte)
}

/// Chaque dictionnaire du document (ceux des flux compris, et ceux rangés dans d'autres).
pub(crate) fn chaque_dictionnaire<'a>(
    document: &'a Document,
    mut action: impl FnMut(&'a Dictionary),
) {
    fn visiter<'a, F: FnMut(&'a Dictionary)>(objet: &'a Object, action: &mut F) {
        match objet {
            Object::Dictionary(dictionnaire) => {
                action(dictionnaire);
                dictionnaire.iter().for_each(|(_, o)| visiter(o, action));
            }
            Object::Stream(flux) => {
                action(&flux.dict);
                flux.dict.iter().for_each(|(_, o)| visiter(o, action));
            }
            Object::Array(liste) => liste.iter().for_each(|o| visiter(o, action)),
            _ => {}
        }
    }
    for objet in document.objects.values() {
        visiter(objet, &mut action);
    }
}

/// La même chose, pour modifier chaque dictionnaire.
pub(crate) fn chaque_dictionnaire_mut(
    document: &mut Document,
    mut action: impl FnMut(&mut Dictionary),
) {
    fn visiter<F: FnMut(&mut Dictionary)>(objet: &mut Object, action: &mut F) {
        match objet {
            Object::Dictionary(dictionnaire) => {
                action(dictionnaire);
                dictionnaire
                    .iter_mut()
                    .for_each(|(_, o)| visiter(o, action));
            }
            Object::Stream(flux) => {
                action(&mut flux.dict);
                flux.dict.iter_mut().for_each(|(_, o)| visiter(o, action));
            }
            Object::Array(liste) => liste.iter_mut().for_each(|o| visiter(o, action)),
            _ => {}
        }
    }
    for objet in document.objects.values_mut() {
        visiter(objet, &mut action);
    }
}

/// Ce que le PDF garde en plus de ce que montrent ses pages.
pub fn inventaire(octets: &[u8], nom_fichier: &str) -> Result<Inventaire, Erreur> {
    let document = pdf::charger(octets, nom_fichier)?;
    let (commentaires, liens_internet) = annotations(&document);
    let mut metadonnees = 0;
    let mut donnees_privees = 0;
    chaque_dictionnaire(&document, |dictionnaire| {
        metadonnees += usize::from(dictionnaire.has(b"Metadata"));
        donnees_privees += DONNEES_PRIVEES
            .iter()
            .filter(|cle| dictionnaire.has(cle))
            .count();
    });
    Ok(Inventaire {
        informations: informations(&document),
        auteurs_commentaires: auteurs_commentaires(&document),
        metadonnees,
        pieces_jointes: pieces_jointes(&document),
        scripts: scripts(&document),
        calques_masques: calques_masques(&document)
            .into_iter()
            .map(|(_, nom)| nom)
            .collect(),
        donnees_privees,
        commentaires,
        liens_internet,
        signets: signets(&document),
        versions: versions(octets),
        signe: signatures::a_des_signatures(&document, octets),
    })
}

/// Les informations du document (titre, auteur, logiciel, dates…), et les champs ajoutés par un
/// logiciel (« Company »…), sous leur nom d'origine.
fn informations(document: &Document) -> Vec<Information> {
    let Some(info) = document
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|o| resoudre(document, o).as_dict().ok())
    else {
        return Vec::new();
    };
    let mut liste = Vec::new();
    for (cle, champ) in CHAMPS {
        if let Some(valeur) = texte(document, info, cle) {
            let valeur = if cle.ends_with(b"Date") {
                commentaires::date_lisible(&valeur).unwrap_or(valeur)
            } else {
                valeur
            };
            liste.push(Information {
                champ: champ.to_string(),
                valeur,
            });
        }
    }
    for (cle, _) in info.iter() {
        let connu = CHAMPS.iter().any(|(champ, _)| *champ == cle.as_slice());
        if connu || cle.as_slice() == b"Trapped" {
            continue;
        }
        if let Some(valeur) = texte(document, info, cle) {
            liste.push(Information {
                champ: String::from_utf8_lossy(cle).into_owned(),
                valeur,
            });
        }
    }
    liste
}

/// Les feuilles d'un arbre de noms (`/Names [clé valeur …]` et ses branches `/Kids`).
fn feuilles<'a>(
    document: &'a Document,
    noeud: &'a Dictionary,
    sortie: &mut Vec<&'a Object>,
    profondeur: usize,
) {
    if profondeur > 32 {
        return;
    }
    if let Ok(Object::Array(noms)) = noeud.get(b"Names").map(|o| resoudre(document, o)) {
        sortie.extend(noms.chunks(2).filter_map(|paire| paire.get(1)));
    }
    if let Ok(Object::Array(enfants)) = noeud.get(b"Kids").map(|o| resoudre(document, o)) {
        for enfant in enfants {
            if let Object::Dictionary(enfant) = resoudre(document, enfant) {
                feuilles(document, enfant, sortie, profondeur + 1);
            }
        }
    }
}

/// L'arbre de noms `cle` du catalogue (`/Names /EmbeddedFiles`, `/Names /JavaScript`).
pub(crate) fn arbre<'a>(document: &'a Document, cle: &[u8]) -> Vec<&'a Object> {
    let mut sortie = Vec::new();
    if let Some(racine) = document
        .catalog()
        .ok()
        .and_then(|c| pdf::dictionnaire(document, c, b"Names"))
        .and_then(|noms| pdf::dictionnaire(document, noms, cle))
    {
        feuilles(document, racine, &mut sortie, 0);
    }
    sortie
}

/// Les pièces jointes : fichiers joints au document, aux commentaires « pièce jointe », et
/// fichiers associés (`/AF`, PDF/A-3) ; chacune une fois.
pub(crate) fn pieces_jointes(document: &Document) -> Vec<PieceJointe> {
    let mut specifications: Vec<&Object> = arbre(document, b"EmbeddedFiles");
    for annotation in toutes_les_annotations(document) {
        if nom(document, annotation, b"Subtype") == Some(b"FileAttachment")
            && let Ok(specification) = annotation.get(b"FS")
        {
            specifications.push(specification);
        }
    }
    chaque_dictionnaire(document, |dictionnaire| {
        if let Ok(Object::Array(associes)) = dictionnaire.get(b"AF").map(|o| resoudre(document, o))
        {
            specifications.extend(associes.iter());
        }
    });
    let mut vues = HashSet::new();
    specifications
        .into_iter()
        .filter(|specification| match specification {
            Object::Reference(id) => vues.insert(*id),
            _ => true,
        })
        .filter_map(|specification| piece_jointe(document, specification))
        .collect()
}

fn piece_jointe(document: &Document, specification: &Object) -> Option<PieceJointe> {
    let specification = resoudre(document, specification).as_dict().ok()?;
    let nom = [b"UF".as_slice(), b"F", b"Unix", b"DOS", b"Mac"]
        .into_iter()
        .find_map(|cle| texte(document, specification, cle))
        .unwrap_or_else(|| "pièce jointe sans nom".to_string());
    let fichier = pdf::dictionnaire(document, specification, b"EF").and_then(|fichiers| {
        [b"UF".as_slice(), b"F"]
            .into_iter()
            .find_map(|cle| fichiers.get(cle).ok())
            .and_then(|o| resoudre(document, o).as_stream().ok())
    });
    let taille = fichier.map(|flux| {
        pdf::dictionnaire(document, &flux.dict, b"Params")
            .and_then(|parametres| parametres.get(b"Size").ok())
            .and_then(|taille| resoudre(document, taille).as_i64().ok())
            .and_then(|taille| u64::try_from(taille).ok())
            .unwrap_or_else(|| {
                flux.decompressed_content()
                    .map_or(flux.content.len(), |contenu| contenu.len()) as u64
            })
    });
    Some(PieceJointe { nom, taille })
}

/// Les annotations de toutes les pages.
fn toutes_les_annotations(document: &Document) -> Vec<&Dictionary> {
    document
        .get_pages()
        .into_values()
        .filter_map(|page| document.get_dictionary(page).ok())
        .filter_map(|page| page.get(b"Annots").ok())
        .filter_map(|annotations| resoudre(document, annotations).as_array().ok())
        .flatten()
        .filter_map(|annotation| resoudre(document, annotation).as_dict().ok())
        .collect()
}

/// L'action d'une annotation ouvre-t-elle un site (lien vers Internet) ?
fn lien_internet(document: &Document, annotation: &Dictionary) -> bool {
    nom(document, annotation, b"Subtype") == Some(b"Link")
        && pdf::dictionnaire(document, annotation, b"A")
            .is_some_and(|action| nom(document, action, b"S") == Some(b"URI"))
}

/// Une annotation est-elle un commentaire (note, surlignage, tampon, dessin…) ? Les pièces jointes
/// sont comptées à part.
fn commentaire(document: &Document, annotation: &Dictionary) -> bool {
    nom(document, annotation, b"Subtype").is_some_and(|sorte| {
        sorte != b"FileAttachment" && !commentaires::PAS_DES_COMMENTAIRES.contains(&sorte)
    })
}

/// Les auteurs des commentaires, chacun une fois, dans l'ordre des pages.
fn auteurs_commentaires(document: &Document) -> Vec<String> {
    let mut auteurs: Vec<String> = Vec::new();
    for annotation in toutes_les_annotations(document) {
        if commentaire(document, annotation)
            && let Some(auteur) = texte(document, annotation, b"T")
            && !auteurs.contains(&auteur)
            && auteurs.len() < AUTEURS_MAX
        {
            auteurs.push(auteur);
        }
    }
    auteurs
}

/// Les commentaires (et leurs bulles) perdent leur auteur et leurs dates ; ils restent sur la page.
fn effacer_auteurs_commentaires(document: &mut Document) {
    let mut a_effacer: Vec<ObjectId> = Vec::new();
    let mut pages_a_refaire: Vec<(ObjectId, Vec<Object>)> = Vec::new();
    for page in document.get_pages().into_values() {
        let Some(liste) = document
            .get_dictionary(page)
            .ok()
            .and_then(|p| p.get(b"Annots").ok())
            .and_then(|a| resoudre(document, a).as_array().ok())
        else {
            continue;
        };
        let concerne = |annotation: &Dictionary| {
            commentaire(document, annotation)
                || nom(document, annotation, b"Subtype") == Some(b"Popup")
        };
        let mut directs = false;
        for objet in liste {
            match objet {
                Object::Reference(id) if document.get_dictionary(*id).is_ok_and(concerne) => {
                    a_effacer.push(*id);
                }
                Object::Dictionary(annotation) if concerne(annotation) => directs = true,
                _ => {}
            }
        }
        if directs {
            let refaite = liste
                .iter()
                .map(|objet| match objet {
                    Object::Dictionary(annotation) if concerne(annotation) => {
                        let mut annotation = annotation.clone();
                        AUTEUR_COMMENTAIRE.iter().for_each(|cle| {
                            annotation.remove(cle);
                        });
                        Object::Dictionary(annotation)
                    }
                    autre => autre.clone(),
                })
                .collect();
            pages_a_refaire.push((page, refaite));
        }
    }
    for id in a_effacer {
        if let Ok(annotation) = document.get_dictionary_mut(id) {
            AUTEUR_COMMENTAIRE.iter().for_each(|cle| {
                annotation.remove(cle);
            });
        }
    }
    for (page, liste) in pages_a_refaire {
        if let Ok(page) = document.get_dictionary_mut(page) {
            page.set("Annots", liste);
        }
    }
}

/// Nombre de commentaires et de liens vers des sites.
fn annotations(document: &Document) -> (usize, usize) {
    let annotations = toutes_les_annotations(document);
    (
        annotations
            .iter()
            .filter(|a| commentaire(document, a))
            .count(),
        annotations
            .iter()
            .filter(|a| lien_internet(document, a))
            .count(),
    )
}

/// Une action (ou la suite de ses actions `/Next`) est-elle active ? `actives` : les objets déjà
/// reconnus comme tels.
fn active(objet: &Object, actives: &HashSet<ObjectId>) -> bool {
    match objet {
        Object::Reference(id) => actives.contains(id),
        Object::Dictionary(action) => {
            action
                .get(b"S")
                .and_then(Object::as_name)
                .is_ok_and(|sorte| ACTIONS_ACTIVES.contains(&sorte))
                || action
                    .get(b"Next")
                    .is_ok_and(|suite| active(suite, actives))
        }
        Object::Array(suite) => suite.iter().any(|o| active(o, actives)),
        _ => false,
    }
}

/// Les objets du document qui sont des actions actives, ou qui en mènent à une par `/Next`.
fn objets_actifs(document: &Document) -> HashSet<ObjectId> {
    let mut actives = HashSet::new();
    loop {
        let avant = actives.len();
        for (id, objet) in &document.objects {
            if !actives.contains(id) && objet.as_dict().is_ok() && active(objet, &actives) {
                actives.insert(*id);
            }
        }
        if actives.len() == avant {
            return actives;
        }
    }
}

/// Scripts et actions actives, plus les actions qui se déclenchent seules (à l'ouverture du
/// document, d'une page…) ; un formulaire XFA (scripts compris) compte pour un.
fn scripts(document: &Document) -> usize {
    let mut nombre = 0;
    let est_active = |d: &Dictionary| {
        d.get(b"S")
            .and_then(Object::as_name)
            .is_ok_and(|sorte| ACTIONS_ACTIVES.contains(&sorte))
    };
    chaque_dictionnaire(document, |dictionnaire| {
        if est_active(dictionnaire) {
            nombre += 1;
        }
        // Les actions automatiques qui ne sont pas déjà comptées comme actives.
        if let Some(automatiques) = pdf::dictionnaire(document, dictionnaire, b"AA") {
            nombre += automatiques
                .iter()
                .filter(|(_, action)| {
                    resoudre(document, action)
                        .as_dict()
                        .is_ok_and(|action| !est_active(action))
                })
                .count();
        }
    });
    if let Ok(catalogue) = document.catalog() {
        if let Some(action) = pdf::dictionnaire(document, catalogue, b"OpenAction") {
            let sorte = nom(document, action, b"S");
            if sorte != Some(b"GoTo") && !sorte.is_some_and(|s| ACTIONS_ACTIVES.contains(&s)) {
                nombre += 1;
            }
        }
        if pdf::dictionnaire(document, catalogue, b"AcroForm").is_some_and(|f| f.has(b"XFA")) {
            nombre += 1;
        }
    }
    nombre
}

/// Les calques masqués : ceux que le PDF n'affiche pas à l'ouverture, et leur nom.
fn calques_masques(document: &Document) -> Vec<(ObjectId, String)> {
    let Some(proprietes) = document
        .catalog()
        .ok()
        .and_then(|c| pdf::dictionnaire(document, c, b"OCProperties"))
    else {
        return Vec::new();
    };
    let references = |dictionnaire: Option<&Dictionary>, cle: &[u8]| -> Vec<ObjectId> {
        dictionnaire
            .and_then(|d| d.get(cle).ok())
            .and_then(|o| resoudre(document, o).as_array().ok())
            .map(|liste| liste.iter().filter_map(|o| o.as_reference().ok()).collect())
            .unwrap_or_default()
    };
    let tous = references(Some(proprietes), b"OCGs");
    let defaut = pdf::dictionnaire(document, proprietes, b"D");
    let masques: Vec<ObjectId> =
        if defaut.and_then(|d| nom(document, d, b"BaseState")) == Some(b"OFF") {
            let allumes = references(defaut, b"ON");
            tous.into_iter()
                .filter(|id| !allumes.contains(id))
                .collect()
        } else {
            let eteints = references(defaut, b"OFF");
            let mut vus = HashSet::new();
            eteints.into_iter().filter(|id| vus.insert(*id)).collect()
        };
    masques
        .into_iter()
        .map(|id| {
            let nom = document
                .get_dictionary(id)
                .ok()
                .and_then(|calque| texte(document, calque, b"Name"))
                .unwrap_or_else(|| "calque sans nom".to_string());
            (id, nom)
        })
        .collect()
}

/// Nombre de signets (tout l'arbre).
fn signets(document: &Document) -> usize {
    let Some(racine) = document
        .catalog()
        .ok()
        .and_then(|c| pdf::dictionnaire(document, c, b"Outlines"))
    else {
        return 0;
    };
    let mut vus = HashSet::new();
    let mut a_voir: Vec<ObjectId> = racine
        .get(b"First")
        .and_then(Object::as_reference)
        .into_iter()
        .collect();
    while let Some(id) = a_voir.pop() {
        if vus.len() >= SIGNETS_MAX || !vus.insert(id) {
            continue;
        }
        if let Ok(signet) = document.get_dictionary(id) {
            for cle in [b"First".as_slice(), b"Next"] {
                if let Ok(suivant) = signet.get(cle).and_then(Object::as_reference) {
                    a_voir.push(suivant);
                }
            }
        }
    }
    vus.len()
}

/// Enregistrements successifs du fichier : chacun se termine par « %%EOF » ; un PDF optimisé pour
/// le Web (linéarisé) en a un de plus dès le départ.
pub(crate) fn versions(octets: &[u8]) -> usize {
    let fins = octets
        .windows(5)
        .filter(|fenetre| *fenetre == b"%%EOF")
        .count();
    let debut = &octets[..octets.len().min(1024)];
    let linearise = debut.windows(11).any(|f| f == b"/Linearized");
    fins.saturating_sub(usize::from(linearise)).max(1)
}

/// Le PDF réécrit sans ce qui est choisi, et ce qu'il garde encore.
pub fn retirer(
    octets: &[u8],
    nom_fichier: &str,
    choix: Choix,
) -> Result<(Vec<u8>, Retrait), Erreur> {
    let mut document = pdf::charger(octets, nom_fichier)?;
    let calques_restants = if choix.calques_masques {
        retirer_calques(&mut document)
    } else {
        Vec::new()
    };
    if choix.commentaires || choix.liens_internet || choix.pieces_jointes {
        retirer_annotations(&mut document, choix);
    }
    if choix.pieces_jointes {
        retirer_pieces_jointes(&mut document);
    }
    if choix.scripts {
        retirer_scripts(&mut document);
    }
    if choix.signets
        && let Ok(catalogue) = document.catalog_mut()
    {
        catalogue.remove(b"Outlines");
        if catalogue.get(b"PageMode").and_then(Object::as_name).ok() == Some(b"UseOutlines") {
            catalogue.remove(b"PageMode");
        }
    }
    if choix.donnees_privees {
        chaque_dictionnaire_mut(&mut document, |dictionnaire| {
            // Avec les données privées, la date à laquelle elles ont été écrites.
            for cle in DONNEES_PRIVEES
                .iter()
                .copied()
                .chain([b"LastModified".as_slice()])
            {
                dictionnaire.remove(cle);
            }
        });
    }
    if choix.informations {
        effacer_auteurs_commentaires(&mut document);
        document.trailer.remove(b"Info");
        chaque_dictionnaire_mut(&mut document, |dictionnaire| {
            dictionnaire.remove(b"Metadata");
        });
    }
    // Les objets que plus rien n'utilise (anciennes versions des objets, pièces jointes, calques
    // retirés…) ne sont pas recopiés.
    document.prune_objects();
    let ecrit = pdf::ecrire(document)?;
    let apres = inventaire(&ecrit, nom_fichier)?;
    Ok((
        ecrit,
        Retrait {
            apres,
            calques_restants,
        },
    ))
}

/// Retire des pages les commentaires, les liens vers des sites ou les pièces jointes, selon le
/// choix ; avec eux, leurs bulles (« Popup »).
fn retirer_annotations(document: &mut Document, choix: Choix) {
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
        let a_retirer = |annotation: &Dictionary| {
            (choix.commentaires && commentaire(document, annotation))
                || (choix.liens_internet && lien_internet(document, annotation))
                || (choix.pieces_jointes
                    && nom(document, annotation, b"Subtype") == Some(b"FileAttachment"))
        };
        let retirees: HashSet<ObjectId> = liste
            .iter()
            .filter_map(|o| o.as_reference().ok())
            .filter(|id| document.get_dictionary(*id).is_ok_and(&a_retirer))
            .collect();
        let gardees: Vec<Object> = liste
            .iter()
            .filter(|objet| {
                let Ok(annotation) = resoudre(document, objet).as_dict() else {
                    return true;
                };
                let bulle_retiree = nom(document, annotation, b"Subtype") == Some(b"Popup")
                    && annotation
                        .get(b"Parent")
                        .and_then(Object::as_reference)
                        .is_ok_and(|parent| retirees.contains(&parent));
                !a_retirer(annotation) && !bulle_retiree
            })
            .cloned()
            .collect();
        if gardees.len() == liste.len() {
            continue;
        }
        if let Ok(page) = document.get_dictionary_mut(page) {
            if gardees.is_empty() {
                page.remove(b"Annots");
            } else {
                page.set("Annots", gardees);
            }
        }
    }
}

/// Retire de l'arbre des noms du catalogue l'entrée `cle`, et l'arbre s'il ne reste rien.
pub(crate) fn retirer_du_catalogue_noms(document: &mut Document, cle: &[u8]) {
    let reference = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"Names").ok())
        .and_then(|n| n.as_reference().ok());
    let vide = match reference {
        Some(id) => document.get_dictionary_mut(id).ok().map(|noms| {
            noms.remove(cle);
            noms.is_empty()
        }),
        None => document.catalog_mut().ok().and_then(|catalogue| {
            let Ok(Object::Dictionary(noms)) = catalogue.get_mut(b"Names") else {
                return None;
            };
            noms.remove(cle);
            Some(noms.is_empty())
        }),
    };
    if vide == Some(true)
        && let Ok(catalogue) = document.catalog_mut()
    {
        catalogue.remove(b"Names");
    }
}

/// Les pièces jointes du document et celles des pages (leurs annotations), comme « Retirer les
/// informations cachées » les retire (compresser, 1.5.0).
pub(crate) fn retirer_toutes_les_pieces_jointes(document: &mut Document) {
    retirer_annotations(
        document,
        Choix {
            pieces_jointes: true,
            ..Choix::default()
        },
    );
    retirer_pieces_jointes(document);
}

pub(crate) fn retirer_pieces_jointes(document: &mut Document) {
    retirer_du_catalogue_noms(document, b"EmbeddedFiles");
    if let Ok(catalogue) = document.catalog_mut() {
        catalogue.remove(b"Collection");
    }
    chaque_dictionnaire_mut(document, |dictionnaire| {
        dictionnaire.remove(b"AF");
    });
}

/// Retire les scripts du document, les actions actives (le lien ou le bouton qui les portait
/// reste, sans action), les actions automatiques et le formulaire XFA ; une action d'ouverture
/// qui ne fait que montrer une page reste.
fn retirer_scripts(document: &mut Document) {
    retirer_du_catalogue_noms(document, b"JavaScript");
    let actives = objets_actifs(document);
    let ouverture_a_retirer = document.catalog().ok().is_some_and(|catalogue| {
        pdf::dictionnaire(document, catalogue, b"OpenAction")
            .is_some_and(|action| nom(document, action, b"S") != Some(b"GoTo"))
    });
    let formulaire = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|f| f.as_reference().ok());
    if let Ok(catalogue) = document.catalog_mut() {
        if ouverture_a_retirer {
            catalogue.remove(b"OpenAction");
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
    chaque_dictionnaire_mut(document, |dictionnaire| {
        dictionnaire.remove(b"AA");
        for cle in [b"A".as_slice(), b"Next", b"OpenAction"] {
            if dictionnaire
                .get(cle)
                .is_ok_and(|action| active(action, &actives))
            {
                dictionnaire.remove(cle);
            }
        }
    });
}

/// Le contenu marqué d'un calque (`/OC /nom BDC`, ou un objet graphique qui porte `/OC`) est-il
/// visible ? Un groupe de calques (OCMD) suit sa règle (`/P`) ou son expression (`/VE`).
fn visible(
    document: &Document,
    calque: &Object,
    masques: &HashSet<ObjectId>,
    profondeur: usize,
) -> bool {
    if profondeur > 16 {
        return true;
    }
    if let Object::Reference(id) = calque
        && masques.contains(id)
    {
        return false;
    }
    let Ok(dictionnaire) = resoudre(document, calque).as_dict() else {
        return true;
    };
    if nom(document, dictionnaire, b"Type") != Some(b"OCMD") {
        return true;
    }
    if let Ok(expression) = dictionnaire.get(b"VE") {
        return expression_visible(document, expression, masques, profondeur + 1);
    }
    let calques: Vec<&Object> = match dictionnaire.get(b"OCGs").map(|o| resoudre(document, o)) {
        Ok(Object::Array(liste)) => liste.iter().collect(),
        Ok(_) => dictionnaire.get(b"OCGs").into_iter().collect(),
        Err(_) => return true,
    };
    let etats: Vec<bool> = calques
        .into_iter()
        .map(|c| visible(document, c, masques, profondeur + 1))
        .collect();
    if etats.is_empty() {
        return true;
    }
    match nom(document, dictionnaire, b"P") {
        Some(b"AllOn") => etats.iter().all(|v| *v),
        Some(b"AnyOff") => etats.iter().any(|v| !v),
        Some(b"AllOff") => etats.iter().all(|v| !v),
        _ => etats.iter().any(|v| *v),
    }
}

/// Une expression de visibilité : `[/And …]`, `[/Or …]`, `[/Not …]`, ou un calque.
fn expression_visible(
    document: &Document,
    expression: &Object,
    masques: &HashSet<ObjectId>,
    profondeur: usize,
) -> bool {
    if profondeur > 16 {
        return true;
    }
    let Ok(liste) = resoudre(document, expression).as_array() else {
        return visible(document, expression, masques, profondeur + 1);
    };
    let Some((operateur, termes)) = liste.split_first() else {
        return true;
    };
    let mut valeurs = termes
        .iter()
        .map(|terme| expression_visible(document, terme, masques, profondeur + 1));
    match operateur.as_name().ok() {
        Some(b"And") => valeurs.all(|v| v),
        Some(b"Or") => valeurs.any(|v| v),
        Some(b"Not") => !valeurs.next().unwrap_or(true),
        _ => true,
    }
}

/// Ce qui reste d'un calque masqué dans un contenu, une fois nettoyé : du mieux au pire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Reste {
    /// Tout ce qui était masqué est retiré.
    #[default]
    Rien,
    /// Une section masquée au milieu d'un texte est gardée (son texte décalerait celui qui suit).
    Texte,
    /// Le contenu est laissé tel quel : illisible, ou une section masquée n'y est jamais fermée.
    Tout,
}

/// Les opérations d'un contenu sans ce qui appartient aux calques masqués : les sections
/// `/OC … BDC … EMC` masquées, et les objets graphiques (`Do`) d'un calque masqué. Une section
/// masquée au milieu d'un bloc de texte (BT … ET) reste : son texte décalerait celui qui suit.
/// Renvoie le nouveau contenu s'il a changé, et ce qui est resté.
fn sans_calques_masques(
    document: &Document,
    operations: Vec<Operation>,
    ressources: &Dictionary,
    masques: &HashSet<ObjectId>,
) -> (Option<Vec<Operation>>, Reste) {
    let proprietes = pdf::dictionnaire(document, ressources, b"Properties");
    let objets = pdf::dictionnaire(document, ressources, b"XObject");
    let section_masquee = |operation: &Operation| -> bool {
        let [etiquette, proprietes_section] = operation.operands.as_slice() else {
            return false;
        };
        if etiquette.as_name().ok() != Some(b"OC") {
            return false;
        }
        let calque = match proprietes_section {
            Object::Name(nom) => match proprietes.and_then(|p| p.get(nom).ok()) {
                Some(calque) => calque,
                None => return false,
            },
            autre => autre,
        };
        !visible(document, calque, masques, 0)
    };
    let objet_masque = |operation: &Operation| -> bool {
        operation
            .operands
            .first()
            .and_then(|nom| nom.as_name().ok())
            .and_then(|nom| objets?.get(nom).ok())
            .and_then(|objet| resoudre(document, objet).as_stream().ok())
            .and_then(|flux| flux.dict.get(b"OC").ok())
            .is_some_and(|calque| !visible(document, calque, masques, 0))
    };
    let mut sortie = Vec::with_capacity(operations.len());
    let mut pile: Vec<bool> = Vec::new();
    let mut dans_le_texte = false;
    let mut change = false;
    let mut reste = Reste::Rien;
    for operation in operations {
        let retiree = pile.iter().any(|masquee| *masquee);
        match operation.operator.as_str() {
            "BDC" => {
                let masquee = !retiree && section_masquee(&operation);
                if masquee && dans_le_texte {
                    reste = Reste::Texte;
                    pile.push(false);
                } else {
                    pile.push(masquee);
                }
                if retiree || (masquee && !dans_le_texte) {
                    change = true;
                    continue;
                }
            }
            "BMC" => pile.push(false),
            "EMC" => {
                pile.pop();
            }
            "BT" if !retiree => dans_le_texte = true,
            "ET" if !retiree => dans_le_texte = false,
            "Do" if !retiree && objet_masque(&operation) => {
                change = true;
                continue;
            }
            _ => {}
        }
        if retiree {
            change = true;
            continue;
        }
        sortie.push(operation);
    }
    // Une section masquée jamais fermée emporterait la fin de la page : le contenu reste tel quel.
    if pile.iter().any(|masquee| *masquee) {
        return (None, Reste::Tout);
    }
    (change.then_some(sortie), reste)
}

/// Retire le contenu des calques masqués des pages (et des formulaires graphiques qu'elles
/// dessinent), puis les calques eux-mêmes ; renvoie les pages (à partir de 1) où une partie est
/// restée. S'il en reste, les calques restent déclarés : ce qui reste reste masqué.
fn retirer_calques(document: &mut Document) -> Vec<usize> {
    let masques: HashSet<ObjectId> = calques_masques(document)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    if masques.is_empty() {
        return Vec::new();
    }
    let mut restants = BTreeSet::new();
    let mut pire = Reste::Rien;
    let mut formes_vues = HashSet::new();
    for (numero, page) in document.get_pages() {
        let numero = numero as usize;
        let mut reste_page = Reste::Rien;
        let Ok(dictionnaire) = document.get_dictionary(page).cloned() else {
            continue;
        };
        let ressources = pdf::dictionnaire(document, &dictionnaire, b"Resources")
            .cloned()
            .unwrap_or_default();
        match pdf::contenu_page(document, &dictionnaire).map(|c| Content::decode(&c)) {
            Some(Ok(contenu)) => {
                let (nouveau, reste) =
                    sans_calques_masques(document, contenu.operations, &ressources, &masques);
                reste_page = reste_page.max(reste);
                if let Some(operations) = nouveau
                    && let Ok(octets) = (Content { operations }).encode()
                {
                    let flux = document.add_object(lopdf::Stream::new(Dictionary::new(), octets));
                    if let Ok(page) = document.get_dictionary_mut(page) {
                        page.set("Contents", flux);
                    }
                }
            }
            Some(Err(_)) => reste_page = Reste::Tout,
            None => {}
        }
        reste_page = reste_page.max(calques_des_formes(
            document,
            &ressources,
            &masques,
            &mut formes_vues,
            0,
        ));
        if reste_page > Reste::Rien {
            restants.insert(numero);
        }
        pire = pire.max(reste_page);
        // Les annotations d'un calque masqué.
        let annotations = document
            .get_dictionary(page)
            .ok()
            .and_then(|p| p.get(b"Annots").ok())
            .and_then(|a| resoudre(document, a).as_array().ok())
            .cloned();
        if let Some(liste) = annotations {
            let gardees: Vec<Object> = liste
                .iter()
                .filter(|objet| {
                    resoudre(document, objet)
                        .as_dict()
                        .ok()
                        .and_then(|a| a.get(b"OC").ok())
                        .is_none_or(|calque| visible(document, calque, &masques, 0))
                })
                .cloned()
                .collect();
            if gardees.len() != liste.len()
                && let Ok(page) = document.get_dictionary_mut(page)
            {
                page.set("Annots", gardees);
            }
        }
    }
    // Les objets graphiques d'un calque masqué ne sont plus dessinés nulle part (sauf dans un
    // contenu laissé tel quel) : ils sortent des ressources.
    if pire < Reste::Tout {
        let objets_masques: HashSet<ObjectId> = document
            .objects
            .iter()
            .filter(|(_, objet)| {
                objet
                    .as_stream()
                    .ok()
                    .and_then(|flux| flux.dict.get(b"OC").ok())
                    .is_some_and(|calque| !visible(document, calque, &masques, 0))
            })
            .map(|(id, _)| *id)
            .collect();
        retirer_des_ressources(document, b"XObject", &objets_masques);
    }
    // S'il reste du contenu masqué, les calques restent déclarés : il reste masqué.
    if pire == Reste::Rien {
        oublier_calques(document, &masques);
    }
    restants.into_iter().collect()
}

/// Les formulaires graphiques (XObject Form) que dessinent ces ressources, et ceux qu'ils
/// dessinent à leur tour : leur contenu perd ce qui appartient aux calques masqués. Renvoie ce
/// qui est resté.
fn calques_des_formes(
    document: &mut Document,
    ressources: &Dictionary,
    masques: &HashSet<ObjectId>,
    vues: &mut HashSet<ObjectId>,
    profondeur: usize,
) -> Reste {
    if profondeur > 16 {
        return Reste::Rien;
    }
    let formes: Vec<ObjectId> = pdf::dictionnaire(document, ressources, b"XObject")
        .map(|objets| {
            objets
                .iter()
                .filter_map(|(_, o)| o.as_reference().ok())
                .collect()
        })
        .unwrap_or_default();
    let mut reste = Reste::Rien;
    for id in formes {
        if !vues.insert(id) {
            continue;
        }
        let Ok(flux) = document.get_object(id).and_then(Object::as_stream) else {
            continue;
        };
        if flux.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Form") {
            continue;
        }
        let ressources_forme = pdf::dictionnaire(document, &flux.dict, b"Resources")
            .cloned()
            .unwrap_or_else(|| ressources.clone());
        let contenu = flux
            .decompressed_content()
            .unwrap_or_else(|_| flux.content.clone());
        match Content::decode(&contenu) {
            Ok(contenu) => {
                let (nouveau, restee) =
                    sans_calques_masques(document, contenu.operations, &ressources_forme, masques);
                reste = reste.max(restee);
                if let Some(operations) = nouveau
                    && let Ok(octets) = (Content { operations }).encode()
                    && let Ok(flux) = document.get_object_mut(id).and_then(Object::as_stream_mut)
                {
                    flux.set_plain_content(octets);
                }
            }
            Err(_) => reste = Reste::Tout,
        }
        reste = reste.max(calques_des_formes(
            document,
            &ressources_forme,
            masques,
            vues,
            profondeur + 1,
        ));
    }
    reste
}

/// Les calques retirés sortent des listes des propriétés des calques (`/OCProperties` : la liste
/// des calques, leur ordre, leurs états…) et des ressources des pages (`/Properties`) ; s'il ne
/// reste aucun calque, `/OCProperties` disparaît. Ce que plus rien n'utilise ne sera pas recopié.
fn oublier_calques(document: &mut Document, masques: &HashSet<ObjectId>) {
    fn sans(objet: &mut Object, masques: &HashSet<ObjectId>) {
        match objet {
            Object::Array(liste) => {
                liste.retain(|o| !o.as_reference().is_ok_and(|id| masques.contains(&id)));
                liste.iter_mut().for_each(|o| sans(o, masques));
            }
            Object::Dictionary(dictionnaire) => {
                dictionnaire.iter_mut().for_each(|(_, o)| sans(o, masques));
            }
            _ => {}
        }
    }
    // Les dictionnaires rangés à part dans /OCProperties (configurations, états automatiques).
    let mut a_nettoyer: Vec<ObjectId> = Vec::new();
    let mut a_voir: Vec<&Object> = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"OCProperties").ok())
        .into_iter()
        .collect();
    while let Some(objet) = a_voir.pop() {
        if let Object::Reference(id) = objet {
            if masques.contains(id) || a_nettoyer.contains(id) || a_nettoyer.len() > 256 {
                continue;
            }
            a_nettoyer.push(*id);
        }
        match resoudre(document, objet) {
            Object::Dictionary(d) => {
                if nom(document, d, b"Type") == Some(b"OCG") {
                    continue;
                }
                a_voir.extend(d.iter().map(|(_, o)| o));
            }
            Object::Array(liste) => a_voir.extend(liste.iter()),
            _ => {}
        }
    }
    for id in a_nettoyer {
        if let Ok(objet) = document.get_object_mut(id) {
            sans(objet, masques);
        }
    }
    if let Ok(catalogue) = document.catalog_mut()
        && let Ok(proprietes) = catalogue.get_mut(b"OCProperties")
    {
        sans(proprietes, masques);
    }
    let restants = document
        .catalog()
        .ok()
        .and_then(|c| pdf::dictionnaire(document, c, b"OCProperties"))
        .and_then(|p| p.get(b"OCGs").ok())
        .and_then(|o| resoudre(document, o).as_array().ok())
        .map_or(0, Vec::len);
    if restants == 0
        && let Ok(catalogue) = document.catalog_mut()
    {
        catalogue.remove(b"OCProperties");
    }
    retirer_des_ressources(document, b"Properties", masques);
}

/// Retire des ressources (`/Properties`, `/XObject` : directes, ou rangées à part) les entrées qui
/// désignent l'un de ces objets.
fn retirer_des_ressources(document: &mut Document, cle: &[u8], ids: &HashSet<ObjectId>) {
    let retirer = |ressource: &mut Dictionary| {
        let cles: Vec<Vec<u8>> = ressource
            .iter()
            .filter(|(_, o)| o.as_reference().is_ok_and(|id| ids.contains(&id)))
            .map(|(nom, _)| nom.clone())
            .collect();
        for nom in cles {
            ressource.remove(&nom);
        }
    };
    let mut a_part: Vec<ObjectId> = Vec::new();
    chaque_dictionnaire(document, |dictionnaire| {
        if let Ok(Object::Reference(id)) = dictionnaire.get(cle) {
            a_part.push(*id);
        }
    });
    for id in a_part {
        if let Ok(ressource) = document.get_dictionary_mut(id) {
            retirer(ressource);
        }
    }
    chaque_dictionnaire_mut(document, |dictionnaire| {
        if let Ok(Object::Dictionary(ressource)) = dictionnaire.get_mut(cle) {
            retirer(ressource);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::texte_pdf;
    use lopdf::{Stream, dictionary};

    /// Un PDF d'une page qui garde tout ce qu'un PDF peut cacher. `contenu` : le contenu de la page
    /// (« F1 » : Helvetica ; « oc0 » : le calque « Plan », visible ; « oc1 » : « Notes internes »,
    /// masqué ; « Fm1 » : un objet graphique du calque masqué).
    fn pdf_plein(contenu: &str) -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let arbre = document.new_object_id();
        let page = document.new_object_id();
        let police = document.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let plan = document
            .add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Plan") });
        let notes = document.add_object(
            dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Notes internes") },
        );
        let forme = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "OC" => notes,
                "BBox" => vec![0.into(), 0.into(), 200.into(), 50.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => police } },
            },
            b"BT /F1 12 Tf 10 10 Td (Forme du calque) Tj ET".to_vec(),
        ));
        let xmp = |document: &mut Document| {
            document.add_object(Stream::new(
                dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
                b"<x:xmpmeta><dc:creator>Jean Dupont</dc:creator></x:xmpmeta>".to_vec(),
            ))
        };
        let (xmp_document, xmp_page) = (xmp(&mut document), xmp(&mut document));
        let fichier = |document: &mut Document, nom: &str, octets: &[u8]| {
            let flux = document.add_object(Stream::new(
                dictionary! { "Type" => "EmbeddedFile", "Params" => dictionary! { "Size" => octets.len() as i64 } },
                octets.to_vec(),
            ));
            document.add_object(dictionary! {
                "Type" => "Filespec", "F" => Object::string_literal(nom), "UF" => texte_pdf(nom),
                "EF" => dictionary! { "F" => flux },
            })
        };
        let budget = fichier(&mut document, "budget.xlsx", b"budget confidentiel");
        let photo = fichier(&mut document, "photo.jpg", b"photo de vacances");
        let script = document.add_object(
            dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("app.alert('suivi')") },
        );
        let note = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![500.into(), 700.into(), 520.into(), 720.into()],
            "Contents" => Object::string_literal("Note privee"), "T" => Object::string_literal("Marie Okemba"),
            "M" => Object::string_literal("D:20261120101500+01'00'"),
        });
        let bulle = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Popup", "Rect" => vec![520.into(), 600.into(), 590.into(), 700.into()],
            "Parent" => note,
        });
        let lien_site = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![72.into(), 100.into(), 200.into(), 120.into()],
            "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://exemple.fr/suivi") },
        });
        let lien_script = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![72.into(), 130.into(), 200.into(), 150.into()],
            "A" => script,
        });
        let piece = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "FileAttachment", "Rect" => vec![10.into(), 10.into(), 30.into(), 30.into()],
            "FS" => photo,
        });
        let miniature = document.add_object(Stream::new(
            dictionary! { "Width" => 1, "Height" => 1, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 },
            vec![0],
        ));
        let flux = document.add_object(Stream::new(Dictionary::new(), contenu.as_bytes().to_vec()));
        document.objects.insert(
            page,
            Object::Dictionary(dictionary! {
                "Type" => "Page", "Parent" => arbre, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F1" => police },
                    "XObject" => dictionary! { "Fm1" => forme },
                    "Properties" => dictionary! { "oc0" => plan, "oc1" => notes },
                },
                "Contents" => flux,
                "Annots" => vec![note.into(), bulle.into(), lien_site.into(), lien_script.into(), piece.into()],
                "AA" => dictionary! { "O" => dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("ouverture()") } },
                "PieceInfo" => dictionary! { "Illustrator" => dictionary! { "Private" => Object::string_literal("calques d'origine") } },
                "Thumb" => miniature,
                "Metadata" => xmp_page,
            }),
        );
        document.objects.insert(
            arbre,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let premier = document.new_object_id();
        let second = document.new_object_id();
        let signets = document.add_object(
            dictionary! { "Type" => "Outlines", "First" => premier, "Last" => second, "Count" => 2 },
        );
        document.objects.insert(
            premier,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Salaires"), "Parent" => signets, "Next" => second,
                "Dest" => vec![page.into(), "Fit".into()],
            }),
        );
        document.objects.insert(
            second,
            Object::Dictionary(dictionary! {
                "Title" => Object::string_literal("Annexe"), "Parent" => signets, "Prev" => premier,
                "Dest" => vec![page.into(), "Fit".into()],
            }),
        );
        let catalogue = document.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => arbre, "Outlines" => signets, "PageMode" => "UseOutlines",
            "Names" => dictionary! {
                "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("budget.xlsx"), budget.into()] },
                "JavaScript" => dictionary! { "Names" => vec![Object::string_literal("init"), dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("init()") }.into()] },
            },
            "OpenAction" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://exemple.fr/ouvert") },
            "OCProperties" => dictionary! {
                "OCGs" => vec![plan.into(), notes.into()],
                "D" => dictionary! { "OFF" => vec![notes.into()], "Order" => vec![plan.into(), notes.into()] },
            },
            "PieceInfo" => dictionary! { "Word" => dictionary! { "Private" => Object::string_literal("brouillon") } },
            "Metadata" => xmp_document,
        });
        let informations = document.add_object(dictionary! {
            "Title" => Object::string_literal("Budget 2027"), "Author" => Object::string_literal("Jean Dupont"),
            "Creator" => Object::string_literal("Microsoft Word"), "Producer" => Object::string_literal("Producteur PDF"),
            "CreationDate" => Object::string_literal("D:20260312143200+01'00'"), "Company" => texte_pdf("Eau sèche"),
            "Trapped" => "False",
        });
        document.trailer.set("Root", catalogue);
        document.trailer.set("Info", informations);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    const CONTENU: &str = "BT /F1 12 Tf 72 720 Td (Visible) Tj ET \
        /OC /oc1 BDC BT /F1 12 Tf 72 700 Td (Calque secret) Tj ET EMC \
        /OC /oc0 BDC BT /F1 12 Tf 72 680 Td (Plan garde) Tj ET EMC q 1 0 0 1 72 500 cm /Fm1 Do Q";

    /// Le PDF contient-il ces octets : dans une chaîne, ou dans un flux décompressé ?
    fn contient(pdf: &[u8], aiguille: &[u8]) -> bool {
        fn dans(objet: &Object, aiguille: &[u8]) -> bool {
            let trouve = |octets: &[u8]| octets.windows(aiguille.len()).any(|f| f == aiguille);
            match objet {
                Object::String(octets, _) => trouve(octets),
                Object::Array(liste) => liste.iter().any(|o| dans(o, aiguille)),
                Object::Dictionary(d) => d.iter().any(|(_, o)| dans(o, aiguille)),
                Object::Stream(flux) => {
                    flux.dict.iter().any(|(_, o)| dans(o, aiguille))
                        || trouve(
                            &flux
                                .decompressed_content()
                                .unwrap_or_else(|_| flux.content.clone()),
                        )
                }
                _ => false,
            }
        }
        let document = Document::load_mem(pdf).unwrap();
        document.objects.values().any(|o| dans(o, aiguille))
            || document.trailer.iter().any(|(_, o)| dans(o, aiguille))
    }

    fn texte_de_la_page(pdf: &[u8]) -> String {
        Document::load_mem(pdf)
            .unwrap()
            .extract_text(&[1])
            .unwrap_or_default()
    }

    const TOUT: Choix = Choix {
        informations: true,
        pieces_jointes: true,
        scripts: true,
        calques_masques: true,
        donnees_privees: true,
        commentaires: true,
        liens_internet: true,
        signets: true,
    };

    #[test]
    fn montre_ce_que_le_pdf_garde_en_plus_de_ses_pages() {
        let inventaire = inventaire(&pdf_plein(CONTENU), "essai.pdf").unwrap();
        let champ = |nom: &str| {
            inventaire
                .informations
                .iter()
                .find(|i| i.champ == nom)
                .map(|i| i.valeur.clone())
        };
        assert_eq!(champ("Auteur").as_deref(), Some("Jean Dupont"));
        assert_eq!(champ("Créé avec").as_deref(), Some("Microsoft Word"));
        assert_eq!(champ("Créé le").as_deref(), Some("12/03/2026 14:32"));
        assert_eq!(champ("Company").as_deref(), Some("Eau sèche"));
        assert_eq!(champ("Trapped"), None);
        assert_eq!(inventaire.auteurs_commentaires, ["Marie Okemba"]);
        assert_eq!(inventaire.metadonnees, 2);
        assert_eq!(
            inventaire.pieces_jointes,
            [
                PieceJointe {
                    nom: "budget.xlsx".into(),
                    taille: Some(19)
                },
                PieceJointe {
                    nom: "photo.jpg".into(),
                    taille: Some(17)
                },
            ]
        );
        // Le script de l'arbre des noms, celui du lien, celui de l'ouverture de la page, et
        // l'adresse ouverte avec le document.
        assert_eq!(inventaire.scripts, 4);
        assert_eq!(inventaire.calques_masques, ["Notes internes"]);
        assert_eq!(inventaire.donnees_privees, 3);
        assert_eq!(inventaire.commentaires, 1);
        assert_eq!(inventaire.liens_internet, 1);
        assert_eq!(inventaire.signets, 2);
        assert_eq!(inventaire.versions, 1);
        assert!(!inventaire.signe);
    }

    #[test]
    fn retire_tout_ce_qui_est_cache_et_garde_les_pages() {
        let (pdf, retrait) = retirer(&pdf_plein(CONTENU), "essai.pdf", TOUT).unwrap();
        assert_eq!(
            retrait,
            Retrait {
                apres: Inventaire {
                    versions: 1,
                    ..Inventaire::default()
                },
                calques_restants: Vec::new(),
            }
        );
        for cache in [
            b"Jean Dupont".as_slice(),
            b"Microsoft Word",
            b"budget confidentiel",
            b"photo de vacances",
            b"app.alert",
            b"ouverture()",
            b"init()",
            b"exemple.fr",
            b"Note privee",
            b"Marie Okemba",
            b"Calque secret",
            b"Forme du calque",
            b"Notes internes",
            b"calques d'origine",
            b"brouillon",
            b"Salaires",
        ] {
            assert!(!contient(&pdf, cache), "{}", String::from_utf8_lossy(cache));
        }
        let texte = texte_de_la_page(&pdf);
        assert!(
            texte.contains("Visible") && texte.contains("Plan garde"),
            "{texte}"
        );
        // Le calque visible reste un calque ; le lien qui lançait un script reste, sans action.
        assert!(contient(&pdf, b"Plan"));
        let document = Document::load_mem(&pdf).unwrap();
        let page = document.get_dictionary(document.get_pages()[&1]).unwrap();
        let annotations = page.get(b"Annots").unwrap().as_array().unwrap();
        assert_eq!(annotations.len(), 1);
        let lien = resoudre(&document, &annotations[0]).as_dict().unwrap();
        assert!(!lien.has(b"A"));
        assert!(document.catalog().unwrap().get(b"PageMode").is_err());
    }

    #[test]
    fn ne_retire_que_ce_qui_est_choisi() {
        let choix = Choix {
            informations: true,
            ..Choix::default()
        };
        let (_, retrait) = retirer(&pdf_plein(CONTENU), "essai.pdf", choix).unwrap();
        let apres = retrait.apres;
        assert!(apres.informations.is_empty());
        // Le commentaire reste, sans son auteur.
        assert!(apres.auteurs_commentaires.is_empty());
        assert_eq!(apres.metadonnees, 0);
        assert_eq!(apres.pieces_jointes.len(), 2);
        assert_eq!(apres.scripts, 4);
        assert_eq!(apres.calques_masques, ["Notes internes"]);
        assert_eq!(apres.donnees_privees, 3);
        assert_eq!(
            (apres.commentaires, apres.liens_internet, apres.signets),
            (1, 1, 2)
        );
    }

    #[test]
    fn efface_les_anciennes_versions() {
        let origine = pdf_plein(CONTENU);
        // Une deuxième version : le titre change ; l'ancien reste lisible dans le fichier.
        let base = pdf::charger(&origine, "essai.pdf").unwrap();
        let mut modifie = base.clone();
        let informations = modifie
            .trailer
            .get(b"Info")
            .unwrap()
            .as_reference()
            .unwrap();
        modifie
            .get_dictionary_mut(informations)
            .unwrap()
            .set("Title", Object::string_literal("Budget publie"));
        let deux_versions = pdf::ecrire_a_la_suite(&origine, &base, modifie).unwrap();
        assert!(deux_versions.windows(11).any(|f| f == b"Budget 2027"));
        let inventaire = inventaire(&deux_versions, "essai.pdf").unwrap();
        assert_eq!(inventaire.versions, 2);
        // Rien de choisi : le PDF est tout de même réécrit d'un seul tenant.
        let (pdf, retrait) = retirer(&deux_versions, "essai.pdf", Choix::default()).unwrap();
        assert_eq!(retrait.apres.versions, 1);
        assert!(!contient(&pdf, b"Budget 2027"));
        assert!(contient(&pdf, b"Budget publie"));
    }

    #[test]
    fn garde_un_calque_masque_mele_au_texte_et_le_dit() {
        // Le texte masqué est au milieu d'une ligne : le retirer décalerait « apres ».
        let contenu =
            "BT /F1 12 Tf 72 720 Td (Avant ) Tj /OC /oc1 BDC (secret) Tj EMC (apres) Tj ET";
        let choix = Choix {
            calques_masques: true,
            ..Choix::default()
        };
        let (pdf, retrait) = retirer(&pdf_plein(contenu), "essai.pdf", choix).unwrap();
        assert_eq!(retrait.calques_restants, [1]);
        assert_eq!(retrait.apres.calques_masques, ["Notes internes"]);
        assert!(contient(&pdf, b"secret"));
        // L'objet graphique du calque masqué, lui, ne peut pas être au milieu d'un texte : il part.
        assert!(!contient(&pdf, b"Forme du calque"));
    }

    #[test]
    fn suit_les_groupes_de_calques() {
        let mut document = Document::with_version("1.7");
        let allume = document
            .add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("A") });
        let eteint = document
            .add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("B") });
        let masques: HashSet<ObjectId> = [eteint].into();
        let groupe = |regle: &str| {
            Object::Dictionary(
                dictionary! { "Type" => "OCMD", "OCGs" => vec![allume.into(), eteint.into()], "P" => regle },
            )
        };
        assert!(visible(&document, &groupe("AnyOn"), &masques, 0));
        assert!(!visible(&document, &groupe("AllOn"), &masques, 0));
        assert!(visible(&document, &groupe("AnyOff"), &masques, 0));
        assert!(!visible(&document, &groupe("AllOff"), &masques, 0));
        let expression = Object::Dictionary(dictionary! {
            "Type" => "OCMD",
            "VE" => vec!["And".into(), allume.into(), vec!["Not".into(), eteint.into()].into()],
        });
        assert!(visible(&document, &expression, &masques, 0));
        assert!(!visible(&document, &Object::Reference(eteint), &masques, 0));
        assert!(visible(&document, &Object::Reference(allume), &masques, 0));
    }
}
