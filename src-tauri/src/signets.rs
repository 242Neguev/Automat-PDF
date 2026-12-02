//! Signets modifiés dans le lecteur (1.5.0) : le sommaire du PDF réécrit d'après la liste que le
//! lecteur envoie, à plat (le niveau de chacun dit sa place dans l'arbre).
//!
//! Un signet d'origine (`origine` : son rang parmi ceux que le lecteur a lus, `navigation.rs`)
//! garde son objet et ce que le lecteur ne montre pas (couleur, style, action inconnue), et sa
//! cible s'il mène toujours au même endroit. Un nouveau signet, ou un signet qui mène ailleurs,
//! va à une page, à une hauteur (`/XYZ`). Les signets retirés quittent le fichier.

use std::collections::HashSet;

use lopdf::{Dictionary, Document, Object, ObjectId, dictionary};
use serde::Deserialize;

use crate::annotations::texte_pdf;
use crate::erreur::Erreur;
use crate::geometrie::{Cadre, resoudre};
use crate::navigation::{self, Destination, PROFONDEUR_MAX, SIGNETS_MAX};

/// Un signet tel que le lecteur l'a laissé.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct SignetEdite {
    pub titre: String,
    /// 0 pour le premier niveau.
    pub niveau: usize,
    /// La page (et la hauteur, depuis le haut de la page affichée) où il mène.
    pub destination: Option<Destination>,
    /// L'adresse web ou e-mail où il mène, pour un signet d'origine qui y menait.
    pub adresse: Option<String>,
    /// Ses sous-signets dépliés à l'ouverture.
    pub ouvert: bool,
    /// Son rang parmi les signets lus dans le PDF d'origine ; aucun pour un nouveau signet.
    pub origine: Option<usize>,
}

/// Titre d'un signet sans titre.
const SANS_TITRE: &str = "Sans titre";
/// Les liens d'un élément du sommaire avec les autres, refaits à chaque écriture.
const LIENS: [&[u8]; 6] = [b"Parent", b"Prev", b"Next", b"First", b"Last", b"Count"];

