//! Calques d'un PDF (contenus facultatifs, ISO 32000-1, 8.11), pour le lecteur : leur liste dans
//! l'ordre que le PDF donne à son panneau des calques, leur visibilité à l'ouverture, et
//! l'affichage choisi dans le lecteur. Celui-ci s'applique à une copie en mémoire (la
//! configuration d'ouverture /D change) : le fichier, lui, ne change pas.

use std::collections::{HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

use crate::geometrie::resoudre;
use crate::pdf;

/// Profondeur de l'ordre des calques au plus : un PDF piégé ne fait pas boucler.
const PROFONDEUR_MAX: usize = 16;
/// Calques montrés au plus.
const CALQUES_MAX: usize = 2000;
/// Longueur d'un nom de calque au plus, en caractères.
const NOM_MAX: usize = 200;

/// Un élément du panneau des calques.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "sorte", rename_all = "lowercase")]
pub enum ElementCalque {
    /// Un calque : son repère (« 12 0 », le numéro de son objet), son nom, visible à l'ouverture,
    /// verrouillé (le PDF ne veut pas qu'on le change), et les calques rangés sous lui.
    Calque {
        repere: String,
        nom: String,
        visible: bool,
        verrouille: bool,
        enfants: Vec<ElementCalque>,
    },
    /// Un titre qui rassemble des calques (il n'en est pas un lui-même).
    Groupe {
        titre: String,
        enfants: Vec<ElementCalque>,
    },
}

/// Les calques d'un PDF, tels que son panneau les présente.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Calques {
    pub elements: Vec<ElementCalque>,
    /// Calques dont un seul s'affiche à la fois (boutons radio du PDF), par leurs repères.
    pub exclusifs: Vec<Vec<String>>,
}

/// La visibilité d'un calque, choisie dans le lecteur.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
pub struct Visibilite {
    pub repere: String,
    pub visible: bool,
}

/// Le repère d'un calque : le numéro et la génération de son objet.
pub fn repere((numero, generation): ObjectId) -> String {
    format!("{numero} {generation}")
}

/// L'objet d'un repère (« 12 0 »).
pub fn objet(repere: &str) -> Option<ObjectId> {
    let (numero, generation) = repere.split_once(' ')?;
    Some((numero.parse().ok()?, generation.parse().ok()?))
}

/// Les propriétés des calques du document (/OCProperties du catalogue).
fn proprietes(document: &Document) -> Option<&Dictionary> {
    document
        .catalog()
        .ok()
        .and_then(|catalogue| pdf::dictionnaire(document, catalogue, b"OCProperties"))
}

/// Les objets désignés par le tableau `cle` du dictionnaire.
fn references(document: &Document, dictionnaire: Option<&Dictionary>, cle: &[u8]) -> Vec<ObjectId> {
    dictionnaire
        .and_then(|d| d.get(cle).ok())
        .and_then(|o| resoudre(document, o).as_array().ok())
        .map(|liste| liste.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default()
}

/// Les calques masqués à l'ouverture, comme le rendu les calcule : l'état de base de la
/// configuration par défaut, puis ceux qu'elle allume (/ON), puis ceux qu'elle éteint (/OFF).
fn masques_a_l_ouverture(document: &Document, proprietes: &Dictionary) -> HashSet<ObjectId> {
    let defaut = pdf::dictionnaire(document, proprietes, b"D");
    let eteint_d_office = defaut
        .and_then(|d| d.get(b"BaseState").ok())
        .and_then(|o| resoudre(document, o).as_name().ok())
        == Some(b"OFF");
    let mut masques: HashSet<ObjectId> = if eteint_d_office {
        references(document, Some(proprietes), b"OCGs")
            .into_iter()
            .collect()
    } else {
        HashSet::new()
    };
    for id in references(document, defaut, b"ON") {
        masques.remove(&id);
    }
    masques.extend(references(document, defaut, b"OFF"));
    masques
}

/// Ce qu'il faut pour décrire les calques de l'ordre du panneau.
struct Lecture<'a> {
    document: &'a Document,
    connus: HashSet<ObjectId>,
    masques: HashSet<ObjectId>,
    verrouilles: HashSet<ObjectId>,
    /// Calques déjà montrés : chacun une fois.
    vus: HashSet<ObjectId>,
}

