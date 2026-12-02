//! Commentaires déjà présents dans un PDF reçu (0.6.0) : les lister pour le lecteur (sorte, auteur,
//! date, texte, place sur la page affichée), et les retoucher : en supprimer, en changer le texte.
//!
//! Leurs fils de discussion (1.2.0) : à quel commentaire répond une réponse (/IRT), le statut donné
//! à un commentaire (Accepté, Refusé, Annulé, Terminé), et de nouvelles réponses ou de nouveaux
//! statuts, écrits comme la norme le prévoit (ISO 32000, 12.5.6.3 et 12.5.6.4), pour qu'Acrobat et
//! les autres lecteurs les lisent aussi.
//!
//! Les retouches se font sur la copie en mémoire du PDF (`memoire::retoucher`), toujours depuis
//! son contenu d'origine : le lecteur les montre aussitôt, le PDF annoté enregistré (et
//! l'impression) les garde, et l'original n'est jamais modifié.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat, dictionary};
use serde::{Deserialize, Serialize};

use crate::annotations::{rattacher, texte_pdf};
use crate::geometrie::{Cadre, boite, rectangle, resoudre};
use crate::signatures::date_pdf;

/// Commentaires lus au plus : un PDF qui en aurait des milliers reste lisible.
const COMMENTAIRES_MAX: usize = 5000;
/// Longueur gardée d'un texte de commentaire, en caractères.
const TEXTE_MAX: usize = 4000;
/// Les annotations qui ne sont pas des commentaires : liens, champs de formulaire, bulles
/// (« Popup », la fenêtre d'un commentaire), repères d'imprimerie, filigranes.
pub(crate) const PAS_DES_COMMENTAIRES: [&[u8]; 7] = [
    b"Link",
    b"Widget",
    b"Popup",
    b"PrinterMark",
    b"TrapNet",
    b"Watermark",
    b"3D",
];
/// Indicateur « Hidden » d'une annotation : ni affichée, ni imprimée.
const CACHEE: i64 = 2;
/// Indicateurs d'une réponse, comme ceux d'une note : imprimée, à taille et à angle fixes (Print,
/// NoZoom, NoRotate). Un statut est en plus caché : la norme le lit, la page ne le montre pas.
const COMME_UNE_NOTE: i64 = 4 | 8 | 16;
/// Les états du modèle « Review » de la norme (12.5.6.3), et leur nom pour l'utilisateur.
const ETATS_REVUE: [(&str, &str); 5] = [
    ("None", "Aucun"),
    ("Accepted", "Accepté"),
    ("Rejected", "Refusé"),
    ("Cancelled", "Annulé"),
    ("Completed", "Terminé"),
];
/// Côté de la place d'une réponse (celui d'une icône de note), au coin haut gauche du commentaire.
const COTE_REPONSE: f64 = 20.0;
/// Longueur gardée du nom de l'auteur d'une réponse.
const AUTEUR_MAX: usize = 200;

/// Le statut donné à un commentaire (modèle « Review ») : le dernier, avec son auteur et sa date.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Statut {
    /// « None », « Accepted », « Rejected », « Cancelled » ou « Completed ».
    pub etat: String,
    pub auteur: String,
    pub date: Option<String>,
}

/// Un commentaire du PDF, pour la liste du lecteur ; place en points de la page affichée (depuis
/// son coin en haut à gauche, comme les mots et les annotations du lecteur).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commentaire {
    /// Repère stable dans le PDF d'origine : « 12 0 » (l'objet de l'annotation), ou « p2-5 » (la
    /// sixième annotation de la page 3, écrite dans la page même).
    pub id: String,
    /// À partir de 0.
    pub page: usize,
    /// Sorte PDF : Text (note), Highlight, Underline, StrikeOut, Squiggly, FreeText, Square,
    /// Circle, Line, Polygon, PolyLine, Ink, Stamp, Caret, FileAttachment…
    pub sorte: String,
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
    pub texte: String,
    pub auteur: String,
    /// « 24/11/2026 09:15 », d'après la date de modification (ou de création).
    pub date: Option<String>,
    pub couleur: Option<[u8; 3]>,
    /// Réponse à un autre commentaire (/IRT ; pas un simple regroupement, /RT /Group).
    pub reponse: bool,
    /// Le commentaire auquel il répond, quand c'est un objet du PDF : son repère.
    pub parent: Option<String>,
    /// Le dernier statut qu'il a reçu (Accepté, Refusé…), s'il en a reçu un.
    pub statut: Option<Statut>,
    /// On peut lui répondre, lui donner un statut : c'est un objet du PDF, qu'une réponse désigne.
    pub repondable: bool,
    /// Son texte peut changer sans redessiner le commentaire : tous, sauf le texte posé sur la
    /// page (FreeText), dont l'apparence montre le texte.
    pub modifiable: bool,
}