/// Réécrit le sommaire de `document` : exactement `signets`, dans cet ordre. Une liste vide retire
/// le sommaire.
pub fn reecrire(document: &mut Document, signets: &[SignetEdite]) -> Result<(), Erreur> {
    if signets.len() > SIGNETS_MAX {
        return Err(Erreur::simple(format!(
            "Trop de signets : {SIGNETS_MAX} au plus."
        )));
    }
    let originaux = navigation::signets_et_objets(document);
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    let racine_origine = document
        .catalog()
        .ok()
        .and_then(|catalogue| catalogue.get(b"Outlines").ok())
        .and_then(|racine| racine.as_reference().ok());

    // Le premier au premier niveau ; chacun au plus un niveau sous le précédent.
    let mut niveaux: Vec<usize> = Vec::with_capacity(signets.len());
    for signet in signets {
        let plus_profond = niveaux.last().map_or(0, |&avant| avant + 1);
        niveaux.push(signet.niveau.min(plus_profond).min(PROFONDEUR_MAX));
    }
    // L'objet de chacun : celui d'origine (une seule fois), sinon un nouveau.
    let mut repris: HashSet<ObjectId> = HashSet::new();
    let mut ids: Vec<ObjectId> = Vec::with_capacity(signets.len());
    let mut lus: Vec<Option<&navigation::Signet>> = Vec::with_capacity(signets.len());
    for signet in signets {
        match signet.origine.and_then(|rang| originaux.get(rang)) {
            Some((id, lu)) if repris.insert(*id) => {
                ids.push(*id);
                lus.push(Some(lu));
            }
            _ => {
                ids.push(document.new_object_id());
                lus.push(None);
            }
        }
    }

    // L'arbre : le parent de chacun, et les enfants de chacun (dans l'ordre).
    let mut parents: Vec<Option<usize>> = Vec::with_capacity(signets.len());
    let mut pile: Vec<usize> = Vec::new();
    for (rang, &niveau) in niveaux.iter().enumerate() {
        while pile.last().is_some_and(|&dessus| niveaux[dessus] >= niveau) {
            pile.pop();
        }
        parents.push(pile.last().copied());
        pile.push(rang);
    }
    let mut enfants: Vec<Vec<usize>> = vec![Vec::new(); signets.len()];
    let mut premiers: Vec<usize> = Vec::new();
    for (rang, parent) in parents.iter().enumerate() {
        match parent {
            Some(parent) => enfants[*parent].push(rang),
            None => premiers.push(rang),
        }
    }
    // Les descendants visibles de chacun s'il est déplié (ISO 32000, 12.3.3 : /Count).
    let mut visibles = vec![0_i64; signets.len()];
    for rang in (0..signets.len()).rev() {
        visibles[rang] = enfants[rang]
            .iter()
            .map(|&enfant| {
                1 + if signets[enfant].ouvert {
                    visibles[enfant]
                } else {
                    0
                }
            })
            .sum();
    }

    let racine = racine_origine.unwrap_or_else(|| document.new_object_id());
    for (rang, signet) in signets.iter().enumerate() {
        let mut element = match lus[rang] {
            Some(_) => document
                .get_dictionary(ids[rang])
                .cloned()
                .unwrap_or_default(),
            None => Dictionary::new(),
        };
        for cle in LIENS {
            element.remove(cle);
        }
        element.set("Title", texte_pdf(&titre(&signet.titre)));
        let meme_cible = lus[rang].is_some_and(|lu| {
            meme_destination(lu.destination.as_ref(), signet.destination.as_ref())
                && lu.adresse == signet.adresse
        });
        if !meme_cible {
            element.remove(b"Dest");
            element.remove(b"A");
            if let Some(destination) = &signet.destination {
                if let Some(&page) = pages.get(destination.page) {
                    element.set("Dest", destination_xyz(document, page, destination.y));
                }
            } else if let Some(adresse) =
                signet.adresse.as_deref().and_then(navigation::adresse_sure)
            {
                element.set(
                    "A",
                    dictionary! { "S" => "URI", "URI" => Object::string_literal(adresse) },
                );
            }
        }
        element.set("Parent", parents[rang].map_or(racine, |parent| ids[parent]));
        let freres = parents[rang].map_or(premiers.as_slice(), |parent| enfants[parent].as_slice());
        let place = freres.iter().position(|&frere| frere == rang).unwrap_or(0);
        if place > 0 {
            element.set("Prev", ids[freres[place - 1]]);
        }
        if let Some(&suivant) = freres.get(place + 1) {
            element.set("Next", ids[suivant]);
        }
        if let (Some(&premier), Some(&dernier)) = (enfants[rang].first(), enfants[rang].last()) {
            element.set("First", ids[premier]);
            element.set("Last", ids[dernier]);
            element.set(
                "Count",
                if signet.ouvert {
                    visibles[rang]
                } else {
                    -visibles[rang]
                },
            );
        }
        document
            .objects
            .insert(ids[rang], Object::Dictionary(element));
    }

    // Les signets retirés quittent le fichier (seulement de vrais signets : un titre, pas de type).
    for (id, _) in &originaux {
        if !repris.contains(id) && est_un_signet(document, *id) {
            document.objects.remove(id);
        }
    }

    if signets.is_empty() {
        if let Some(id) = racine_origine {
            document.objects.remove(&id);
        }
        let catalogue = catalogue(document)?;
        catalogue.remove(b"Outlines");
        let ouvre_les_signets = catalogue
            .get(b"PageMode")
            .ok()
            .and_then(|mode| mode.as_name().ok())
            == Some(b"UseOutlines".as_slice());
        if ouvre_les_signets {
            catalogue.remove(b"PageMode");
        }
        return Ok(());
    }
    let total: i64 = premiers
        .iter()
        .map(|&premier| {
            1 + if signets[premier].ouvert {
                visibles[premier]
            } else {
                0
            }
        })
        .sum();
    let mut sommaire = racine_origine
        .and_then(|id| document.get_dictionary(id).ok().cloned())
        .unwrap_or_default();
    sommaire.set("Type", "Outlines");
    sommaire.set("First", ids[premiers[0]]);
    sommaire.set("Last", ids[premiers[premiers.len() - 1]]);
    sommaire.set("Count", total);
    document
        .objects
        .insert(racine, Object::Dictionary(sommaire));
    catalogue(document)?.set("Outlines", racine);
    Ok(())
}