impl Lecture<'_> {
    fn calque(&mut self, id: ObjectId, enfants: Vec<ElementCalque>) -> Option<ElementCalque> {
        if !self.connus.contains(&id) || self.vus.len() >= CALQUES_MAX || !self.vus.insert(id) {
            return None;
        }
        let nom = self
            .document
            .get_dictionary(id)
            .ok()
            .and_then(|calque| calque.get(b"Name").ok())
            .and_then(|nom| lopdf::decode_text_string(resoudre(self.document, nom)).ok())
            .map(|nom| propre(&nom))
            .filter(|nom| !nom.is_empty())
            .unwrap_or_else(|| "Calque sans nom".to_string());
        Some(ElementCalque::Calque {
            repere: repere(id),
            nom,
            visible: !self.masques.contains(&id),
            verrouille: self.verrouilles.contains(&id),
            enfants,
        })
    }

    /// Les éléments d'un tableau de l'ordre : un calque suivi d'un tableau a ce tableau pour
    /// enfants ; un tableau qui commence par un texte est un groupe titré ; un autre tableau
    /// rassemble des éléments sans titre, mis au même niveau.
    fn elements(&mut self, liste: &[Object], profondeur: usize) -> Vec<ElementCalque> {
        let mut sortie = Vec::new();
        if profondeur > PROFONDEUR_MAX {
            return sortie;
        }
        let mut rang = 0;
        while rang < liste.len() {
            let element = &liste[rang];
            if let Object::Reference(id) = element
                && !matches!(resoudre(self.document, element), Object::Array(_))
            {
                // Ses enfants : le tableau qui le suit, s'il y en a un.
                let enfants = match liste.get(rang + 1).map(|o| resoudre(self.document, o)) {
                    Some(Object::Array(sous)) => {
                        rang += 1;
                        self.tableau(sous, profondeur + 1)
                    }
                    _ => Vec::new(),
                };
                if let Some(calque) = self.calque(*id, enfants) {
                    sortie.push(calque);
                }
            } else if let Object::Array(sous) = resoudre(self.document, element) {
                sortie.extend(self.tableau(sous, profondeur + 1));
            }
            rang += 1;
        }
        sortie
    }

    /// Un tableau de l'ordre : un groupe s'il commence par un titre, sinon ses éléments.
    fn tableau(&mut self, liste: &[Object], profondeur: usize) -> Vec<ElementCalque> {
        let titre = liste
            .first()
            .filter(|o| matches!(o, Object::String(..)))
            .and_then(|o| lopdf::decode_text_string(o).ok())
            .map(|titre| propre(&titre));
        match titre {
            Some(titre) => {
                let enfants = self.elements(&liste[1..], profondeur);
                if enfants.is_empty() {
                    Vec::new()
                } else {
                    vec![ElementCalque::Groupe { titre, enfants }]
                }
            }
            None => self.elements(liste, profondeur),
        }
    }
}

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
        .take(NOM_MAX)
        .collect()
}

