//! Liens d'un PDF créés ou modifiés dans l'éditeur (1.5.0) : vers une page du document, une page
//! web ou une adresse e-mail. Un lien créé est une annotation /Link sans bordure
//! (`annotations::annoter`) ; un lien du PDF qui mène ailleurs garde sa zone et son apparence :
//! seule sa cible change. Un lien supprimé l'est comme un commentaire (`commentaires::retoucher`).

use std::collections::HashMap;

use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat, dictionary};
use serde::Deserialize;

use crate::commentaires::{annotations_de, repere};
use crate::erreur::Erreur;
use crate::geometrie::resoudre;
use crate::navigation::{Destination, adresse_sure};
use crate::signets::destination_xyz;

/// La nouvelle cible d'un lien du PDF, désigné par son repère (comme un commentaire) : une page
/// du document, ou une adresse (page web, e-mail).
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LienModifie {
    pub cible: String,
    #[serde(default)]
    pub destination: Option<Destination>,
    #[serde(default)]
    pub adresse: Option<String>,
}

/// Où mène un lien, prêt à écrire dans son dictionnaire : `/Dest` (une page, à `y` points de son
/// haut, ou son haut), ou `/A`, l'action qui ouvre une page web ou un e-mail (rien d'autre).
pub(crate) fn cible(
    document: &Document,
    destination: Option<&Destination>,
    adresse: Option<&str>,
) -> Result<(&'static str, Object), Erreur> {
    if let Some(destination) = destination {
        let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
        let &page = pages.get(destination.page).ok_or_else(|| {
            Erreur::simple(format!(
                "Un lien mène à la page {}, qui n'existe pas dans ce PDF.",
                destination.page + 1
            ))
        })?;
        return Ok(("Dest", destination_xyz(document, page, destination.y)));
    }
    let adresse = adresse.and_then(adresse_sure).ok_or_else(|| {
        Erreur::simple(
            "L'adresse d'un lien n'est pas valable : elle doit mener à une page web (https://…) \
             ou à une adresse e-mail.",
        )
    })?;
    Ok((
        "A",
        Object::Dictionary(dictionary! {
            "S" => "URI",
            "URI" => Object::String(en_ascii(&adresse).into_bytes(), StringFormat::Literal),
        }),
    ))
}

/// Une adresse en caractères ASCII, comme le PDF les demande : les autres (accents d'un chemin,
/// nom de domaine accentué) en %XX de leurs octets UTF-8, que les navigateurs lisent.
fn en_ascii(adresse: &str) -> String {
    let mut sortie = String::with_capacity(adresse.len());
    for octet in adresse.bytes() {
        if octet.is_ascii() {
            sortie.push(char::from(octet));
        } else {
            sortie.push_str(&format!("%{octet:02X}"));
        }
    }
    sortie
}