fn catalogue(document: &mut Document) -> Result<&mut Dictionary, Erreur> {
    document
        .catalog_mut()
        .map_err(|_| Erreur::simple("Ce PDF n'a pas de catalogue : ses signets ne s'écrivent pas."))
}

/// Un titre sur une ligne, de longueur raisonnable ; jamais vide.
fn titre(titre: &str) -> String {
    let propre = navigation::propre(titre);
    if propre.is_empty() {
        SANS_TITRE.to_string()
    } else {
        propre
    }
}

/// Même page, même hauteur (à un centième de point près).
fn meme_destination(lue: Option<&Destination>, voulue: Option<&Destination>) -> bool {
    match (lue, voulue) {
        (None, None) => true,
        (Some(lue), Some(voulue)) => {
            lue.page == voulue.page
                && match (lue.y, voulue.y) {
                    (None, None) => true,
                    (Some(a), Some(b)) => (a - b).abs() < 0.01,
                    _ => false,
                }
        }
        _ => false,
    }
}

/// `[page /XYZ gauche haut null]` : le bord gauche de la page affichée, à `y` points de son haut
/// (son haut sans `y`), le zoom inchangé. Pour une page tournée aussi : le point est celui que
/// l'on voit en haut à gauche.
pub(crate) fn destination_xyz(document: &Document, page: ObjectId, y: Option<f64>) -> Object {
    let cadre = match document.get_dictionary(page) {
        Ok(dictionnaire) => Cadre::de_page(document, dictionnaire),
        Err(_) => Cadre {
            boite: [0.0, 0.0, 595.0, 842.0],
            rotation: 0,
        },
    };
    let (_, hauteur) = cadre.taille_vue();
    let y = y.unwrap_or(0.0).clamp(0.0, hauteur);
    let (gauche, haut) = cadre.depuis_vue().point(0.0, hauteur - y);
    let arrondi = |valeur: f64| Object::Real(((valeur * 100.0).round() / 100.0) as f32);
    Object::Array(vec![
        Object::Reference(page),
        Object::Name(b"XYZ".to_vec()),
        arrondi(gauche),
        arrondi(haut),
        Object::Null,
    ])
}