/// Les retouches demandées par le lecteur, toujours appliquées au PDF d'origine.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Retouches {
    /// Repères des commentaires supprimés (leur bulle et leurs réponses partent avec eux).
    pub supprimes: Vec<String>,
    /// Nouveau texte de commentaires : (repère, texte).
    pub textes: Vec<(String, String)>,
    /// Champs du formulaire remplis (0.7.0) : (nom complet, valeur).
    #[serde(default)]
    pub champs: Vec<(String, crate::formulaires::Valeur)>,
    /// Réponses écrites dans le lecteur (1.2.0), dans leur ordre.
    #[serde(default)]
    pub reponses: Vec<NouvelleReponse>,
    /// Statuts donnés dans le lecteur (1.2.0) : un par commentaire au plus.
    #[serde(default)]
    pub statuts: Vec<NouveauStatut>,
    /// Images de la page déplacées, agrandies, remplacées ou supprimées (1.3.0), une par image.
    #[serde(default)]
    pub images: Vec<crate::images_edition::RetoucheImage>,
    /// Les signets du PDF, tels que le lecteur les a laissés (1.5.0) ; aucun : ceux du PDF.
    #[serde(default)]
    pub signets: Option<Vec<crate::signets::SignetEdite>>,
    /// Les liens du PDF qui mènent ailleurs (1.5.0) : un par lien au plus.
    #[serde(default)]
    pub liens: Vec<crate::liens::LienModifie>,
}

/// Une réponse à un commentaire du PDF.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NouvelleReponse {
    /// Le repère du commentaire (« 12 0 »).
    pub cible: String,
    pub texte: String,
    pub auteur: String,
    /// Une date PDF : « D:20261201121500+01'00' ».
    pub date: String,
}

/// Un statut donné à un commentaire du PDF.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NouveauStatut {
    pub cible: String,
    /// Un état du modèle « Review » : « None », « Accepted », « Rejected », « Cancelled » ou
    /// « Completed ».
    pub etat: String,
    pub auteur: String,
    pub date: String,
}

impl Retouches {
    pub fn vides(&self) -> bool {
        self.supprimes.is_empty()
            && self.textes.is_empty()
            && self.champs.is_empty()
            && self.reponses.is_empty()
            && self.statuts.is_empty()
            && self.images.is_empty()
            && self.signets.is_none()
            && self.liens.is_empty()
    }
}

fn repere_objet((numero, generation): ObjectId) -> String {
    format!("{numero} {generation}")
}

/// L'objet désigné par un repère « 12 0 » (pas par « p2-5 », une annotation écrite dans sa page).
fn objet_de(repere: &str) -> Option<ObjectId> {
    let (numero, generation) = repere.split_once(' ')?;
    Some((numero.parse().ok()?, generation.parse().ok()?))
}

/// Le repère d'une annotation, d'après sa place dans le tableau /Annots de sa page.
pub(crate) fn repere(entree: &Object, page: usize, position: usize) -> String {
    match entree {
        Object::Reference(id) => repere_objet(*id),
        _ => format!("p{page}-{position}"),
    }
}

/// Le tableau /Annots d'une page (écrit dans la page, ou objet à part).
pub(crate) fn annotations_de<'a>(
    document: &'a Document,
    page: &'a Dictionary,
) -> Option<&'a Vec<Object>> {
    page.get(b"Annots")
        .ok()
        .map(|o| resoudre(document, o))
        .and_then(|o| o.as_array().ok())
}

fn nom<'a>(document: &'a Document, dictionnaire: &'a Dictionary, cle: &[u8]) -> Option<&'a [u8]> {
    dictionnaire
        .get(cle)
        .ok()
        .map(|o| resoudre(document, o))
        .and_then(|o| o.as_name().ok())
}

