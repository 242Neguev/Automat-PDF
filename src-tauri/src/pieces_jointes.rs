//! Pièces jointes d'un PDF, pour le lecteur : leur liste (nom, description, taille, date, page
//! du commentaire qui les porte) et leur contenu, à enregistrer, ou à ouvrir dans le lecteur
//! quand c'est un PDF. Une pièce jointe n'est jamais lancée : un programme, un script ou un
//! document joint s'enregistre, puis s'ouvre d'où on l'a mis, si on lui fait confiance.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;

use crate::commentaires::date_lisible;
use crate::erreur::Erreur;
use crate::geometrie::{Cadre, boite, rectangle, resoudre};
use crate::pdf;

/// Pièces jointes listées au plus.
const PIECES_MAX: usize = 500;
/// Profondeur de l'arbre des noms au plus : un PDF piégé ne fait pas boucler.
const PROFONDEUR_MAX: usize = 32;
/// Taille d'une pièce jointe décompressée au plus (une bombe de compression ne passe pas).
const TAILLE_MAX: usize = 1 << 30;
/// Longueur d'un nom ou d'une description au plus, en caractères.
const TEXTE_MAX: usize = 300;

/// Une pièce jointe du PDF.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceJointe {
    /// Son rang dans la liste : avec son nom, il la désigne pour l'enregistrer ou l'ouvrir.
    pub rang: usize,
    pub nom: String,
    pub description: Option<String>,
    pub taille: Option<u64>,
    /// Sa date de modification, quand le PDF la donne (« 28/11/2026 14:35 »).
    pub modifiee: Option<String>,
    /// La page du commentaire « pièce jointe » qui la porte (à partir de 0) ; aucune pour une
    /// pièce jointe du document.
    pub page: Option<usize>,
    /// Un PDF : il s'ouvre dans le lecteur.
    pub pdf: bool,
    /// Sur sa page : le cadre du commentaire « pièce jointe », pour le cliquer.
    pub zone: Option<ZonePiece>,
}

/// Le cadre d'un commentaire « pièce jointe » : en points de la page affichée, depuis son coin en
/// haut à gauche (comme les liens) ; `dessine` : le PDF le dessine lui-même (son apparence), sinon
/// le lecteur y montre un trombone.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZonePiece {
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
    pub dessine: bool,
}

/// Une pièce jointe trouvée : sa spécification de fichier, et pour une pièce jointe d'une page, sa
/// page et le commentaire qui la porte.
type Trouvee<'a> = (&'a Dictionary, Option<usize>, Option<&'a Dictionary>);

/// Un texte sur une ligne, sans caractères de contrôle, de longueur raisonnable.
fn propre(texte: &str) -> String {
    texte
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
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

/// Les feuilles d'un arbre de noms (/Names et /Kids).
pub(crate) fn feuilles<'a>(
    document: &'a Document,
    noeud: &'a Dictionary,
    sortie: &mut Vec<&'a Object>,
    profondeur: usize,
) {
    if profondeur > PROFONDEUR_MAX || sortie.len() >= PIECES_MAX {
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

/// Le fichier d'une spécification de fichier : son flux /EF (/UF, sinon /F), et son objet.
pub(crate) fn fichier<'a>(
    document: &'a Document,
    specification: &'a Dictionary,
) -> Option<(&'a Stream, Option<ObjectId>)> {
    let fichiers = pdf::dictionnaire(document, specification, b"EF")?;
    [b"UF".as_slice(), b"F"].into_iter().find_map(|cle| {
        let objet = fichiers.get(cle).ok()?;
        let flux = resoudre(document, objet).as_stream().ok()?;
        Some((flux, objet.as_reference().ok()))
    })
}

/// Les spécifications des pièces jointes, chacune une fois : celles du document (/EmbeddedFiles),
/// puis celles des commentaires « pièce jointe » page par page, puis les fichiers associés (/AF)
/// qui manquent encore. Avec la page et le commentaire qui en portent une.
fn specifications(document: &Document) -> Vec<Trouvee<'_>> {
    let mut trouvees: Vec<(&Object, Option<usize>, Option<&Dictionary>)> = Vec::new();
    let catalogue = document.catalog().ok();
    if let Some(racine) = catalogue
        .and_then(|c| pdf::dictionnaire(document, c, b"Names"))
        .and_then(|noms| pdf::dictionnaire(document, noms, b"EmbeddedFiles"))
    {
        let mut sortie = Vec::new();
        feuilles(document, racine, &mut sortie, 0);
        trouvees.extend(sortie.into_iter().map(|o| (o, None, None)));
    }
    /// Les fichiers associés d'un dictionnaire (/AF).
    fn associes<'a>(document: &'a Document, dictionnaire: &'a Dictionary) -> Vec<&'a Object> {
        dictionnaire
            .get(b"AF")
            .ok()
            .map(|o| resoudre(document, o))
            .and_then(|o| o.as_array().ok())
            .map(|liste| liste.iter().collect())
            .unwrap_or_default()
    }
    let mut associes_aussi: Vec<(&Object, Option<usize>, Option<&Dictionary>)> = catalogue
        .map(|c| {
            associes(document, c)
                .into_iter()
                .map(|o| (o, None, None))
                .collect()
        })
        .unwrap_or_default();
    for (index, page) in document.get_pages().into_values().enumerate() {
        let Ok(page) = document.get_dictionary(page) else {
            continue;
        };
        associes_aussi.extend(
            associes(document, page)
                .into_iter()
                .map(|o| (o, Some(index), None)),
        );
        let annotations = page
            .get(b"Annots")
            .ok()
            .and_then(|a| resoudre(document, a).as_array().ok());
        for annotation in annotations.into_iter().flatten() {
            let Ok(annotation) = resoudre(document, annotation).as_dict() else {
                continue;
            };
            let sorte = annotation
                .get(b"Subtype")
                .ok()
                .and_then(|s| resoudre(document, s).as_name().ok());
            if sorte == Some(b"FileAttachment")
                && let Ok(specification) = annotation.get(b"FS")
            {
                trouvees.push((specification, Some(index), Some(annotation)));
            }
        }
    }
    trouvees.extend(associes_aussi);
    // Chacune une fois : même spécification, ou même fichier joint par deux spécifications.
    let (mut specifications_vues, mut fichiers_vus) = (HashSet::new(), HashSet::new());
    let mut sortie = Vec::new();
    for (objet, page, annotation) in trouvees {
        if let Object::Reference(id) = objet
            && !specifications_vues.insert(*id)
        {
            continue;
        }
        let Ok(specification) = resoudre(document, objet).as_dict() else {
            continue;
        };
        let Some((_, fichier_id)) = fichier(document, specification) else {
            continue;
        };
        if let Some(id) = fichier_id
            && !fichiers_vus.insert(id)
        {
            continue;
        }
        sortie.push((specification, page, annotation));
        if sortie.len() >= PIECES_MAX {
            break;
        }
    }
    sortie
}