/// Un élément du sommaire : un titre, pas de type (jamais une page ni le catalogue).
fn est_un_signet(document: &Document, id: ObjectId) -> bool {
    document.get_dictionary(id).is_ok_and(|element| {
        element.has(b"Title")
            && element
                .get(b"Type")
                .ok()
                .map(|t| resoudre(document, t))
                .is_none_or(|t| t.as_name().ok() == Some(b"Outlines".as_slice()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::pdf_herite;
    use crate::navigation::tests::pdf_avec_signets;
    use crate::navigation::{Signet, navigation};

    fn charger(octets: &[u8]) -> Document {
        crate::pdf::charger(octets, "essai.pdf").unwrap()
    }

    /// Relu comme le lecteur le lit, après un enregistrement.
    fn relu(document: Document) -> (Document, Vec<Signet>) {
        let octets = crate::pdf::ecrire(document).unwrap();
        let document = charger(&octets);
        let signets = navigation(&document).signets;
        (document, signets)
    }

    fn edite(signet: &Signet, origine: usize) -> SignetEdite {
        SignetEdite {
            titre: signet.titre.clone(),
            niveau: signet.niveau,
            destination: signet.destination.clone(),
            adresse: signet.adresse.clone(),
            ouvert: signet.ouvert,
            origine: Some(origine),
        }
    }

    fn nouveau(titre: &str, niveau: usize, page: usize, y: Option<f64>) -> SignetEdite {
        SignetEdite {
            titre: titre.into(),
            niveau,
            destination: Some(Destination { page, y }),
            adresse: None,
            ouvert: true,
            origine: None,
        }
    }

    /// Les signets en résumé : (titre, niveau, page, hauteur arrondie).
    fn resume(signets: &[Signet]) -> Vec<(String, usize, Option<usize>, Option<i64>)> {
        signets
            .iter()
            .map(|s| {
                (
                    s.titre.clone(),
                    s.niveau,
                    s.destination.as_ref().map(|d| d.page),
                    s.destination
                        .as_ref()
                        .and_then(|d| d.y)
                        .map(|y| y.round() as i64),
                )
            })
            .collect()
    }

    #[test]
    fn les_memes_signets_redonnent_le_meme_sommaire() {
        let mut document = charger(&pdf_avec_signets());
        let avant = navigation(&document).signets;
        let edites: Vec<SignetEdite> = avant
            .iter()
            .enumerate()
            .map(|(rang, s)| edite(s, rang))
            .collect();
        reecrire(&mut document, &edites).unwrap();
        let (_, apres) = relu(document);
        assert_eq!(apres, avant);
    }

    #[test]
    fn renomme_deplace_imbrique_ajoute_et_retire() {
        let mut document = charger(&pdf_avec_signets());
        let lus = navigation(&document).signets;
        // Introduction (0), Détails (1, sous Introduction), Annexe (2), Site (3, une page web),
        // Script (4, sans cible lisible) : celui-ci est retiré.
        assert_eq!(lus.len(), 5);
        let mut annexe = edite(&lus[2], 2);
        annexe.titre = "Annexes et pièces".into();
        annexe.ouvert = true;
        let mut details = edite(&lus[1], 1);
        details.niveau = 1;
        let edites = vec![
            annexe,
            details,
            edite(&lus[0], 0),
            nouveau("Conclusion  du\nrapport", 1, 1, Some(120.0)),
            edite(&lus[3], 3),
        ];
        reecrire(&mut document, &edites).unwrap();
        let (document, signets) = relu(document);
        assert_eq!(
            resume(&signets),
            vec![
                ("Annexes et pièces".into(), 0, Some(2), Some(400)),
                ("Détails".into(), 1, Some(1), None),
                ("Introduction".into(), 0, Some(0), Some(100)),
                ("Conclusion du rapport".into(), 1, Some(1), Some(120)),
                ("Site".into(), 0, None, None),
            ]
        );
        assert_eq!(
            signets[4].adresse.as_deref(),
            Some("https://www.sitech-global.com/fr")
        );
        // Les destinations d'origine sont gardées telles quelles : le nom, l'action.
        let objets = navigation::signets_et_objets(&document);
        let details = document.get_dictionary(objets[1].0).unwrap();
        assert_eq!(details.get(b"Dest").unwrap().as_name().unwrap(), b"chap2");
        let annexe = document.get_dictionary(objets[0].0).unwrap();
        assert!(annexe.has(b"A"));
        // Le compte des éléments visibles : 5 en tout (tout est déplié).
        let racine = document
            .catalog()
            .unwrap()
            .get(b"Outlines")
            .unwrap()
            .as_reference()
            .unwrap();
        let racine = document.get_dictionary(racine).unwrap();
        assert_eq!(racine.get(b"Count").unwrap().as_i64().unwrap(), 5);
    }

    #[test]
    fn un_signet_retire_quitte_le_fichier_et_le_compte_suit_le_repli() {
        let mut document = charger(&pdf_avec_signets());
        let lus = navigation(&document).signets;
        let objets = navigation::signets_et_objets(&document);
        // Introduction repliée, avec Détails ; Annexe et Script retirés ; Site gardé.
        let mut introduction = edite(&lus[0], 0);
        introduction.ouvert = false;
        let edites = vec![introduction, edite(&lus[1], 1), edite(&lus[3], 3)];
        reecrire(&mut document, &edites).unwrap();
        assert!(
            !document.objects.contains_key(&objets[2].0),
            "l'annexe est retirée"
        );
        assert!(
            !document.objects.contains_key(&objets[4].0),
            "le script est retiré"
        );
        let introduction = document.get_dictionary(objets[0].0).unwrap();
        assert_eq!(introduction.get(b"Count").unwrap().as_i64().unwrap(), -1);
        let racine = document
            .catalog()
            .unwrap()
            .get(b"Outlines")
            .unwrap()
            .as_reference()
            .unwrap();
        // Introduction et Site : Détails est replié dessous.
        assert_eq!(
            document
                .get_dictionary(racine)
                .unwrap()
                .get(b"Count")
                .unwrap()
                .as_i64()
                .unwrap(),
            2
        );
        let (_, signets) = relu(document);
        assert_eq!(
            signets.iter().map(|s| s.titre.as_str()).collect::<Vec<_>>(),
            ["Introduction", "Détails", "Site"]
        );
        assert!(!signets[0].ouvert);
    }

    #[test]
    fn une_liste_vide_retire_le_sommaire() {
        let mut document = charger(&pdf_avec_signets());
        let racine = document
            .catalog()
            .unwrap()
            .get(b"Outlines")
            .unwrap()
            .as_reference()
            .unwrap();
        document
            .catalog_mut()
            .unwrap()
            .set("PageMode", "UseOutlines");
        reecrire(&mut document, &[]).unwrap();
        let catalogue = document.catalog().unwrap();
        assert!(!catalogue.has(b"Outlines"));
        assert!(!catalogue.has(b"PageMode"));
        assert!(!document.objects.contains_key(&racine));
        let (_, signets) = relu(document);
        assert!(signets.is_empty());
    }

    #[test]
    fn cree_un_sommaire_dans_un_pdf_qui_n_en_avait_pas() {
        let mut document = charger(&pdf_herite(3, "Page"));
        let edites = vec![
            nouveau("Résumé", 0, 0, None),
            nouveau("Chapitre « deux » ✓", 0, 1, Some(300.0)),
            // Trop profond : ramené un niveau sous le précédent.
            nouveau("Section", 4, 2, Some(42.5)),
            nouveau("   ", 0, 2, None),
        ];
        reecrire(&mut document, &edites).unwrap();
        let (_, signets) = relu(document);
        assert_eq!(
            resume(&signets),
            vec![
                ("Résumé".into(), 0, Some(0), Some(0)),
                ("Chapitre « deux » ✓".into(), 0, Some(1), Some(300)),
                ("Section".into(), 1, Some(2), Some(43)),
                (SANS_TITRE.into(), 0, Some(2), Some(0)),
            ]
        );
        // Le premier niveau commence au niveau 0, même demandé plus profond.
        let mut document = charger(&pdf_herite(2, "Page"));
        reecrire(&mut document, &[nouveau("Seul", 3, 1, None)]).unwrap();
        let (_, signets) = relu(document);
        assert_eq!(signets[0].niveau, 0);
    }

    #[test]
    fn mene_au_bon_endroit_sur_une_page_tournee() {
        let mut document = charger(&pdf_herite(2, "Page"));
        let page = document.get_pages()[&2];
        document.get_dictionary_mut(page).unwrap().set("Rotate", 90);
        reecrire(&mut document, &[nouveau("Tournée", 0, 1, Some(150.0))]).unwrap();
        let (_, signets) = relu(document);
        let destination = signets[0].destination.clone().unwrap();
        assert_eq!(destination.page, 1);
        assert!(
            (destination.y.unwrap() - 150.0).abs() < 0.02,
            "{destination:?}"
        );
    }

    #[test]
    fn une_nouvelle_cible_remplace_l_ancienne() {
        let mut document = charger(&pdf_avec_signets());
        let lus = navigation(&document).signets;
        // Le site mène désormais à la page 2 ; l'introduction, à 250 points du haut.
        let mut site = edite(&lus[3], 3);
        site.destination = Some(Destination { page: 1, y: None });
        site.adresse = None;
        let mut introduction = edite(&lus[0], 0);
        introduction.destination = Some(Destination {
            page: 0,
            y: Some(250.0),
        });
        reecrire(&mut document, &[introduction, edite(&lus[1], 1), site]).unwrap();
        let (_, signets) = relu(document);
        assert_eq!(
            resume(&signets),
            vec![
                ("Introduction".into(), 0, Some(0), Some(250)),
                ("Détails".into(), 1, Some(1), None),
                ("Site".into(), 0, Some(1), Some(0)),
            ]
        );
        assert_eq!(signets[2].adresse, None);
    }

    #[test]
    fn un_meme_signet_d_origine_n_est_repris_qu_une_fois() {
        let mut document = charger(&pdf_avec_signets());
        let lus = navigation(&document).signets;
        reecrire(&mut document, &[edite(&lus[0], 0), edite(&lus[0], 0)]).unwrap();
        let (_, signets) = relu(document);
        assert_eq!(signets.len(), 2);
        assert!(signets.iter().all(|s| s.titre == "Introduction"));
    }
}