/// Un texte de l'annotation (contenu, auteur), d'une ligne par paragraphe, sans caractères de contrôle.
fn texte(document: &Document, dictionnaire: &Dictionary, cle: &[u8]) -> String {
    let brut = dictionnaire
        .get(cle)
        .ok()
        .map(|o| resoudre(document, o))
        .and_then(|o| lopdf::decode_text_string(o).ok())
        .unwrap_or_default();
    brut.replace("\r\n", "\n")
        .replace('\r', "\n")
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(TEXTE_MAX)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Une date PDF (« D:20261124091500+01'00' ») écrite pour l'utilisateur : « 24/11/2026 09:15 ».
pub(crate) fn date_lisible(date: &str) -> Option<String> {
    let chiffres: String = date
        .trim()
        .trim_start_matches("D:")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    if chiffres.len() < 8 {
        return None;
    }
    let (annee, mois, jour) = (&chiffres[0..4], &chiffres[4..6], &chiffres[6..8]);
    let valide =
        |valeur: &str, max: u32| valeur.parse::<u32>().is_ok_and(|n| (1..=max).contains(&n));
    if !valide(mois, 12) || !valide(jour, 31) {
        return None;
    }
    let mut lisible = format!("{jour}/{mois}/{annee}");
    if chiffres.len() >= 12 {
        lisible.push_str(&format!(" {}:{}", &chiffres[8..10], &chiffres[10..12]));
    }
    Some(lisible)
}

fn date(document: &Document, dictionnaire: &Dictionary) -> Option<String> {
    [b"M".as_slice(), b"CreationDate".as_slice()]
        .into_iter()
        .find_map(|cle| {
            let brut = dictionnaire.get(cle).ok().map(|o| resoudre(document, o))?;
            date_lisible(&lopdf::decode_text_string(brut).ok()?)
        })
}

/// La couleur (/C) : gris, RVB ou CMJN, de 0 à 1.
fn couleur(document: &Document, dictionnaire: &Dictionary) -> Option<[u8; 3]> {
    let valeurs: Vec<f64> = dictionnaire
        .get(b"C")
        .ok()
        .map(|o| resoudre(document, o))?
        .as_array()
        .ok()?
        .iter()
        .map(|v| {
            resoudre(document, v)
                .as_float()
                .ok()
                .map(|f| f64::from(f).clamp(0.0, 1.0))
        })
        .collect::<Option<_>>()?;
    let octet = |v: f64| (v * 255.0).round() as u8;
    match valeurs.as_slice() {
        [gris] => Some([octet(*gris); 3]),
        [r, v, b] => Some([octet(*r), octet(*v), octet(*b)]),
        [c, m, j, n] => Some([
            octet((1.0 - c) * (1.0 - n)),
            octet((1.0 - m) * (1.0 - n)),
            octet((1.0 - j) * (1.0 - n)),
        ]),
        _ => None,
    }
}

/// Un nom ou un texte : /State et /StateModel sont des textes, que certains logiciels écrivent en
/// noms.
fn nom_ou_texte(document: &Document, dictionnaire: &Dictionary, cle: &[u8]) -> Option<String> {
    match resoudre(document, dictionnaire.get(cle).ok()?) {
        Object::Name(nom) => Some(String::from_utf8_lossy(nom).into_owned()),
        valeur => lopdf::decode_text_string(valeur).ok(),
    }
}

/// Un changement d'état (12.5.6.3) : une annotation qui donne un état à celle à laquelle elle
/// « répond », sans être elle-même un commentaire.
fn est_un_etat(annotation: &Dictionary) -> bool {
    annotation.has(b"State") || annotation.has(b"StateModel")
}

/// La date d'une annotation telle qu'elle est écrite (/M, sinon /CreationDate).
fn date_brute(document: &Document, dictionnaire: &Dictionary) -> Option<String> {
    [b"M".as_slice(), b"CreationDate".as_slice()]
        .into_iter()
        .find_map(|cle| {
            lopdf::decode_text_string(resoudre(document, dictionnaire.get(cle).ok()?)).ok()
        })
}

/// Le dernier statut (modèle « Review ») de chaque commentaire, d'après les changements d'état du
/// PDF. Un changement « répond » au commentaire, ou au changement précédent du même auteur (la
/// norme les enchaîne) : la chaîne est remontée jusqu'au commentaire. Le plus récent l'emporte ; à
/// date égale, le dernier écrit.
fn statuts(document: &Document) -> HashMap<ObjectId, Statut> {
    struct Changement {
        cible: ObjectId,
        revue: bool,
        etat: String,
        auteur: String,
        date: Option<String>,
    }
    let mut changements: Vec<(Option<ObjectId>, Changement)> = Vec::new();
    for id_page in document.get_pages().into_values() {
        let Ok(page) = document.get_dictionary(id_page) else {
            continue;
        };
        for entree in annotations_de(document, page).into_iter().flatten() {
            let Object::Dictionary(annotation) = resoudre(document, entree) else {
                continue;
            };
            let Some(cible) = annotation
                .get(b"IRT")
                .ok()
                .and_then(|o| o.as_reference().ok())
                .filter(|_| est_un_etat(annotation))
            else {
                continue;
            };
            let etat = nom_ou_texte(document, annotation, b"State").unwrap_or_default();
            // Le modèle « Review » : écrit, ou sous-entendu par l'état.
            let revue = match nom_ou_texte(document, annotation, b"StateModel") {
                Some(modele) => modele == "Review",
                None => ETATS_REVUE.iter().any(|(nom, _)| *nom == etat),
            };
            changements.push((
                entree.as_reference().ok(),
                Changement {
                    cible,
                    revue,
                    etat: if etat.is_empty() { "None".into() } else { etat },
                    auteur: texte(document, annotation, b"T"),
                    date: date_brute(document, annotation),
                },
            ));
        }
    }
    let suivants: HashMap<ObjectId, ObjectId> = changements
        .iter()
        .filter_map(|(id, changement)| Some(((*id)?, changement.cible)))
        .collect();
    let mut derniers: HashMap<ObjectId, ((Option<i64>, usize), Statut)> = HashMap::new();
    for (rang, (_, changement)) in changements.into_iter().enumerate() {
        if !changement.revue {
            continue;
        }
        // Remonter la chaîne jusqu'au commentaire, sans tourner en rond dans un PDF mal fait.
        let mut racine = changement.cible;
        for _ in 0..64 {
            match suivants.get(&racine) {
                Some(&cible) => racine = cible,
                None => break,
            }
        }
        let ordre = (changement.date.as_deref().and_then(date_pdf), rang);
        if derniers
            .get(&racine)
            .is_none_or(|(precedent, _)| ordre >= *precedent)
        {
            let statut = Statut {
                etat: changement.etat,
                auteur: changement.auteur,
                date: changement.date.as_deref().and_then(date_lisible),
            };
            derniers.insert(racine, (ordre, statut));
        }
    }
    derniers
        .into_iter()
        .map(|(id, (_, statut))| (id, statut))
        .collect()
}

/// Les commentaires du PDF, page après page, dans l'ordre de leur page.
pub fn commentaires(document: &Document) -> Vec<Commentaire> {
    let statuts = statuts(document);
    let mut liste = Vec::new();
    for (rang, (_, id_page)) in document.get_pages().into_iter().enumerate() {
        let Ok(page) = document.get_dictionary(id_page) else {
            continue;
        };
        let Some(annotations) = annotations_de(document, page) else {
            continue;
        };
        let cadre = Cadre::de_page(document, page);
        let vers_vue = cadre.vers_vue();
        let (_, hauteur_page) = cadre.taille_vue();
        for (position, entree) in annotations.iter().enumerate() {
            if liste.len() >= COMMENTAIRES_MAX {
                return liste;
            }
            let Object::Dictionary(annotation) = resoudre(document, entree) else {
                continue;
            };
            let Some(sorte) = nom(document, annotation, b"Subtype") else {
                continue;
            };
            // Un changement d'état n'est pas un commentaire : il donne son statut à un autre.
            if PAS_DES_COMMENTAIRES.contains(&sorte) || est_un_etat(annotation) {
                continue;
            }
            let drapeaux = annotation
                .get(b"F")
                .ok()
                .map(|o| resoudre(document, o))
                .and_then(|o| o.as_i64().ok())
                .unwrap_or(0);
            if drapeaux & CACHEE != 0 {
                continue;
            }
            let Some([x0, y0, x1, y1]) = annotation
                .get(b"Rect")
                .ok()
                .and_then(|r| rectangle(document, r))
            else {
                continue;
            };
            let [gauche, bas, droite, haut] =
                boite(vers_vue, &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
            let reponse = annotation.has(b"IRT")
                && nom(document, annotation, b"RT") != Some(b"Group".as_slice());
            let objet = entree.as_reference().ok();
            liste.push(Commentaire {
                id: repere(entree, rang, position),
                page: rang,
                sorte: String::from_utf8_lossy(sorte).into_owned(),
                x: gauche,
                y: hauteur_page - haut,
                largeur: droite - gauche,
                hauteur: haut - bas,
                texte: texte(document, annotation, b"Contents"),
                auteur: texte(document, annotation, b"T"),
                date: date(document, annotation),
                couleur: couleur(document, annotation),
                reponse,
                parent: annotation
                    .get(b"IRT")
                    .ok()
                    .and_then(|o| o.as_reference().ok())
                    .filter(|_| reponse)
                    .map(repere_objet),
                statut: objet.and_then(|id| statuts.get(&id).cloned()),
                repondable: objet.is_some(),
                modifiable: sorte != b"FreeText",
            });
        }
    }
    liste
}

/// Applique les retouches : commentaires supprimés (avec leur bulle et, d'une génération à
/// l'autre, les réponses qui leur sont faites), textes changés. Les autres annotations (liens,
/// champs de formulaire) restent telles quelles.
pub fn retoucher(document: &mut Document, retouches: &Retouches) {
    let textes: HashMap<&str, &str> = retouches
        .textes
        .iter()
        .map(|(id, texte)| (id.as_str(), texte.as_str()))
        .collect();
    let mut supprimes: HashSet<String> = retouches.supprimes.iter().cloned().collect();
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();

    // Les réponses à un commentaire supprimé partent avec lui (et les réponses à ces réponses).
    loop {
        let mut ajoutes = false;
        for &id_page in &pages {
            let Ok(page) = document.get_dictionary(id_page) else {
                continue;
            };
            for entree in annotations_de(document, page).into_iter().flatten() {
                let (Object::Reference(id), Object::Dictionary(annotation)) =
                    (entree, resoudre(document, entree))
                else {
                    continue;
                };
                let parent = annotation
                    .get(b"IRT")
                    .ok()
                    .and_then(|o| o.as_reference().ok());
                if parent.is_some_and(|parent| supprimes.contains(&repere_objet(parent)))
                    && supprimes.insert(repere_objet(*id))
                {
                    ajoutes = true;
                }
            }
        }
        if !ajoutes {
            break;
        }
    }

    for (rang, &id_page) in pages.iter().enumerate() {
        let Ok(page) = document.get_dictionary(id_page) else {
            continue;
        };
        let Some(annotations) = annotations_de(document, page).cloned() else {
            continue;
        };
        let tableau_a_part = page.get(b"Annots").ok().and_then(|o| o.as_reference().ok());
        // Les bulles des commentaires supprimés.
        let bulles: HashSet<ObjectId> = annotations
            .iter()
            .enumerate()
            .filter(|(position, entree)| supprimes.contains(&repere(entree, rang, *position)))
            .filter_map(|(_, entree)| match resoudre(document, entree) {
                Object::Dictionary(annotation) => annotation
                    .get(b"Popup")
                    .ok()
                    .and_then(|o| o.as_reference().ok()),
                _ => None,
            })
            .collect();
        let mut gardees = Vec::with_capacity(annotations.len());
        // Une annotation écrite dans la page même, dont le texte change : le tableau est réécrit.
        let mut ecrite_changee = false;
        for (position, entree) in annotations.iter().enumerate() {
            let id = repere(entree, rang, position);
            if supprimes.contains(&id)
                || matches!(entree, Object::Reference(objet) if bulles.contains(objet))
            {
                continue;
            }
            let mut entree = entree.clone();
            if let Some(nouveau) = textes.get(id.as_str()) {
                match &mut entree {
                    Object::Reference(objet) => {
                        if let Ok(annotation) = document.get_dictionary_mut(*objet) {
                            annotation.set("Contents", texte_pdf(nouveau));
                        }
                    }
                    Object::Dictionary(annotation) => {
                        annotation.set("Contents", texte_pdf(nouveau));
                        ecrite_changee = true;
                    }
                    _ => {}
                }
            }
            gardees.push(entree);
        }
        if gardees.len() == annotations.len() && !ecrite_changee {
            continue;
        }
        match tableau_a_part {
            Some(tableau) => {
                document.objects.insert(tableau, Object::Array(gardees));
            }
            None => {
                if let Ok(page) = document.get_dictionary_mut(id_page) {
                    page.set("Annots", Object::Array(gardees));
                }
            }
        }
    }

    // Les réponses et les statuts (1.2.0) : de nouvelles notes « en réponse » (/IRT) au
    // commentaire, sur sa page. Un statut porte son état (/State, /StateModel) et reste caché.
    for reponse in &retouches.reponses {
        let texte = reponse.texte.trim();
        if texte.is_empty() {
            continue;
        }
        repondre(
            document,
            &reponse.cible,
            &supprimes,
            (&reponse.auteur, &reponse.date),
            |annotation| {
                annotation.set("Contents", texte_pdf(texte));
                annotation.set("RT", "R");
            },
        );
    }
    for statut in &retouches.statuts {
        let Some((etat, libelle)) = ETATS_REVUE.iter().find(|(etat, _)| *etat == statut.etat)
        else {
            continue;
        };
        repondre(
            document,
            &statut.cible,
            &supprimes,
            (&statut.auteur, &statut.date),
            |annotation| {
                annotation.set("Contents", texte_pdf(&format!("Statut : {libelle}")));
                annotation.set("State", texte_pdf(etat));
                annotation.set("StateModel", texte_pdf("Review"));
                annotation.set("F", COMME_UNE_NOTE | CACHEE);
            },
        );
    }
}

/// Ajoute sur la page du commentaire `cible` (un repère d'objet) une note qui lui « répond »
/// (/IRT), de l'auteur et à la date donnés ; `completer` la termine. Sur une note, elle prend sa
/// place ; sur un autre commentaire, celle d'une icône à son coin haut gauche. Rien si le
/// commentaire n'est pas un objet du PDF, a été supprimé, ou n'est sur aucune page.
fn repondre(
    document: &mut Document,
    cible: &str,
    supprimes: &HashSet<String>,
    (auteur, date): (&str, &str),
    completer: impl FnOnce(&mut Dictionary),
) {
    let Some(id) = objet_de(cible).filter(|_| !supprimes.contains(cible)) else {
        return;
    };
    let Some(id_page) = document.get_pages().into_values().find(|&page| {
        document
            .get_dictionary(page)
            .ok()
            .and_then(|page| annotations_de(document, page))
            .is_some_and(|annotations| {
                annotations
                    .iter()
                    .any(|entree| entree.as_reference().ok() == Some(id))
            })
    }) else {
        return;
    };
    let Ok(commentaire) = document.get_dictionary(id) else {
        return;
    };
    let Some([x0, y0, x1, y1]) = commentaire
        .get(b"Rect")
        .ok()
        .and_then(|r| rectangle(document, r))
    else {
        return;
    };
    let place = if nom(document, commentaire, b"Subtype") == Some(b"Text".as_slice()) {
        [x0, y0, x1, y1]
    } else {
        let (gauche, haut) = (x0.min(x1), y0.max(y1));
        [gauche, haut - COTE_REPONSE, gauche + COTE_REPONSE, haut]
    };
    let couleur = commentaire
        .get(b"C")
        .ok()
        .map(|c| resoudre(document, c).clone());
    let date = date_valide(date);
    let mut annotation = dictionary! {
        "Type" => "Annot",
        "Subtype" => "Text",
        "Rect" => place.iter().map(|v| Object::Real(*v as f32)).collect::<Vec<_>>(),
        "IRT" => Object::Reference(id),
        "Name" => "Comment",
        "M" => Object::String(date.clone().into_bytes(), StringFormat::Literal),
        "CreationDate" => Object::String(date.into_bytes(), StringFormat::Literal),
        "F" => COMME_UNE_NOTE,
        "Open" => false,
    };
    let auteur: String = auteur.trim().chars().take(AUTEUR_MAX).collect();
    if !auteur.is_empty() {
        annotation.set("T", texte_pdf(&auteur));
    }
    if let Some(couleur) = couleur {
        annotation.set("C", couleur);
    }
    completer(&mut annotation);
    // Une page illisible garde ses annotations telles quelles : rien à y ajouter.
    let _ = rattacher(document, id_page, annotation);
}

/// La date reçue, si c'est une date PDF complète (« D:20261201121500+01'00' », ou en temps
/// universel, « …Z ») ; sinon celle du moment, en temps universel.
fn date_valide(date: &str) -> String {
    let fuseau_valide = |fuseau: &[u8]| match fuseau {
        [] | [b'Z'] => true,
        [signe, h1, h2, b'\'', m1, m2, reste @ ..] => {
            matches!(signe, b'+' | b'-')
                && [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit())
                && matches!(reste, [] | [b'\''])
        }
        _ => false,
    };
    let valide = date.strip_prefix("D:").is_some_and(|reste| {
        let octets = reste.as_bytes();
        octets.len() >= 14
            && octets[..14].iter().all(u8::is_ascii_digit)
            && fuseau_valide(&octets[14..])
    }) && date_lisible(date).is_some();
    if valide {
        return date.to_string();
    }
    let secondes = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duree| duree.as_secs() as i64);
    let chiffres: String = crate::cms::iso(secondes)
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    format!("D:{chiffres}Z")
}

#[cfg(test)]
mod tests {
    use lopdf::{StringFormat, dictionary};

    use super::*;
    use crate::essais::pdf_herite;

    /// Un PDF « reçu » : sur la première page, une note avec sa bulle et une réponse, un
    /// surlignage avec sa bulle, un texte posé écrit dans la page, un lien et un commentaire caché ;
    /// une rature sur la seconde page.
    fn pdf_commente() -> Document {
        let mut document = crate::pdf::charger(&pdf_herite(2, "Facture"), "facture.pdf").unwrap();
        let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
        let chaine = |texte: &str| Object::String(texte.as_bytes().to_vec(), StringFormat::Literal);
        let note = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![500.into(), 700.into(), 520.into(), 720.into()],
            "Contents" => texte_pdf("À vérifier : le montant"), "T" => texte_pdf("Comptabilité"),
            "M" => chaine("D:20261124091500+01'00'"), "C" => vec![1.into(), Object::Real(0.82), Object::Real(0.2)],
        });
        let bulle_note = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Popup", "Rect" => vec![520.into(), 600.into(), 590.into(), 700.into()], "Parent" => note,
        });
        document
            .get_dictionary_mut(note)
            .unwrap()
            .set("Popup", bulle_note);
        let reponse = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => vec![500.into(), 700.into(), 520.into(), 720.into()],
            "Contents" => texte_pdf("C'est vérifié"), "T" => chaine("Direction"), "IRT" => note,
        });
        let surlignage = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Highlight", "Rect" => vec![72.into(), 715.into(), 300.into(), 745.into()],
            "Contents" => texte_pdf("Net à payer"), "CreationDate" => chaine("D:20261123"),
        });
        let bulle_surlignage = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Popup", "Rect" => vec![300.into(), 600.into(), 400.into(), 700.into()], "Parent" => surlignage,
        });
        document
            .get_dictionary_mut(surlignage)
            .unwrap()
            .set("Popup", bulle_surlignage);
        let lien = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Link", "Rect" => vec![72.into(), 100.into(), 200.into(), 120.into()],
        });
        let cache = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Square", "Rect" => vec![10.into(), 10.into(), 50.into(), 50.into()], "F" => 2,
        });
        let pose = Object::Dictionary(dictionary! {
            "Type" => "Annot", "Subtype" => "FreeText", "Rect" => vec![100.into(), 400.into(), 200.into(), 420.into()],
            "Contents" => texte_pdf("Payé"),
        });
        document.get_dictionary_mut(pages[0]).unwrap().set(
            "Annots",
            vec![
                note.into(),
                bulle_note.into(),
                reponse.into(),
                surlignage.into(),
                bulle_surlignage.into(),
                pose,
                lien.into(),
                cache.into(),
            ],
        );
        // Sur la seconde page, le tableau /Annots est un objet à part.
        let rature = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "StrikeOut", "Rect" => vec![72.into(), 715.into(), 200.into(), 745.into()],
            "C" => vec![Object::Real(0.0), Object::Real(1.0), Object::Real(1.0), Object::Real(0.0)],
        });
        let tableau = document.add_object(Object::Array(vec![rature.into()]));
        document
            .get_dictionary_mut(pages[1])
            .unwrap()
            .set("Annots", tableau);
        document
    }

    #[test]
    fn lit_les_commentaires_d_un_pdf_recu() {
        let liste = commentaires(&pdf_commente());
        let sortes: Vec<(usize, &str)> = liste.iter().map(|c| (c.page, c.sorte.as_str())).collect();
        assert_eq!(
            sortes,
            vec![
                (0, "Text"),
                (0, "Text"),
                (0, "Highlight"),
                (0, "FreeText"),
                (1, "StrikeOut")
            ],
            "ni bulles, ni lien, ni commentaire caché"
        );
        let note = &liste[0];
        assert_eq!(note.texte, "À vérifier : le montant");
        assert_eq!(note.auteur, "Comptabilité");
        assert_eq!(note.date.as_deref(), Some("24/11/2026 09:15"));
        assert_eq!(note.couleur, Some([255, 209, 51]));
        // Rect [500 700 520 720] sur une page de 842 points : 122 points sous son haut.
        assert_eq!(
            (note.x, note.y, note.largeur, note.hauteur),
            (500.0, 122.0, 20.0, 20.0)
        );
        assert!(!note.reponse && liste[1].reponse);
        assert_eq!(liste[2].date.as_deref(), Some("23/11/2026"));
        assert_eq!(
            liste[3].id, "p0-5",
            "écrit dans la page : repéré par sa place"
        );
        assert!(
            !liste[3].modifiable,
            "le texte posé se montre par son apparence"
        );
        assert_eq!(liste[4].couleur, Some([255, 0, 0]), "CMJN");
    }

    #[test]
    fn supprime_un_commentaire_avec_sa_bulle_et_ses_reponses_et_change_un_texte() {
        let mut document = pdf_commente();
        let avant = commentaires(&document);
        let (note, surlignage, pose) = (
            avant[0].id.clone(),
            avant[2].id.clone(),
            avant[3].id.clone(),
        );
        retoucher(
            &mut document,
            &Retouches {
                supprimes: vec![note, pose],
                textes: vec![(surlignage.clone(), "Net à payer : vérifié".into())],
                ..Retouches::default()
            },
        );
        let apres = commentaires(&document);
        let restes: Vec<(&str, &str)> = apres
            .iter()
            .map(|c| (c.sorte.as_str(), c.texte.as_str()))
            .collect();
        assert_eq!(
            restes,
            vec![("Highlight", "Net à payer : vérifié"), ("StrikeOut", "")]
        );
        assert_eq!(
            apres[0].id, surlignage,
            "les repères des objets ne changent pas"
        );
        // Sur la première page restent le surlignage, sa bulle, le lien et le commentaire caché.
        let premiere = document.get_pages().into_values().next().unwrap();
        let tableau = document
            .get_dictionary(premiere)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(tableau.len(), 4);
    }

    #[test]
    fn retouche_aussi_un_tableau_d_annotations_a_part() {
        let mut document = pdf_commente();
        let rature = commentaires(&document)[4].id.clone();
        retoucher(
            &mut document,
            &Retouches {
                supprimes: vec![rature],
                textes: vec![],
                ..Retouches::default()
            },
        );
        assert_eq!(
            commentaires(&document)
                .iter()
                .filter(|c| c.page == 1)
                .count(),
            0
        );
        assert!(Retouches::default().vides());
    }

    /// L'annotation du PDF désignée par un repère d'objet.
    fn annotation<'a>(document: &'a Document, repere: &str) -> &'a Dictionary {
        document.get_dictionary(objet_de(repere).unwrap()).unwrap()
    }

    #[test]
    fn suit_les_fils_et_lit_le_dernier_statut_en_remontant_la_chaine() {
        let mut document = pdf_commente();
        let note = objet_de(&commentaires(&document)[0].id).unwrap();
        let chaine = |texte: &str| Object::String(texte.as_bytes().to_vec(), StringFormat::Literal);
        let rect = || vec![500.into(), 700.into(), 520.into(), 720.into()];
        let accepte = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => rect(), "IRT" => note, "F" => 30,
            "State" => chaine("Accepted"), "StateModel" => chaine("Review"), "T" => chaine("Direction"),
            "M" => chaine("D:20261125100000+01'00'"),
        });
        // Le changement suivant du même auteur répond au précédent (la norme les enchaîne) ; ici
        // écrit en noms, comme le font certains logiciels.
        let termine = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => rect(), "IRT" => accepte, "F" => 30,
            "State" => "Completed", "StateModel" => "Review", "T" => chaine("Direction"),
            "M" => chaine("D:20261126100000+01'00'"),
        });
        // Plus ancien, d'un autre auteur : il ne l'emporte pas.
        let refuse = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => rect(), "IRT" => note, "F" => 30,
            "State" => chaine("Rejected"), "StateModel" => chaine("Review"), "T" => texte_pdf("Comptabilité"),
            "M" => chaine("D:20261124100000+01'00'"),
        });
        // Une coche (modèle « Marked »), visible : ni un commentaire, ni un statut.
        let coche = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "Rect" => rect(), "IRT" => note,
            "State" => chaine("Marked"), "StateModel" => chaine("Marked"), "T" => texte_pdf("Comptabilité"),
        });
        let premiere = document.get_pages().into_values().next().unwrap();
        let liste = document
            .get_dictionary_mut(premiere)
            .unwrap()
            .get_mut(b"Annots")
            .unwrap()
            .as_array_mut()
            .unwrap();
        liste.extend([termine, refuse, accepte, coche].map(Object::Reference));

        let liste = commentaires(&document);
        assert_eq!(liste.len(), 5, "les changements d'état ne sont pas listés");
        let statut = liste[0].statut.clone().unwrap();
        assert_eq!(
            (
                statut.etat.as_str(),
                statut.auteur.as_str(),
                statut.date.as_deref()
            ),
            ("Completed", "Direction", Some("26/11/2026 10:00"))
        );
        // La réponse de la Direction est rattachée à la note.
        assert_eq!(liste[1].parent.as_deref(), Some(liste[0].id.as_str()));
        assert_eq!(liste[0].parent, None);
        assert!(
            liste[0].repondable && !liste[3].repondable,
            "« p0-5 » est écrit dans sa page"
        );
    }

    #[test]
    fn repond_a_un_commentaire_et_lui_donne_un_statut_comme_le_prevoit_la_norme() {
        let mut document = pdf_commente();
        let avant = commentaires(&document);
        let (note, surlignage, pose) = (
            avant[0].id.clone(),
            avant[2].id.clone(),
            avant[3].id.clone(),
        );
        let date = "D:20261201121500+01'00'";
        let reponse = |cible: &str, texte: &str, date: &str| NouvelleReponse {
            cible: cible.into(),
            texte: texte.into(),
            auteur: "Jeanne Martin".into(),
            date: date.into(),
        };
        let statut = |cible: &str, etat: &str| NouveauStatut {
            cible: cible.into(),
            etat: etat.into(),
            auteur: "Jeanne Martin".into(),
            date: date.into(),
        };
        let retouches = Retouches {
            reponses: vec![
                reponse(&note, "  Merci, c'est noté.  ", date),
                reponse(&surlignage, "Montant juste", "pas une date"),
                // Ni à un commentaire écrit dans sa page, ni sans texte.
                reponse(&pose, "Impossible", date),
                reponse(&note, "   ", date),
            ],
            statuts: vec![statut(&note, "Accepted"), statut(&surlignage, "Approved")],
            ..Retouches::default()
        };
        assert!(!retouches.vides());
        retoucher(&mut document, &retouches);

        let apres = commentaires(&document);
        let fils: Vec<(Option<&str>, &str, &str)> = apres
            .iter()
            .filter(|c| c.reponse)
            .map(|c| (c.parent.as_deref(), c.texte.as_str(), c.auteur.as_str()))
            .collect();
        assert_eq!(
            fils,
            vec![
                (Some(note.as_str()), "C'est vérifié", "Direction"),
                (Some(note.as_str()), "Merci, c'est noté.", "Jeanne Martin"),
                (Some(surlignage.as_str()), "Montant juste", "Jeanne Martin"),
            ],
            "les réponses, pas le statut"
        );
        let merci = apres
            .iter()
            .find(|c| c.texte == "Merci, c'est noté.")
            .unwrap();
        assert_eq!(merci.date.as_deref(), Some("01/12/2026 12:15"));
        assert_eq!((merci.x, merci.y), (500.0, 122.0), "à la place de la note");
        // Sur le surlignage (Rect [72 715 300 745]) : une icône à son coin haut gauche.
        let montant = apres.iter().find(|c| c.texte == "Montant juste").unwrap();
        assert_eq!(
            (montant.x, montant.y, montant.largeur, montant.hauteur),
            (72.0, 97.0, 20.0, 20.0)
        );
        assert!(
            montant.date.is_some(),
            "une date illisible devient celle du moment"
        );
        let donne = apres[0].statut.clone().unwrap();
        assert_eq!(
            (
                donne.etat.as_str(),
                donne.auteur.as_str(),
                donne.date.as_deref()
            ),
            ("Accepted", "Jeanne Martin", Some("01/12/2026 12:15"))
        );
        assert_eq!(
            apres.iter().find(|c| c.id == surlignage).unwrap().statut,
            None,
            "un état inconnu est ignoré"
        );

        // Écrits comme la norme le prévoit : /IRT vers la note, une réponse (/RT /R) visible, un
        // statut caché avec son état et son modèle en textes.
        let ecrite = annotation(&document, &merci.id);
        assert_eq!(
            ecrite.get(b"IRT").unwrap().as_reference().unwrap(),
            objet_de(&note).unwrap()
        );
        assert_eq!(ecrite.get(b"RT").unwrap().as_name().unwrap(), b"R");
        assert_eq!(ecrite.get(b"F").unwrap().as_i64().unwrap(), 28);
        assert!(ecrite.has(b"P"), "rattachée à sa page");
        let page = document.get_pages().into_values().next().unwrap();
        let etat = annotations_de(&document, document.get_dictionary(page).unwrap())
            .unwrap()
            .iter()
            .filter_map(|entree| resoudre(&document, entree).as_dict().ok())
            .find(|a| a.has(b"State"))
            .unwrap();
        let lire = |cle: &[u8]| lopdf::decode_text_string(etat.get(cle).unwrap()).unwrap();
        assert_eq!(
            (
                lire(b"State"),
                lire(b"StateModel"),
                lire(b"Contents"),
                lire(b"T")
            ),
            (
                "Accepted".to_string(),
                "Review".to_string(),
                "Statut : Accepté".to_string(),
                "Jeanne Martin".to_string()
            )
        );
        assert_eq!(etat.get(b"F").unwrap().as_i64().unwrap() & CACHEE, CACHEE);
    }

    #[test]
    fn ne_repond_pas_a_un_commentaire_supprime() {
        let mut document = pdf_commente();
        let note = commentaires(&document)[0].id.clone();
        retoucher(
            &mut document,
            &Retouches {
                supprimes: vec![note.clone()],
                reponses: vec![NouvelleReponse {
                    cible: note.clone(),
                    texte: "Trop tard".into(),
                    auteur: String::new(),
                    date: "D:20261201121500Z".into(),
                }],
                statuts: vec![NouveauStatut {
                    cible: note,
                    etat: "Completed".into(),
                    auteur: String::new(),
                    date: "D:20261201121500Z".into(),
                }],
                ..Retouches::default()
            },
        );
        let reste = commentaires(&document);
        assert!(reste.iter().all(|c| c.texte != "Trop tard" && !c.reponse));
    }

    #[test]
    fn change_le_texte_d_une_annotation_ecrite_dans_sa_page() {
        let mut document = pdf_commente();
        let pose = commentaires(&document)[3].id.clone();
        retoucher(
            &mut document,
            &Retouches {
                textes: vec![(pose.clone(), "Payé le 30/11".into())],
                ..Retouches::default()
            },
        );
        let apres = commentaires(&document);
        assert_eq!(
            apres.iter().find(|c| c.id == pose).unwrap().texte,
            "Payé le 30/11",
            "rien d'autre ne change sur la page : le tableau est réécrit quand même"
        );
    }

    #[test]
    fn garde_une_date_pdf_et_remplace_les_autres() {
        assert_eq!(
            date_valide("D:20261201121500+01'00'"),
            "D:20261201121500+01'00'"
        );
        assert_eq!(date_valide("D:20261201121500Z"), "D:20261201121500Z");
        for illisible in [
            "hier",
            "D:2026",
            "D:20261201121500+1",
            "D:20261301121500Z",
            "D:202612011215éé",
        ] {
            let remplacee = date_valide(illisible);
            assert!(
                remplacee.starts_with("D:") && remplacee.ends_with('Z') && remplacee.len() == 17,
                "{illisible} → {remplacee}"
            );
        }
    }

    #[test]
    fn ecrit_les_dates_pour_l_utilisateur() {
        assert_eq!(
            date_lisible("D:20261124091500+01'00'").as_deref(),
            Some("24/11/2026 09:15")
        );
        assert_eq!(date_lisible("20261124").as_deref(), Some("24/11/2026"));
        assert_eq!(date_lisible("D:2026"), None);
        assert_eq!(date_lisible("D:20261399"), None);
    }
}