/// Le nom d'une pièce jointe : celui que le PDF lui donne (/UF, puis /F…).
pub(crate) fn nom(document: &Document, specification: &Dictionary) -> String {
    [b"UF".as_slice(), b"F", b"Unix", b"DOS", b"Mac"]
        .into_iter()
        .find_map(|cle| texte(document, specification, cle))
        .map(|nom| {
            // Un chemin (« C:\Factures\facture.xml ») : seulement le nom du fichier.
            nom.rsplit(['/', '\\'])
                .next()
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .unwrap_or(&nom)
                .to_string()
        })
        .unwrap_or_else(|| "Pièce jointe".to_string())
}

/// Les pièces jointes du document, dans l'ordre : celles du document, puis celles des pages.
pub fn lister(document: &Document) -> Vec<PieceJointe> {
    specifications(document)
        .into_iter()
        .enumerate()
        .filter_map(|(rang, (specification, page, annotation))| {
            let (flux, _) = fichier(document, specification)?;
            let parametres = pdf::dictionnaire(document, &flux.dict, b"Params");
            let taille = parametres
                .and_then(|p| p.get(b"Size").ok())
                .and_then(|t| resoudre(document, t).as_i64().ok())
                .and_then(|t| u64::try_from(t).ok())
                .or_else(|| {
                    flux.decompressed_content_with_limit(TAILLE_MAX)
                        .ok()
                        .map(|contenu| contenu.len() as u64)
                });
            let modifiee = parametres.and_then(|p| {
                [b"ModDate".as_slice(), b"CreationDate"]
                    .into_iter()
                    .find_map(|cle| texte(document, p, cle))
                    .and_then(|date| date_lisible(&date))
            });
            let nom = nom(document, specification);
            let sorte = flux
                .dict
                .get(b"Subtype")
                .ok()
                .and_then(|s| resoudre(document, s).as_name().ok());
            let pdf = nom.to_lowercase().ends_with(".pdf") || sorte == Some(b"application/pdf");
            Some(PieceJointe {
                rang,
                nom,
                description: texte(document, specification, b"Desc"),
                taille,
                modifiee,
                page,
                pdf,
                zone: page
                    .zip(annotation)
                    .and_then(|(page, annotation)| zone(document, page, annotation)),
            })
        })
        .collect()
}