/// Les calques du document, dans l'ordre de son panneau des calques (/Order). Sans cet ordre,
/// tous ses calques, à plat ; avec lui, seulement ceux qu'il nomme (comme les autres lecteurs).
pub fn lire(document: &Document) -> Calques {
    let Some(proprietes) = proprietes(document) else {
        return Calques::default();
    };
    let mut connus = Vec::new();
    for id in references(document, Some(proprietes), b"OCGs") {
        if !connus.contains(&id) && document.get_dictionary(id).is_ok() {
            connus.push(id);
        }
    }
    if connus.is_empty() {
        return Calques::default();
    }
    let defaut = pdf::dictionnaire(document, proprietes, b"D");
    let mut lecture = Lecture {
        document,
        connus: connus.iter().copied().collect(),
        masques: masques_a_l_ouverture(document, proprietes),
        verrouilles: references(document, defaut, b"Locked")
            .into_iter()
            .collect(),
        vus: HashSet::new(),
    };
    let ordre = defaut
        .and_then(|d| d.get(b"Order").ok())
        .and_then(|o| resoudre(document, o).as_array().ok());
    let elements = match ordre {
        Some(ordre) => lecture.elements(ordre, 0),
        None => connus
            .iter()
            .filter_map(|id| lecture.calque(*id, Vec::new()))
            .collect(),
    };
    let exclusifs = defaut
        .and_then(|d| d.get(b"RBGroups").ok())
        .and_then(|o| resoudre(document, o).as_array().ok())
        .map(|groupes| {
            groupes
                .iter()
                .filter_map(|groupe| resoudre(document, groupe).as_array().ok())
                .map(|groupe| {
                    groupe
                        .iter()
                        .filter_map(|o| o.as_reference().ok())
                        .filter(|id| lecture.connus.contains(id))
                        .map(repere)
                        .collect::<Vec<_>>()
                })
                .filter(|groupe| groupe.len() > 1)
                .collect()
        })
        .unwrap_or_default();
    Calques {
        elements,
        exclusifs,
    }
}