/// Le dictionnaire mène désormais à `(cle, valeur)` : l'ancienne destination ou action s'en va.
fn viser(lien: &mut Dictionary, (cle, valeur): (&'static str, Object)) {
    lien.remove(b"Dest");
    lien.remove(b"A");
    lien.set(cle, valeur);
}

fn est_un_lien(document: &Document, dictionnaire: &Dictionary) -> bool {
    dictionnaire
        .get(b"Subtype")
        .ok()
        .map(|o| resoudre(document, o))
        .and_then(|o| o.as_name().ok())
        == Some(b"Link".as_slice())
}

/// Les liens du PDF qui mènent ailleurs : chacun garde sa zone, sa bordure et sa couleur. À faire
/// avant de supprimer des annotations (leurs repères sont ceux du PDF d'origine).
pub fn retoucher(document: &mut Document, liens: &[LienModifie]) -> Result<(), Erreur> {
    if liens.is_empty() {
        return Ok(());
    }
    let voulus: HashMap<&str, &LienModifie> = liens
        .iter()
        .map(|lien| (lien.cible.as_str(), lien))
        .collect();
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for (rang, &id_page) in pages.iter().enumerate() {
        let Ok(page) = document.get_dictionary(id_page) else {
            continue;
        };
        let Some(mut tableau) = annotations_de(document, page).cloned() else {
            continue;
        };
        let tableau_a_part = page.get(b"Annots").ok().and_then(|o| o.as_reference().ok());
        // Les liens écrits dans la page même : le tableau /Annots est réécrit.
        let mut ecrit_change = false;
        for (position, entree) in tableau.iter_mut().enumerate() {
            let Some(voulu) = voulus.get(repere(entree, rang, position).as_str()) else {
                continue;
            };
            let nouvelle = cible(
                document,
                voulu.destination.as_ref(),
                voulu.adresse.as_deref(),
            )?;
            match entree {
                Object::Reference(objet) => {
                    let objet = *objet;
                    if document
                        .get_dictionary(objet)
                        .is_ok_and(|lien| est_un_lien(document, lien))
                        && let Ok(lien) = document.get_dictionary_mut(objet)
                    {
                        viser(lien, nouvelle);
                    }
                }
                Object::Dictionary(lien) if est_un_lien(document, lien) => {
                    viser(lien, nouvelle);
                    ecrit_change = true;
                }
                _ => {}
            }
        }
        if !ecrit_change {
            continue;
        }
        match tableau_a_part {
            Some(id) => {
                document.objects.insert(id, Object::Array(tableau));
            }
            None => {
                if let Ok(page) = document.get_dictionary_mut(id_page) {
                    page.set("Annots", Object::Array(tableau));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commentaires::{self, Retouches};
    use crate::essais::pdf_avec_lien;
    use crate::navigation::{Lien, navigation};
    use crate::pdf::{charger, ecrire};

    /// Trois pages ; sur la première : le lien vers la troisième (un objet à part), une note, puis
    /// un lien écrit dans la page même, encadré de bleu, vers un site.
    fn pdf_avec_des_liens() -> Document {
        let mut document = charger(&pdf_avec_lien(3, "Chapitre"), "essai.pdf").unwrap();
        let premiere = document.get_pages()[&1];
        let note = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text",
            "Rect" => vec![10.into(), 10.into(), 30.into(), 30.into()],
            "Contents" => Object::string_literal("Note"),
        });
        let page = document.get_dictionary_mut(premiere).unwrap();
        let mut annotations = page.get(b"Annots").unwrap().as_array().unwrap().clone();
        annotations.push(Object::Reference(note));
        annotations.push(Object::Dictionary(dictionary! {
            "Type" => "Annot", "Subtype" => "Link",
            "Rect" => vec![72.into(), 600.into(), 200.into(), 620.into()],
            "Border" => vec![0.into(), 0.into(), 1.into()],
            "C" => vec![0.into(), 0.into(), 1.into()],
            "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://exemple.com") },
        }));
        page.set("Annots", annotations);
        document
    }

    fn relu(document: Document) -> Document {
        charger(&ecrire(document).unwrap(), "essai.pdf").unwrap()
    }

    fn liens(document: &Document) -> Vec<Lien> {
        navigation(document).liens.remove(0)
    }

    /// Le dictionnaire du lien `rang` de la première page (à part, ou écrit dans la page).
    fn dictionnaire(document: &Document, rang: usize) -> Dictionary {
        let premiere = document.get_pages()[&1];
        let tableau = document
            .get_dictionary(premiere)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap();
        match &tableau[rang] {
            Object::Reference(id) => document.get_dictionary(*id).unwrap().clone(),
            Object::Dictionary(lien) => lien.clone(),
            autre => panic!("{autre:?}"),
        }
    }

    #[test]
    fn chaque_lien_porte_le_repere_de_son_annotation() {
        let document = pdf_avec_des_liens();
        let objet = dictionnaire_id(&document);
        let ids: Vec<String> = liens(&document).into_iter().map(|lien| lien.id).collect();
        // La note, entre les deux, compte dans la place du lien écrit dans la page.
        assert_eq!(
            ids,
            [format!("{} {}", objet.0, objet.1), "p0-2".to_string()]
        );
    }

    fn dictionnaire_id(document: &Document) -> ObjectId {
        let premiere = document.get_pages()[&1];
        document
            .get_dictionary(premiere)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap()[0]
            .as_reference()
            .unwrap()
    }

    #[test]
    fn un_lien_du_pdf_mene_ailleurs_sans_changer_d_apparence() {
        let mut document = pdf_avec_des_liens();
        let [vers_la_page, vers_le_site] = <[Lien; 2]>::try_from(liens(&document)).unwrap();
        retoucher(
            &mut document,
            &[
                LienModifie {
                    cible: vers_la_page.id.clone(),
                    destination: None,
                    adresse: Some("https://www.sitech-global.com/fr".into()),
                },
                LienModifie {
                    cible: vers_le_site.id.clone(),
                    destination: Some(Destination {
                        page: 1,
                        y: Some(100.0),
                    }),
                    adresse: None,
                },
            ],
        )
        .unwrap();
        let document = relu(document);
        let [premier, second] = <[Lien; 2]>::try_from(liens(&document)).unwrap();
        assert_eq!(
            (premier.destination, premier.adresse.as_deref()),
            (None, Some("https://www.sitech-global.com/fr"))
        );
        assert_eq!(
            (second.destination, second.adresse),
            (
                Some(Destination {
                    page: 1,
                    y: Some(100.0)
                }),
                None
            )
        );
        // Mêmes zones ; le lien écrit dans la page garde sa bordure bleue, et n'a plus d'action.
        assert_eq!(
            (premier.x, premier.y, premier.largeur, premier.hauteur),
            (
                vers_la_page.x,
                vers_la_page.y,
                vers_la_page.largeur,
                vers_la_page.hauteur
            )
        );
        assert_eq!((second.x, second.y), (vers_le_site.x, vers_le_site.y));
        let ecrit = dictionnaire(&document, 2);
        assert!(ecrit.has(b"Border") && ecrit.has(b"C") && !ecrit.has(b"A") && ecrit.has(b"Dest"));
        assert!(!dictionnaire(&document, 0).has(b"Dest"));
    }

    #[test]
    fn ne_change_que_des_liens() {
        let mut document = pdf_avec_des_liens();
        let note = dictionnaire(&document, 1);
        let repere_note = {
            let premiere = document.get_pages()[&1];
            let id = document
                .get_dictionary(premiere)
                .unwrap()
                .get(b"Annots")
                .unwrap()
                .as_array()
                .unwrap()[1]
                .as_reference()
                .unwrap();
            format!("{} {}", id.0, id.1)
        };
        retoucher(
            &mut document,
            &[LienModifie {
                cible: repere_note,
                destination: Some(Destination { page: 0, y: None }),
                adresse: None,
            }],
        )
        .unwrap();
        assert_eq!(dictionnaire(&document, 1), note);
    }

    #[test]
    fn refuse_une_adresse_ou_une_page_qui_n_existe_pas() {
        let document = pdf_avec_des_liens();
        for adresse in [
            "javascript:alert(1)",
            "file:///C:/Windows/System32/calc.exe",
            "exemple",
        ] {
            assert!(cible(&document, None, Some(adresse)).is_err(), "{adresse}");
        }
        assert!(cible(&document, None, None).is_err());
        let erreur = cible(&document, Some(&Destination { page: 3, y: None }), None).unwrap_err();
        assert!(erreur.message.contains("page 4"), "{}", erreur.message);
        // Une destination l'emporte : c'est la page, en haut.
        let (cle, valeur) = cible(
            &document,
            Some(&Destination { page: 2, y: None }),
            Some("https://exemple.com"),
        )
        .unwrap();
        assert_eq!(cle, "Dest");
        assert_eq!(
            valeur.as_array().unwrap()[0],
            Object::Reference(document.get_pages()[&3])
        );
    }

    #[test]
    fn ecrit_une_adresse_accentuee_en_ascii() {
        let mut document = pdf_avec_des_liens();
        let cible_site = liens(&document)[1].id.clone();
        retoucher(
            &mut document,
            &[LienModifie {
                cible: cible_site,
                destination: None,
                adresse: Some("https://fr.wikipedia.org/wiki/Café_(boisson)".into()),
            }],
        )
        .unwrap();
        let document = relu(document);
        assert_eq!(
            liens(&document)[1].adresse.as_deref(),
            Some("https://fr.wikipedia.org/wiki/Caf%C3%A9_(boisson)")
        );
    }

    #[test]
    fn un_lien_se_supprime_comme_un_commentaire() {
        let mut document = pdf_avec_des_liens();
        let [vers_la_page, vers_le_site] = <[Lien; 2]>::try_from(liens(&document)).unwrap();
        commentaires::retoucher(
            &mut document,
            &Retouches {
                supprimes: vec![vers_le_site.id],
                ..Retouches::default()
            },
        );
        let document = relu(document);
        assert_eq!(liens(&document), [vers_la_page]);
    }
}