/// Le cadre du commentaire « pièce jointe » `annotation` de la page `page`, sur la page affichée.
fn zone(document: &Document, page: usize, annotation: &Dictionary) -> Option<ZonePiece> {
    let id = document.get_pages().into_values().nth(page)?;
    let page = document.get_dictionary(id).ok()?;
    let [x0, y0, x1, y1] = rectangle(document, annotation.get(b"Rect").ok()?)?;
    let cadre = Cadre::de_page(document, page);
    let (_, hauteur) = cadre.taille_vue();
    let [gauche, bas, droite, haut] =
        boite(cadre.vers_vue(), &[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    // Trop petit pour le viser : au moins 12 points de côté, autour de son centre.
    let (largeur, hauteur_zone) = ((droite - gauche).max(12.0), (haut - bas).max(12.0));
    let (cx, cy) = ((gauche + droite) / 2.0, hauteur - (bas + haut) / 2.0);
    Some(ZonePiece {
        x: cx - largeur / 2.0,
        y: cy - hauteur_zone / 2.0,
        largeur,
        hauteur: hauteur_zone,
        dessine: annotation.has(b"AP"),
    })
}

/// Le contenu de la pièce jointe de rang `rang`, qui doit s'appeler `nom` (sinon le PDF a changé
/// depuis la liste).
pub fn contenu(document: &Document, rang: usize, nom_attendu: &str) -> Result<Vec<u8>, Erreur> {
    let absente = || {
        Erreur::simple(format!(
            "La pièce jointe « {nom_attendu} » n'est plus dans ce PDF : il a changé depuis."
        ))
    };
    let (specification, _, _) = specifications(document)
        .into_iter()
        .nth(rang)
        .ok_or_else(absente)?;
    if nom(document, specification) != nom_attendu {
        return Err(absente());
    }
    let (flux, _) = fichier(document, specification).ok_or_else(absente)?;
    flux.decompressed_content_with_limit(TAILLE_MAX)
        .map_err(|_| {
            Erreur::simple(format!(
                "La pièce jointe « {nom_attendu} » n'a pas pu être lue : elle est trop grande, ou compressée d'une façon qu'Automat-PDF ne lit pas."
            ))
        })
}

/// Un nom de fichier sûr pour enregistrer une pièce jointe : sans dossier, sans caractère interdit
/// par Windows ni caractère de contrôle, pas un nom réservé (« CON », « NUL »…), et pas vide.
pub fn nom_de_fichier(nom: &str) -> String {
    let propre: String = nom
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let propre = propre.trim().trim_end_matches(['.', ' ']).to_string();
    let base = propre.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserve = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((base.starts_with("COM") || base.starts_with("LPT"))
            && base.len() == 4
            && base.as_bytes()[3].is_ascii_digit());
    let propre = if reserve {
        format!("_{propre}")
    } else {
        propre
    };
    let propre: String = propre.chars().take(150).collect();
    if propre.trim_matches(['.', '_', ' ']).is_empty() {
        "Pièce jointe".to_string()
    } else {
        propre
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::pdf_pieces_jointes;

    #[test]
    fn liste_les_pieces_jointes_du_document_et_des_pages() {
        let document = pdf::charger(&pdf_pieces_jointes(), "dossier.pdf").unwrap();
        let pieces = lister(&document);
        let resume: Vec<(&str, Option<usize>, bool)> = pieces
            .iter()
            .map(|p| (p.nom.as_str(), p.page, p.pdf))
            .collect();
        assert_eq!(
            resume,
            vec![
                ("facture.xml", None, false),
                ("outil.exe", None, false),
                ("Attestation.pdf", Some(0), true),
            ]
        );
        let facture = &pieces[0];
        assert_eq!(facture.description.as_deref(), Some("Facture électronique"));
        assert_eq!(facture.taille, Some(21));
        assert_eq!(facture.modifiee.as_deref(), Some("28/11/2026 14:35"));
        // Le trombone de la page : son cadre sur la page affichée (y vers le bas), sans apparence.
        assert_eq!(
            pieces[2].zone,
            Some(ZonePiece {
                x: 500.0,
                y: 118.0,
                largeur: 20.0,
                hauteur: 24.0,
                dessine: false,
            })
        );
        assert_eq!(pieces[0].zone, None);
        // Sans taille déclarée : celle du contenu décompressé.
        assert_eq!(
            pieces[2].taille,
            Some(contenu(&document, 2, "Attestation.pdf").unwrap().len() as u64)
        );
    }

    #[test]
    fn rend_le_contenu_d_une_piece_jointe_si_le_pdf_n_a_pas_change() {
        let document = pdf::charger(&pdf_pieces_jointes(), "dossier.pdf").unwrap();
        assert_eq!(
            contenu(&document, 0, "facture.xml").unwrap(),
            b"<facture>42</facture>"
        );
        assert!(
            contenu(&document, 2, "Attestation.pdf")
                .unwrap()
                .starts_with(b"%PDF")
        );
        assert!(contenu(&document, 0, "autre.xml").is_err());
        assert!(contenu(&document, 9, "facture.xml").is_err());
        // Un PDF sans pièce jointe n'en a pas.
        let simple = pdf::charger(&crate::essais::pdf_herite(1, "Simple"), "s.pdf").unwrap();
        assert!(lister(&simple).is_empty());
    }

    #[test]
    fn donne_un_nom_de_fichier_sur() {
        assert_eq!(nom_de_fichier("facture.xml"), "facture.xml");
        assert_eq!(nom_de_fichier("a/b\\c:d*e?.txt"), "a_b_c_d_e_.txt");
        assert_eq!(nom_de_fichier("CON.txt"), "_CON.txt");
        assert_eq!(nom_de_fichier("com1"), "_com1");
        assert_eq!(nom_de_fichier("rapport. "), "rapport");
        assert_eq!(nom_de_fichier(".."), "Pièce jointe");
        assert_eq!(nom_de_fichier("\u{7}"), "Pièce jointe");
    }
}