/// Applique la visibilité choisie à la configuration d'ouverture du document : les calques
/// nommés prennent leur état, les autres gardent le leur. `false` si le document n'a pas de
/// calques.
pub fn appliquer(document: &mut Document, choix: &[Visibilite]) -> bool {
    let Some(proprietes) = proprietes(document) else {
        return false;
    };
    let tous = references(document, Some(proprietes), b"OCGs");
    if tous.is_empty() {
        return false;
    }
    let mut masques = masques_a_l_ouverture(document, proprietes);
    let choisis: HashMap<ObjectId, bool> = choix
        .iter()
        .filter_map(|v| Some((objet(&v.repere)?, v.visible)))
        .collect();
    for (id, visible) in &choisis {
        if *visible {
            masques.remove(id);
        } else {
            masques.insert(*id);
        }
    }
    let mut defaut = pdf::dictionnaire(document, proprietes, b"D")
        .cloned()
        .unwrap_or_default();
    let (allumes, eteints): (Vec<ObjectId>, Vec<ObjectId>) =
        tous.iter().partition(|id| !masques.contains(id));
    defaut.set("BaseState", Object::Name(b"ON".to_vec()));
    defaut.set(
        "ON",
        allumes
            .into_iter()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
    defaut.set(
        "OFF",
        eteints
            .into_iter()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
    // Les états automatiques (à l'impression, à l'export) ne reprennent pas la main.
    defaut.remove(b"AS");
    // La configuration se range où elle était : dans l'objet des propriétés, ou dans le catalogue.
    let reference = document
        .catalog()
        .ok()
        .and_then(|catalogue| catalogue.get(b"OCProperties").ok())
        .and_then(|o| o.as_reference().ok());
    let cible = match reference {
        Some(id) => document.get_dictionary_mut(id).ok(),
        None => document
            .catalog_mut()
            .ok()
            .and_then(|catalogue| catalogue.get_mut(b"OCProperties").ok())
            .and_then(|o| o.as_dict_mut().ok()),
    };
    match cible {
        Some(proprietes) => {
            proprietes.set("D", defaut);
            true
        }
        None => false,
    }
}

/// Le document en mémoire, sans recompresser : la copie que le lecteur affiche.
pub fn ecrire_en_memoire(mut document: Document) -> Result<Vec<u8>, crate::erreur::Erreur> {
    let mut octets = Vec::new();
    document.save_to(&mut octets).map_err(|erreur| {
        crate::erreur::Erreur::simple(format!(
            "Les calques n'ont pas pu être appliqués : {erreur}"
        ))
    })?;
    Ok(octets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::essais::pdf_calques;
    use std::sync::Arc;

    fn texte(octets: &[u8]) -> String {
        crate::texte::textes(Arc::new(octets.to_vec()), "plan.pdf").unwrap()[0].clone()
    }

    #[test]
    fn lit_les_calques_dans_l_ordre_du_pdf() {
        let document = pdf::charger(&pdf_calques(), "plan.pdf").unwrap();
        let calques = lire(&document);
        let resume: Vec<String> = calques
            .elements
            .iter()
            .map(|element| match element {
                ElementCalque::Calque {
                    nom,
                    visible,
                    enfants,
                    ..
                } => format!("{nom} {visible} enfants {}", enfants.len()),
                ElementCalque::Groupe { titre, enfants } => {
                    format!("groupe {titre} ({})", enfants.len())
                }
            })
            .collect();
        assert_eq!(resume, vec!["Murs true enfants 1", "groupe Langue (2)"]);
        let ElementCalque::Calque { enfants, .. } = &calques.elements[0] else {
            unreachable!()
        };
        assert!(matches!(
            &enfants[0],
            ElementCalque::Calque { nom, visible: false, verrouille: false, .. } if nom == "Cotes"
        ));
        let ElementCalque::Groupe { enfants, .. } = &calques.elements[1] else {
            unreachable!()
        };
        assert!(matches!(
            &enfants[1],
            ElementCalque::Calque { nom, visible: false, verrouille: true, .. } if nom == "Anglais"
        ));
        assert_eq!(calques.exclusifs.len(), 1);
        assert_eq!(calques.exclusifs[0].len(), 2);
        // Un PDF sans calques n'en a pas.
        let simple = pdf::charger(&crate::essais::pdf_herite(1, "Simple"), "simple.pdf").unwrap();
        assert_eq!(lire(&simple), Calques::default());
    }

    #[test]
    fn affiche_les_calques_choisis_sans_changer_les_autres() {
        let octets = pdf_calques();
        // À l'ouverture : les murs et le français, ni les cotes ni l'anglais.
        let ouverture = texte(&octets);
        assert!(ouverture.contains("Murs") && ouverture.contains("Bonjour"));
        assert!(!ouverture.contains("Cotes") && !ouverture.contains("Hello"));
        let mut document = pdf::charger(&octets, "plan.pdf").unwrap();
        let calques = lire(&document);
        let repere_de = |nom: &str| {
            fn chercher(elements: &[ElementCalque], nom: &str) -> Option<String> {
                elements.iter().find_map(|element| match element {
                    ElementCalque::Calque {
                        repere,
                        nom: n,
                        enfants,
                        ..
                    } => (n == nom)
                        .then(|| repere.clone())
                        .or_else(|| chercher(enfants, nom)),
                    ElementCalque::Groupe { enfants, .. } => chercher(enfants, nom),
                })
            }
            chercher(&calques.elements, nom).unwrap()
        };
        let choix = vec![
            Visibilite {
                repere: repere_de("Murs"),
                visible: false,
            },
            Visibilite {
                repere: repere_de("Cotes"),
                visible: true,
            },
        ];
        assert!(appliquer(&mut document, &choix));
        let affiche = ecrire_en_memoire(document).unwrap();
        let lu = texte(&affiche);
        assert!(!lu.contains("Murs"), "masqué : {lu}");
        assert!(lu.contains("Cotes") && lu.contains("Bonjour") && !lu.contains("Hello"));
        // La copie se relit avec le nouvel état ; un PDF sans calques ne change pas.
        let relu = lire(&pdf::charger(&affiche, "plan.pdf").unwrap());
        let ElementCalque::Calque { visible, .. } = &relu.elements[0] else {
            unreachable!()
        };
        assert!(!visible);
        let mut simple = pdf::charger(&crate::essais::pdf_herite(1, "Simple"), "s.pdf").unwrap();
        assert!(!appliquer(&mut simple, &choix));
    }
}
