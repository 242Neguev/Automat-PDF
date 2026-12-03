//! Rendre accessible (1.6.0) : un PDF que lit un lecteur d'écran et que l'on parcourt au clavier.
//!
//! Un PDF sans balises est balisé d'après son contenu, comme le ferait un logiciel de mise en
//! page : le texte des pages est lu en lignes puis en paragraphes (comme pour PDF en Word) ; les
//! titres sont ceux que repère « D'après les titres », dans l'onglet Signets (1.5.0), leurs
//! niveaux sans saut ; une ligne qui commence par une puce ou un numéro ouvre un élément de liste
//! (la puce écrite, seule avant une tabulation comme dans Word, ou dessinée comme par Chrome :
//! 1.7.0) ; des lignes faites de colonnes séparées par de grands blancs forment un tableau, la
//! première ligne en en-têtes ; chaque image devient une figure, avec la description donnée, ou
//! une décoration ; les en-têtes et pieds de page répétés, les numéros de page, les traits et les
//! fonds sont marqués comme décoration (« artefacts ») ; les liens, les champs et les commentaires
//! sont rangés à leur place, décrits. Chaque morceau du contenu des pages est entouré de sa balise
//! (contenu balisé, MCID), dans l'ordre de lecture : de haut en bas, et, pour une page en
//! colonnes, colonne par colonne (1.7.0, voir `colonnes`).
//!
//! Un PDF déjà balisé garde ses balises : ses images (Figure) reçoivent les descriptions données.
//!
//! Dans les deux cas : la langue, le titre (affiché à la place du nom du fichier, dans les
//! propriétés et les métadonnées XMP), l'ordre de tabulation, la description des liens et des
//! champs, et les polices standard incorporées. Un PDF signé ou protégé n'est pas modifié.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use serde::{Deserialize, Serialize};

use crate::accessibilite::{
    dictionnaire, entier, langue_valable, liste, nom, ressource, ressources_de_page, role,
    texte_de, titre_xmp,
};
use crate::caviardage::{Police, Zone};
use crate::contenu::{self, Caractere, Images};
use crate::erreur::Erreur;
use crate::geometrie::{Cadre, Matrice, boite};
use crate::pdf_en_word::{self, Ligne};
use crate::{colonnes, pdf, pdfa, signatures, titres};

/// Contenu d'une page lu au plus, décompressé.
const CONTENU_MAX: usize = 64 << 20;
/// Une image qui couvre au moins cette part de la page, sous du texte, en est le fond (un scan
/// dont le texte a été reconnu, un papier à en-tête) : une décoration.
const FOND: f64 = 0.8;
/// La marge du haut et celle du bas, en part de la hauteur de la page : où sont les en-têtes et
/// pieds de page.
const MARGE: f64 = 0.1;
/// Formulaires XObject imbriqués suivis au plus.
const FORMES_MAX: usize = 12;

/// Une image à décrire : son identifiant (« p2-1 » : la première image à décrire de la page 2 ;
/// « f3 » : la quatrième figure d'un PDF déjà balisé), sa page (à partir de 0), sa place (en
/// fractions de la page affichée) et sa description actuelle.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageADecrire {
    pub id: String,
    pub page: usize,
    pub zone: Zone,
    pub alt: Option<String>,
}

/// Ce qu'il faut savoir avant de rendre un PDF accessible.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preparation {
    /// Déjà balisé : ses balises sont gardées ; ses figures reçoivent les descriptions.
    pub balise: bool,
    /// Le titre proposé : le sien, sinon son premier titre, sinon le nom du fichier.
    pub titre: String,
    pub langue: Option<String>,
    pub images: Vec<ImageADecrire>,
    /// Signé numériquement, ou protégé (restrictions) : il ne peut pas être modifié ainsi.
    pub signe: bool,
    pub protege: bool,
}

/// La description d'une image : son texte, ou une simple décoration (une image d'un PDF déjà
/// balisé ne peut pas devenir une décoration).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Description {
    pub id: String,
    #[serde(default)]
    pub texte: String,
    #[serde(default)]
    pub decorative: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsAccessibilite {
    pub titre: String,
    /// « fr-FR », « en-US »…
    pub langue: String,
    #[serde(default)]
    pub images: Vec<Description>,
}

/// Ce qui a été fait.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bilan {
    /// Le PDF a été balisé (il ne l'était pas).
    pub balise: bool,
    pub titres: usize,
    pub paragraphes: usize,
    pub listes: usize,
    pub tableaux: usize,
    /// Pages en colonnes, lues colonne par colonne (1.7.0).
    pub colonnes: usize,
    pub images_decrites: usize,
    pub images_decoratives: usize,
    pub images_sans_description: usize,
    /// En-têtes et pieds de page répétés, numéros de page, fonds de page : marqués comme
    /// décoration (les traits le sont toujours).
    pub decorations: usize,
    pub liens: usize,
    pub champs: usize,
    pub commentaires: usize,
    pub polices_incorporees: Vec<String>,
    /// Vidéos et sons décrits.
    pub medias: usize,
    /// Rien à corriger d'après la vérification : le PDF se déclare conforme à PDF/UA-1.
    pub pdfua: bool,
}

// ------------------------------------------------------------------ Les dessins d'une page

/// Ce que dessine une opération de la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SorteDessin {
    Texte,
    Image,
    /// Traits, surfaces, dégradés.
    Trace,
    /// Un formulaire XObject : ce qu'il contient.
    Forme {
        texte: bool,
        images: bool,
    },
}

/// Un dessin de la page : les opérations qui le font (du début de l'objet graphique à celle qui
/// peint, incluses), sa sorte, sa boîte sur la page affichée (points, depuis le coin en haut à
/// gauche : gauche, haut, droite, bas), et pour un texte sa ligne de base et sa taille.
#[derive(Debug, Clone)]
struct Dessin {
    debut: usize,
    fin: usize,
    sorte: SorteDessin,
    boite: [f64; 4],
    base: f64,
    taille: f64,
    /// Déjà dans une séquence marquée comme décoration (Artifact).
    artefact: bool,
    /// Le contenu balisé (MCID) où il est, dans un PDF déjà balisé.
    mcid: Option<i64>,
}

impl Dessin {
    fn centre(&self) -> (f64, f64) {
        (
            (self.boite[0] + self.boite[2]) / 2.0,
            (self.boite[1] + self.boite[3]) / 2.0,
        )
    }

    fn aire(&self) -> f64 {
        (self.boite[2] - self.boite[0]).max(0.0) * (self.boite[3] - self.boite[1]).max(0.0)
    }
}

/// L'état graphique et de texte, gardé par « q » et rendu par « Q ».
#[derive(Clone)]
struct Etat {
    ctm: Matrice,
    police: Option<Vec<u8>>,
    taille: f64,
    espacement: f64,
    espacement_mots: f64,
    echelle: f64,
    interligne: f64,
    elevation: f64,
}

impl Default for Etat {
    fn default() -> Self {
        Etat {
            ctm: Matrice::IDENTITE,
            police: None,
            taille: 0.0,
            espacement: 0.0,
            espacement_mots: 0.0,
            echelle: 1.0,
            interligne: 0.0,
            elevation: 0.0,
        }
    }
}

/// L'avance d'un texte affiché, dans le repère du texte.
fn avance(elements: &[Object], police: &Police, etat: &Etat) -> f64 {
    let mut total = 0.0;
    for element in elements {
        match element {
            Object::String(octets, _) => {
                for code in octets.chunks(police.octets_par_code.max(1)) {
                    let code = code.iter().fold(0u32, |c, &o| (c << 8) | u32::from(o));
                    let largeur = police.largeur(code).unwrap_or(500.0);
                    let espace = if police.octets_par_code == 1 && code == 32 {
                        etat.espacement_mots
                    } else {
                        0.0
                    };
                    total +=
                        (largeur / 1000.0 * etat.taille + etat.espacement + espace) * etat.echelle;
                }
            }
            Object::Integer(_) | Object::Real(_) => {
                let n = element.as_float().map_or(0.0, f64::from);
                total -= n / 1000.0 * etat.taille * etat.echelle;
            }
            _ => {}
        }
    }
    total
}

/// Ce que contient un formulaire XObject : du texte, des images.
fn contenu_de_forme(
    document: &Document,
    flux: &Stream,
    ressources_parent: &[&Dictionary],
    profondeur: usize,
) -> (bool, bool) {
    let contenu = flux
        .decompressed_content()
        .unwrap_or_else(|_| flux.content.clone());
    let Ok(contenu) = Content::decode(&contenu) else {
        return (false, false);
    };
    let propres = flux
        .dict
        .get(b"Resources")
        .ok()
        .and_then(|objet| dictionnaire(document, objet));
    let ressources: Vec<&Dictionary> = match propres {
        Some(propres) => vec![propres],
        None => ressources_parent.to_vec(),
    };
    let (mut texte, mut images) = (false, false);
    for operation in &contenu.operations {
        match operation.operator.as_str() {
            "Tj" | "TJ" | "'" | "\"" => texte = true,
            "BI" => images = true,
            "Do" if profondeur < FORMES_MAX => {
                let Some(objet) = operation
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| ressource(document, &ressources, b"XObject", n))
                    .and_then(|o| crate::accessibilite::resoudre(document, o).as_stream().ok())
                else {
                    continue;
                };
                match nom(document, &objet.dict, b"Subtype") {
                    Some(b"Image") => images = true,
                    Some(b"Form") => {
                        let (t, i) = contenu_de_forme(document, objet, &ressources, profondeur + 1);
                        texte |= t;
                        images |= i;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    (texte, images)
}

/// Les dessins d'une page, dans l'ordre de son contenu.
fn dessins_de_page(document: &Document, page: ObjectId, operations: &[Operation]) -> Vec<Dessin> {
    let page_dict = document.get_dictionary(page).ok();
    let cadre = page_dict.map_or(
        Cadre {
            boite: [0.0, 0.0, 595.0, 842.0],
            rotation: 0,
        },
        |page| Cadre::de_page(document, page),
    );
    let vue = cadre.vers_vue();
    let (_, hauteur) = cadre.taille_vue();
    let ressources = ressources_de_page(document, page);
    // Une boîte de la page (coordonnées de la page) sur la page affichée, depuis le haut.
    let sur_la_vue = |b: [f64; 4]| {
        let [x0, y0, x1, y1] = boite(
            vue,
            &[(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])],
        );
        [x0, hauteur - y1, x1, hauteur - y0]
    };
    let mut polices: HashMap<Vec<u8>, Option<Police>> = HashMap::new();
    let mut dessins = Vec::new();
    let mut pile: Vec<Etat> = Vec::new();
    let mut etat = Etat::default();
    let (mut tm, mut tlm) = (Matrice::IDENTITE, Matrice::IDENTITE);
    // Les séquences marquées ouvertes : décoration, contenu balisé.
    let mut marques: Vec<(bool, Option<i64>)> = Vec::new();
    let mut chemin: Vec<(f64, f64)> = Vec::new();
    let mut debut_chemin: Option<usize> = None;
    for (rang, operation) in operations.iter().enumerate() {
        let o = &operation.operands;
        let n = |i: usize| {
            o.get(i)
                .and_then(|v| v.as_float().ok())
                .map_or(0.0, f64::from)
        };
        let matrice = || Matrice([n(0), n(1), n(2), n(3), n(4), n(5)]);
        let artefact = marques.iter().any(|(artefact, _)| *artefact);
        let mcid = marques.iter().rev().find_map(|(_, mcid)| *mcid);
        let mut ajouter =
            |debut: usize, sorte: SorteDessin, b: [f64; 4], base: f64, taille: f64| {
                dessins.push(Dessin {
                    debut,
                    fin: rang,
                    sorte,
                    boite: b,
                    base,
                    taille,
                    artefact,
                    mcid,
                });
            };
        match operation.operator.as_str() {
            "q" => pile.push(etat.clone()),
            "Q" => {
                if let Some(precedent) = pile.pop() {
                    etat = precedent;
                }
            }
            "cm" => etat.ctm = matrice().puis(etat.ctm),
            "BT" => (tm, tlm) = (Matrice::IDENTITE, Matrice::IDENTITE),
            "Tf" => {
                etat.police = o.first().and_then(|p| p.as_name().ok()).map(<[u8]>::to_vec);
                etat.taille = n(1);
            }
            "Tc" => etat.espacement = n(0),
            "Tw" => etat.espacement_mots = n(0),
            "Tz" => etat.echelle = n(0) / 100.0,
            "TL" => etat.interligne = n(0),
            "Ts" => etat.elevation = n(0),
            "Td" | "TD" => {
                if operation.operator == "TD" {
                    etat.interligne = -n(1);
                }
                tlm = Matrice::translation(n(0), n(1)).puis(tlm);
                tm = tlm;
            }
            "Tm" => (tm, tlm) = (matrice(), matrice()),
            "T*" => {
                tlm = Matrice::translation(0.0, -etat.interligne).puis(tlm);
                tm = tlm;
            }
            "Tj" | "TJ" | "'" | "\"" => {
                if operation.operator == "\"" {
                    etat.espacement_mots = n(0);
                    etat.espacement = n(1);
                }
                if operation.operator == "'" || operation.operator == "\"" {
                    tlm = Matrice::translation(0.0, -etat.interligne).puis(tlm);
                    tm = tlm;
                }
                let elements: Vec<Object> = if operation.operator == "TJ" {
                    o.first()
                        .and_then(|t| t.as_array().ok())
                        .cloned()
                        .unwrap_or_default()
                } else {
                    o.last().cloned().into_iter().collect()
                };
                let nom_police = etat.police.clone().unwrap_or_default();
                let police = polices.entry(nom_police.clone()).or_insert_with(|| {
                    ressource(document, &ressources, b"Font", &nom_police)
                        .and_then(|objet| dictionnaire(document, objet))
                        .map(|police| Police::de(document, police))
                });
                let (montee, descente, largeur) = match police {
                    Some(police) => (
                        police.montee,
                        police.descente,
                        avance(&elements, police, &etat),
                    ),
                    None => (800.0, -200.0, 0.0),
                };
                let (bas, haut) = (
                    etat.elevation + descente / 1000.0 * etat.taille,
                    etat.elevation + montee / 1000.0 * etat.taille,
                );
                let complete = tm.puis(etat.ctm).puis(vue);
                let [x0, y0, x1, y1] = boite(
                    complete,
                    &[(0.0, bas), (largeur, bas), (0.0, haut), (largeur, haut)],
                );
                let (_, base) = complete.point(0.0, etat.elevation);
                let (ox, oy) = complete.point(0.0, 0.0);
                let (ux, uy) = complete.point(0.0, 1.0);
                let echelle = ((ux - ox).powi(2) + (uy - oy).powi(2)).sqrt();
                ajouter(
                    rang,
                    SorteDessin::Texte,
                    [x0, hauteur - y1, x1, hauteur - y0],
                    hauteur - base,
                    (etat.taille * echelle).abs(),
                );
                tm = Matrice::translation(largeur, 0.0).puis(tm);
            }
            "Do" => {
                let Some(flux) = o
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|nom_objet| ressource(document, &ressources, b"XObject", nom_objet))
                    .and_then(|objet| {
                        crate::accessibilite::resoudre(document, objet)
                            .as_stream()
                            .ok()
                    })
                else {
                    continue;
                };
                match nom(document, &flux.dict, b"Subtype") {
                    Some(b"Image") => {
                        let b = boite(etat.ctm, &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
                        ajouter(rang, SorteDessin::Image, sur_la_vue(b), 0.0, 0.0);
                    }
                    Some(b"Form") => {
                        let bbox = flux
                            .dict
                            .get(b"BBox")
                            .ok()
                            .and_then(|b| crate::geometrie::rectangle(document, b))
                            .unwrap_or([0.0, 0.0, 1.0, 1.0]);
                        let matrice_forme = flux
                            .dict
                            .get(b"Matrix")
                            .and_then(Object::as_array)
                            .ok()
                            .and_then(|m| Matrice::de_nombres(m))
                            .unwrap_or(Matrice::IDENTITE);
                        let b = boite(
                            matrice_forme.puis(etat.ctm),
                            &[
                                (bbox[0], bbox[1]),
                                (bbox[2], bbox[1]),
                                (bbox[0], bbox[3]),
                                (bbox[2], bbox[3]),
                            ],
                        );
                        let (texte, images) = contenu_de_forme(document, flux, &ressources, 0);
                        let b = sur_la_vue(b);
                        ajouter(rang, SorteDessin::Forme { texte, images }, b, b[3], 0.0);
                    }
                    _ => {}
                }
            }
            "BI" => {
                let b = boite(etat.ctm, &[(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]);
                ajouter(rang, SorteDessin::Image, sur_la_vue(b), 0.0, 0.0);
            }
            "sh" => {
                ajouter(rang, SorteDessin::Trace, [0.0, 0.0, 0.0, 0.0], 0.0, 0.0);
            }
            "m" | "l" | "c" | "v" | "y" | "re" | "h" => {
                debut_chemin.get_or_insert(rang);
                match operation.operator.as_str() {
                    "m" | "l" => chemin.push(etat.ctm.point(n(0), n(1))),
                    "c" => chemin.extend([
                        etat.ctm.point(n(0), n(1)),
                        etat.ctm.point(n(2), n(3)),
                        etat.ctm.point(n(4), n(5)),
                    ]),
                    "v" | "y" => {
                        chemin.extend([etat.ctm.point(n(0), n(1)), etat.ctm.point(n(2), n(3))])
                    }
                    "re" => {
                        let (x, y, l, h) = (n(0), n(1), n(2), n(3));
                        chemin.extend(
                            [(x, y), (x + l, y), (x, y + h), (x + l, y + h)]
                                .map(|(px, py)| etat.ctm.point(px, py)),
                        );
                    }
                    _ => {}
                }
            }
            "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                let b = if chemin.is_empty() {
                    [0.0; 4]
                } else {
                    sur_la_vue(boite(Matrice::IDENTITE, &chemin))
                };
                let debut = debut_chemin.take().unwrap_or(rang);
                ajouter(debut, SorteDessin::Trace, b, 0.0, 0.0);
                chemin.clear();
            }
            "n" => {
                chemin.clear();
                debut_chemin = None;
            }
            "BDC" => {
                let artefact = o.first().and_then(|o| o.as_name().ok()) == Some(b"Artifact");
                let proprietes = match o.get(1) {
                    Some(Object::Dictionary(proprietes)) => Some(proprietes),
                    Some(Object::Name(nom_propriete)) => {
                        ressource(document, &ressources, b"Properties", nom_propriete)
                            .and_then(|objet| dictionnaire(document, objet))
                    }
                    _ => None,
                };
                let mcid = proprietes.and_then(|p| entier(document, p, b"MCID"));
                marques.push((artefact, mcid));
            }
            "BMC" => {
                let artefact = o.first().and_then(|o| o.as_name().ok()) == Some(b"Artifact");
                marques.push((artefact, None));
            }
            "EMC" => {
                marques.pop();
            }
            _ => {}
        }
    }
    dessins
}

/// Les opérations d'une page, et ses dessins.
fn lire_page(document: &Document, page: ObjectId) -> (Vec<Operation>, Vec<Dessin>) {
    let contenu = document
        .get_page_content_with_limit(page, CONTENU_MAX)
        .unwrap_or_default();
    let operations = Content::decode(&contenu)
        .map(|contenu| contenu.operations)
        .unwrap_or_default();
    let dessins = dessins_de_page(document, page, &operations);
    (operations, dessins)
}

/// La taille affichée d'une page.
fn taille_vue(document: &Document, page: ObjectId) -> (f64, f64) {
    document
        .get_dictionary(page)
        .map(|page| Cadre::de_page(document, page).taille_vue())
        .unwrap_or((595.0, 842.0))
}

/// Une boîte de la page affichée, en fractions.
fn zone(b: [f64; 4], (largeur, hauteur): (f64, f64)) -> Zone {
    let x0 = (b[0] / largeur).clamp(0.0, 1.0);
    let y0 = (b[1] / hauteur).clamp(0.0, 1.0);
    let x1 = (b[2] / largeur).clamp(0.0, 1.0);
    let y1 = (b[3] / hauteur).clamp(0.0, 1.0);
    Zone {
        x: x0,
        y: y0,
        largeur: (x1 - x0).max(0.0),
        hauteur: (y1 - y0).max(0.0),
    }
}

/// Les images à décrire d'une page sans balises (leurs rangs parmi les dessins) : celles qui ne
/// sont ni déjà des décorations, ni le fond d'une page qui a du texte ; dans l'ordre du contenu.
fn images_a_decrire(dessins: &[Dessin], (largeur, hauteur): (f64, f64)) -> Vec<usize> {
    let a_du_texte = dessins.iter().any(|d| {
        matches!(
            d.sorte,
            SorteDessin::Texte | SorteDessin::Forme { texte: true, .. }
        )
    });
    dessins
        .iter()
        .enumerate()
        .filter(|(_, d)| {
            !d.artefact
                && matches!(
                    d.sorte,
                    SorteDessin::Image
                        | SorteDessin::Forme {
                            texte: false,
                            images: true
                        }
                )
        })
        .filter(|(_, d)| !(a_du_texte && d.aire() >= FOND * largeur * hauteur))
        .map(|(rang, _)| rang)
        .collect()
}

// ------------------------------------------------------------------ Un PDF déjà balisé

/// Une figure d'un PDF balisé : son objet, sa description, sa page et ses contenus balisés.
struct Figure {
    id: ObjectId,
    alt: Option<String>,
    page: Option<ObjectId>,
    mcids: Vec<i64>,
}

/// Les figures d'un PDF balisé (types ramenés par la table des rôles), dans l'ordre de l'arbre.
fn figures(document: &Document) -> Vec<Figure> {
    let mut trouvees = Vec::new();
    let Some(racine) = document
        .catalog()
        .ok()
        .and_then(|catalogue| catalogue.get(b"StructTreeRoot").ok())
        .and_then(|objet| dictionnaire(document, objet))
    else {
        return trouvees;
    };
    let roles = racine
        .get(b"RoleMap")
        .ok()
        .and_then(|objet| dictionnaire(document, objet));
    let mut vus = HashSet::new();
    let mut pile: Vec<(&Object, Option<ObjectId>, usize)> = racine
        .get(b"K")
        .map(|k| liste(document, k))
        .unwrap_or_default()
        .into_iter()
        .rev()
        .map(|objet| (objet, None, 0))
        .collect();
    while let Some((objet, page_parent, profondeur)) = pile.pop() {
        if profondeur > 256 || vus.len() > 200_000 {
            continue;
        }
        let Object::Reference(id) = objet else {
            continue;
        };
        if !vus.insert(*id) {
            continue;
        }
        let Some(element) = dictionnaire(document, objet) else {
            continue;
        };
        let Some(sorte) = nom(document, element, b"S") else {
            continue;
        };
        let page = element
            .get(b"Pg")
            .ok()
            .and_then(|objet| objet.as_reference().ok())
            .or(page_parent);
        let enfants = element
            .get(b"K")
            .map(|k| liste(document, k))
            .unwrap_or_default();
        if role(document, sorte, roles) == "Figure" {
            let mcids = enfants
                .iter()
                .filter_map(|enfant| match enfant {
                    Object::Integer(mcid) => Some(*mcid),
                    autre => dictionnaire(document, autre)
                        .filter(|d| nom(document, d, b"Type") == Some(b"MCR"))
                        .and_then(|d| entier(document, d, b"MCID")),
                })
                .collect();
            trouvees.push(Figure {
                id: *id,
                alt: texte_de(document, element, b"Alt"),
                page,
                mcids,
            });
        }
        pile.extend(
            enfants
                .into_iter()
                .rev()
                .filter(|enfant| matches!(enfant, Object::Reference(_)))
                .map(|enfant| (enfant, page, profondeur + 1)),
        );
    }
    trouvees
}

// ------------------------------------------------------------------ Préparer

/// Le titre du PDF : celui de ses métadonnées XMP, sinon de ses propriétés.
fn titre_actuel(document: &Document) -> Option<String> {
    let catalogue = document.catalog().ok()?;
    let xmp = catalogue
        .get(b"Metadata")
        .ok()
        .and_then(|objet| {
            crate::accessibilite::resoudre(document, objet)
                .as_stream()
                .ok()
        })
        .map(|flux| {
            String::from_utf8_lossy(
                &flux
                    .decompressed_content()
                    .unwrap_or_else(|_| flux.content.clone()),
            )
            .into_owned()
        });
    xmp.as_deref().and_then(titre_xmp).or_else(|| {
        document
            .trailer
            .get(b"Info")
            .ok()
            .and_then(|objet| dictionnaire(document, objet))
            .and_then(|info| texte_de(document, info, b"Title"))
    })
}

/// Ce qu'il faut savoir avant de rendre un PDF accessible : le titre et la langue proposés, les
/// images à décrire.
pub fn preparer(octets: Arc<Vec<u8>>, nom_fichier: &str) -> Result<Preparation, Erreur> {
    let document = pdf::charger(&octets, nom_fichier)?;
    let catalogue = document.catalog().ok();
    let balise = catalogue.is_some_and(|catalogue| catalogue.has(b"StructTreeRoot"));
    let titre = titre_actuel(&document)
        .or_else(|| {
            titres::trouver(octets.clone(), nom_fichier)
                .ok()
                .and_then(|titres| titres.into_iter().min_by_key(|t| (t.niveau, t.page)))
                .map(|titre| titre.titre)
        })
        .unwrap_or_else(|| {
            nom_fichier
                .rsplit_once('.')
                .map_or(nom_fichier, |(base, _)| base)
                .to_string()
        });
    let langue = catalogue.and_then(|catalogue| texte_de(&document, catalogue, b"Lang"));
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    let mut images = Vec::new();
    if balise {
        let figures = figures(&document);
        let mut par_page: HashMap<ObjectId, Vec<Dessin>> = HashMap::new();
        for (rang, figure) in figures.iter().enumerate() {
            let Some(page) = figure.page else {
                continue;
            };
            let Some(numero) = pages.iter().position(|&p| p == page) else {
                continue;
            };
            let dessins = par_page
                .entry(page)
                .or_insert_with(|| lire_page(&document, page).1);
            let boites: Vec<[f64; 4]> = dessins
                .iter()
                .filter(|d| d.mcid.is_some_and(|mcid| figure.mcids.contains(&mcid)))
                .map(|d| d.boite)
                .collect();
            let Some(union) = boites.into_iter().reduce(|a, b| {
                [
                    a[0].min(b[0]),
                    a[1].min(b[1]),
                    a[2].max(b[2]),
                    a[3].max(b[3]),
                ]
            }) else {
                continue;
            };
            images.push(ImageADecrire {
                id: format!("f{rang}"),
                page: numero,
                zone: zone(union, taille_vue(&document, page)),
                alt: figure.alt.clone(),
            });
        }
    } else {
        for (numero, &page) in pages.iter().enumerate() {
            let taille = taille_vue(&document, page);
            let (_, dessins) = lire_page(&document, page);
            for (rang, image) in images_a_decrire(&dessins, taille).into_iter().enumerate() {
                images.push(ImageADecrire {
                    id: format!("p{}-{}", numero + 1, rang + 1),
                    page: numero,
                    zone: zone(dessins[image].boite, taille),
                    alt: None,
                });
            }
        }
    }
    Ok(Preparation {
        balise,
        titre,
        langue,
        images,
        signe: signatures::a_des_signatures(&document, &octets),
        protege: document.encryption_state.is_some(),
    })
}

// ------------------------------------------------------------------ Les propriétés du document

fn echapper_xml(texte: &str) -> String {
    texte
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Les métadonnées XMP avec ce titre et cette langue : celles du PDF, complétées, ou nouvelles.
fn xmp_avec(xmp: Option<&str>, titre: &str, langue: &str) -> String {
    let titre_xml = format!(
        "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>",
        echapper_xml(titre)
    );
    let langue_xml = format!(
        "<dc:language><rdf:Bag><rdf:li>{}</rdf:li></rdf:Bag></dc:language>",
        echapper_xml(langue)
    );
    let remplacer = |xmp: &str, balise: &str, nouveau: &str| -> Option<String> {
        let debut = xmp.find(&format!("<dc:{balise}"))?;
        let fin = xmp[debut..].find(&format!("</dc:{balise}>"))? + debut + balise.len() + 6;
        Some(format!("{}{}{}", &xmp[..debut], nouveau, &xmp[fin..]))
    };
    if let Some(xmp) = xmp
        && xmp.contains("</rdf:RDF>")
    {
        let mut nouveau = xmp.to_string();
        let mut a_ajouter = String::new();
        match remplacer(&nouveau, "title", &titre_xml) {
            Some(remplace) => nouveau = remplace,
            None => a_ajouter.push_str(&titre_xml),
        }
        match remplacer(&nouveau, "language", &langue_xml) {
            Some(remplace) => nouveau = remplace,
            None => a_ajouter.push_str(&langue_xml),
        }
        if !a_ajouter.is_empty() {
            let description = format!(
                "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{a_ajouter}</rdf:Description>"
            );
            nouveau = nouveau.replacen("</rdf:RDF>", &format!("{description}</rdf:RDF>"), 1);
        }
        return nouveau;
    }
    format!(
        concat!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n",
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
            "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{}{}</rdf:Description>",
            "</rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"
        ),
        titre_xml, langue_xml
    )
}

/// La langue, le titre (propriétés, métadonnées XMP, affiché à la place du nom du fichier).
fn proprietes(document: &mut Document, titre: &str, langue: &str) -> Result<(), Erreur> {
    let catalogue_id = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| Erreur::simple("Le catalogue du PDF est introuvable."))?;
    // Les propriétés (Info).
    let info = match document.trailer.get(b"Info").and_then(Object::as_reference) {
        Ok(id) if document.get_dictionary(id).is_ok() => id,
        _ => {
            let id = document.add_object(Dictionary::new());
            document.trailer.set("Info", id);
            id
        }
    };
    if let Ok(info) = document.get_dictionary_mut(info) {
        info.set("Title", lopdf::text_string(titre));
    }
    // Les métadonnées XMP.
    let ancien = document
        .get_dictionary(catalogue_id)
        .ok()
        .and_then(|catalogue| catalogue.get(b"Metadata").ok())
        .and_then(|objet| objet.as_reference().ok());
    let xmp = ancien
        .and_then(|id| document.get_object(id).ok())
        .and_then(|objet| objet.as_stream().ok())
        .map(|flux| {
            String::from_utf8_lossy(
                &flux
                    .decompressed_content()
                    .unwrap_or_else(|_| flux.content.clone()),
            )
            .into_owned()
        });
    let flux = Stream::new(
        dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
        xmp_avec(xmp.as_deref(), titre, langue).into_bytes(),
    );
    let metadonnees = match ancien {
        Some(id) => {
            document.objects.insert(id, Object::Stream(flux));
            id
        }
        None => document.add_object(flux),
    };
    let mut preferences = document
        .get_dictionary(catalogue_id)
        .ok()
        .and_then(|catalogue| catalogue.get(b"ViewerPreferences").ok())
        .and_then(|objet| dictionnaire(document, objet))
        .cloned()
        .unwrap_or_default();
    preferences.set("DisplayDocTitle", true);
    let catalogue = document
        .get_dictionary_mut(catalogue_id)
        .map_err(|_| Erreur::simple("Le catalogue du PDF est introuvable."))?;
    catalogue.set("Metadata", metadonnees);
    catalogue.set("Lang", lopdf::text_string(langue));
    catalogue.set("ViewerPreferences", preferences);
    Ok(())
}

// ------------------------------------------------------------------ Les annotations

/// Une annotation d'une page, lue avant le balisage.
struct AnnotationLue {
    id: ObjectId,
    sorte: Vec<u8>,
    /// Sa boîte sur la page affichée, depuis le haut.
    boite: [f64; 4],
    contenu: Option<String>,
    adresse: Option<String>,
    /// Un champ : son nom (le sien ou celui de son parent), s'il est décrit, et l'objet où écrire
    /// sa description (le widget s'il a un nom, sinon son parent).
    champ: Option<(String, bool, ObjectId)>,
}

fn annotations_lues(document: &Document, page: ObjectId) -> Vec<AnnotationLue> {
    let Some(page_dict) = document.get_dictionary(page).ok() else {
        return Vec::new();
    };
    let cadre = Cadre::de_page(document, page_dict);
    let vue = cadre.vers_vue();
    let (_, hauteur) = cadre.taille_vue();
    let Ok(annots) = page_dict.get(b"Annots") else {
        return Vec::new();
    };
    let mut lues = Vec::new();
    for objet in liste(document, annots) {
        let Ok(id) = objet.as_reference() else {
            continue;
        };
        let Some(annotation) = dictionnaire(document, objet) else {
            continue;
        };
        let sorte = nom(document, annotation, b"Subtype")
            .unwrap_or_default()
            .to_vec();
        let cachee = entier(document, annotation, b"F").is_some_and(|f| f & 2 != 0);
        if sorte == b"Popup" || cachee {
            continue;
        }
        let rect = annotation
            .get(b"Rect")
            .ok()
            .and_then(|r| crate::geometrie::rectangle(document, r))
            .unwrap_or([0.0; 4]);
        let [x0, y0, x1, y1] = boite(
            vue,
            &[
                (rect[0], rect[1]),
                (rect[2], rect[1]),
                (rect[0], rect[3]),
                (rect[2], rect[3]),
            ],
        );
        let adresse = annotation
            .get(b"A")
            .ok()
            .and_then(|a| dictionnaire(document, a))
            .and_then(|action| texte_de(document, action, b"URI"));
        let champ = (sorte == b"Widget").then(|| {
            let parent_id = annotation
                .get(b"Parent")
                .ok()
                .and_then(|p| p.as_reference().ok());
            let parent = annotation
                .get(b"Parent")
                .ok()
                .and_then(|p| dictionnaire(document, p));
            let nom_propre = texte_de(document, annotation, b"T");
            let nom_champ = nom_propre
                .clone()
                .or_else(|| parent.and_then(|p| texte_de(document, p, b"T")))
                .unwrap_or_default();
            let decrit = texte_de(document, annotation, b"TU").is_some()
                || parent.is_some_and(|p| texte_de(document, p, b"TU").is_some());
            let champ_id = match (nom_propre, parent_id) {
                (None, Some(parent)) => parent,
                _ => id,
            };
            (nom_champ, decrit, champ_id)
        });
        lues.push(AnnotationLue {
            id,
            sorte,
            boite: [x0, hauteur - y1, x1, hauteur - y0],
            contenu: texte_de(document, annotation, b"Contents"),
            adresse,
            champ,
        });
    }
    lues
}

/// Un nom de champ en mots : « nom_prenom » → « Nom prenom ».
fn nom_en_mots(nom_champ: &str) -> String {
    let mots: String = nom_champ
        .rsplit('.')
        .next()
        .unwrap_or(nom_champ)
        .chars()
        .map(|c| if c == '_' || c == '-' { ' ' } else { c })
        .collect();
    let mots = mots.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lettres = mots.chars();
    match lettres.next() {
        Some(premiere) => premiere.to_uppercase().chain(lettres).collect(),
        None => String::new(),
    }
}

/// Le nom d'une sorte de commentaire, pour le décrire quand il n'a pas de texte.
fn sorte_de_commentaire(sorte: &[u8]) -> &'static str {
    match sorte {
        b"Text" => "Note",
        b"FreeText" => "Texte ajouté",
        b"Highlight" => "Surlignage",
        b"Underline" => "Soulignement",
        b"StrikeOut" => "Texte barré",
        b"Squiggly" => "Soulignement ondulé",
        b"Stamp" => "Tampon",
        b"Ink" => "Dessin à main levée",
        b"Square" => "Rectangle",
        b"Circle" => "Ellipse",
        b"Line" => "Trait",
        b"Polygon" | b"PolyLine" => "Forme",
        b"FileAttachment" => "Fichier joint",
        b"Sound" => "Son",
        b"Screen" | b"RichMedia" | b"Movie" => "Vidéo",
        _ => "Commentaire",
    }
}

/// Le texte d'une zone de la page (les caractères dont le milieu y est), mot après mot.
fn texte_sous(caracteres: &[Caractere], zone: [f64; 4]) -> String {
    let mut dedans: Vec<&Caractere> = caracteres
        .iter()
        .filter(|c| c.sens == 0)
        .filter(|c| {
            let x = (c.debut + c.fin) / 2.0;
            let y = c.ligne - c.taille * 0.3;
            zone[0] <= x && x <= zone[2] && zone[1] <= y && y <= zone[3]
        })
        .collect();
    dedans.sort_by(|a, b| {
        (a.ligne / 2.0)
            .round()
            .total_cmp(&(b.ligne / 2.0).round())
            .then(a.debut.total_cmp(&b.debut))
    });
    let mut texte = String::new();
    let mut avant: Option<&Caractere> = None;
    for caractere in dedans {
        if let Some(avant) = avant
            && (caractere.debut - avant.fin > 0.2 * caractere.taille
                || (caractere.ligne - avant.ligne).abs() > 0.5 * caractere.taille)
            && !texte.ends_with(' ')
        {
            texte.push(' ');
        }
        texte.push_str(&caractere.texte);
        avant = Some(caractere);
    }
    texte.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ Baliser

/// Un élément de la structure en construction.
struct Noeud {
    id: ObjectId,
    sorte: String,
    parent: Option<usize>,
    page: Option<ObjectId>,
    enfants: Vec<Object>,
    alt: Option<String>,
    attributs: Option<Dictionary>,
}

/// La structure en construction : ses éléments, et ce que désigne chaque clé du ParentTree.
struct Structure {
    noeuds: Vec<Noeud>,
    parents: Vec<(i64, Object)>,
}

impl Structure {
    fn noeud(&mut self, document: &mut Document, sorte: &str, parent: Option<usize>) -> usize {
        let rang = self.noeuds.len();
        self.noeuds.push(Noeud {
            id: document.new_object_id(),
            sorte: sorte.to_string(),
            parent,
            page: None,
            enfants: Vec::new(),
            alt: None,
            attributs: None,
        });
        if let Some(parent) = parent {
            let id = self.noeuds[rang].id;
            self.noeuds[parent].enfants.push(Object::Reference(id));
        }
        rang
    }

    /// Un contenu balisé de `page` pour l'élément `rang`.
    fn mcid(&mut self, rang: usize, page: ObjectId, mcid: i64) {
        let noeud = &mut self.noeuds[rang];
        let page_du_noeud = *noeud.page.get_or_insert(page);
        noeud.enfants.push(if page_du_noeud == page {
            Object::Integer(mcid)
        } else {
            Object::Dictionary(dictionary! { "Type" => "MCR", "Pg" => page, "MCID" => mcid })
        });
    }

    /// Une annotation (lien, champ, commentaire) pour l'élément `rang`.
    fn objet(&mut self, rang: usize, page: ObjectId, annotation: ObjectId) {
        let noeud = &mut self.noeuds[rang];
        noeud.page.get_or_insert(page);
        noeud.enfants.push(Object::Dictionary(
            dictionary! { "Type" => "OBJR", "Obj" => annotation, "Pg" => page },
        ));
    }
}

/// Ce qu'est un paragraphe de la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SorteBloc {
    Titre(usize),
    Paragraphe,
    Puce,
    /// Une ligne faite de colonnes (une rangée de tableau).
    Rangee,
    Decoration,
}

/// Un paragraphe de la page : ses lignes, sa sorte, sa boîte, et la zone de la page (bande ou
/// colonne, dans l'ordre de lecture) où il est.
struct Bloc {
    lignes: Vec<Ligne>,
    sorte: SorteBloc,
    boite: [f64; 4],
    zone: usize,
}

fn boite_de_lignes(lignes: &[Ligne]) -> [f64; 4] {
    let gauche = lignes
        .iter()
        .map(Ligne::debut)
        .fold(f64::INFINITY, f64::min);
    let droite = lignes
        .iter()
        .map(Ligne::fin)
        .fold(f64::NEG_INFINITY, f64::max);
    let haut = lignes
        .iter()
        .map(|l| l.base - 0.9 * l.taille)
        .fold(f64::INFINITY, f64::min);
    let bas = lignes
        .iter()
        .map(|l| l.base + 0.3 * l.taille)
        .fold(f64::NEG_INFINITY, f64::max);
    [gauche, haut, droite, bas]
}

fn texte_de_lignes(lignes: &[Ligne]) -> String {
    lignes
        .iter()
        .flat_map(|ligne| ligne.segments.iter().map(|s| s.texte()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Un texte sans ses chiffres ni ses blancs en trop, en minuscules : pour reconnaître un en-tête
/// ou un pied de page répété (« Page 3 sur 12 » comme « Page 4 sur 12 »).
fn sans_chiffres(texte: &str) -> String {
    texte
        .chars()
        .filter(|c| !c.is_ascii_digit())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Un numéro de page : « 3 », « - 3 - », « Page 3 », « 3 / 12 », « Page 3 sur 12 ».
fn numero_de_page(texte: &str) -> bool {
    let reste = sans_chiffres(texte);
    texte.chars().any(|c| c.is_ascii_digit())
        && matches!(
            reste
                .replace(['-', '–', '—', '/', '|', '.', ' '], "")
                .as_str(),
            "" | "page" | "pagesur" | "pageof" | "p" | "sur" | "of"
        )
}

/// Une zone de la page, à lire d'un seul tenant (une bande sur toute la largeur, ou une colonne) :
/// ses lignes et sa place.
struct ZoneLue {
    lignes: Vec<Ligne>,
    boite: [f64; 4],
}

/// Le texte d'une page, lu par le lecteur de texte : ses zones dans l'ordre de lecture, avec leurs
/// lignes (horizontales), et ses caractères.
struct PageLue {
    zones: Vec<ZoneLue>,
    caracteres: Vec<Caractere>,
    largeur: f64,
    hauteur: f64,
}

impl PageLue {
    /// Lit une page : ses zones (colonnes comprises), puis les lignes de chacune.
    fn lire(page: &contenu::Page) -> PageLue {
        let horizontaux: Vec<&Caractere> = page
            .caracteres
            .iter()
            .filter(|c| c.sens == 0 && !c.texte.trim().is_empty())
            .collect();
        let zones = colonnes::zones(horizontaux, page.largeur, page.hauteur)
            .into_iter()
            .map(|zone| ZoneLue {
                lignes: pdf_en_word::lignes(zone.caracteres),
                boite: zone.boite,
            })
            .collect();
        PageLue {
            zones,
            caracteres: page.caracteres.clone(),
            largeur: page.largeur,
            hauteur: page.hauteur,
        }
    }

    /// La page est-elle en colonnes (une zone moins large qu'elle) ?
    fn en_colonnes(&self) -> bool {
        self.zones
            .iter()
            .any(|zone| zone.boite[0] > 0.0 || zone.boite[2] < self.largeur)
    }

    /// La zone où se lit ce qui est en (x, y) : celle qui le contient, sinon la plus proche.
    fn zone_de(&self, x: f64, y: f64) -> usize {
        self.zones
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| {
                colonnes::distance(a.boite, x, y).total_cmp(&colonnes::distance(b.boite, x, y))
            })
            .map_or(0, |(rang, _)| rang)
    }
}

/// Les textes (sans chiffres) qui reviennent dans les marges de bien des pages : les en-têtes et
/// les pieds de page.
fn repetes(pages: &[PageLue]) -> HashSet<String> {
    let mut compte: HashMap<String, usize> = HashMap::new();
    for page in pages {
        let mut vus: HashSet<String> = HashSet::new();
        for ligne in page.zones.iter().flat_map(|zone| &zone.lignes) {
            let dans_la_marge =
                ligne.base < MARGE * page.hauteur || ligne.base > (1.0 - MARGE) * page.hauteur;
            let texte = sans_chiffres(&texte_de_lignes(std::slice::from_ref(ligne)));
            if dans_la_marge && !texte.is_empty() && vus.insert(texte.clone()) {
                *compte.entry(texte).or_default() += 1;
            }
        }
    }
    let seuil = 2.max(pages.len().div_ceil(2));
    compte
        .into_iter()
        .filter(|(_, nombre)| pages.len() >= 2 && *nombre >= seuil)
        .map(|(texte, _)| texte)
        .collect()
}

/// Les petits tracés de la page qui peuvent être des puces dessinées (un disque, un carré, un
/// losange : Chrome et bien des logiciels dessinent ainsi les puces de leurs listes).
fn puces_dessinees(dessins: &[Dessin]) -> Vec<[f64; 4]> {
    dessins
        .iter()
        .filter(|dessin| dessin.sorte == SorteDessin::Trace)
        .map(|dessin| dessin.boite)
        .filter(|b| {
            let (largeur, hauteur) = (b[2] - b[0], b[3] - b[1]);
            (0.8..=9.0).contains(&largeur)
                && (0.8..=9.0).contains(&hauteur)
                && (0.5..=2.0).contains(&(largeur / hauteur))
        })
        .collect()
}

/// Une puce dessinée juste avant la ligne : plus petite que les lettres, à moins de deux tailles
/// de son début, à mi-hauteur des minuscules.
fn a_une_puce_dessinee(ligne: &Ligne, puces: &[[f64; 4]]) -> bool {
    let taille = ligne.taille.max(1.0);
    puces.iter().any(|p| {
        let centre = (p[1] + p[3]) / 2.0;
        p[2] - p[0] <= 0.7 * taille
            && p[3] - p[1] <= 0.7 * taille
            && p[2] <= ligne.debut() + 0.5
            && ligne.debut() - p[2] <= 2.0 * taille
            && (ligne.base - 0.75 * taille..=ligne.base - 0.05 * taille).contains(&centre)
    })
}

/// Les lignes d'un élément de liste dont la puce (ou le numéro) est seule avant une tabulation :
/// les suivantes, au même retrait que son texte, le continuent (`pdf_en_word` n'en fait pas un
/// paragraphe, la ligne de la puce ayant deux morceaux).
fn continue_l_element(element: &[Ligne], suite: &[Ligne]) -> bool {
    let (Some(premiere), Some(derniere), Some(suivante)) =
        (element.first(), element.last(), suite.first())
    else {
        return false;
    };
    if !premiere.puce_isolee() || premiere.segments.len() != 2 {
        return false;
    }
    let taille = premiere.taille.max(1.0);
    let ecart = suivante.base - derniere.base;
    suite
        .iter()
        .all(|l| l.segments.len() == 1 && !l.commence_par_une_puce())
        && (suivante.taille - premiere.taille).abs() <= 1.0
        && (0.9 * taille..=1.75 * taille).contains(&ecart)
        && (suivante.debut() - premiere.segments[1].debut).abs() <= 0.6 * taille
}

/// Les paragraphes d'une page, zone par zone, classés : titre (d'après les titres trouvés),
/// élément de liste (une puce écrite, seule avant une tabulation, ou dessinée), rangée de tableau,
/// en-tête ou pied de page, paragraphe. Une ligne qui a une puce dessinée ouvre un paragraphe ;
/// celles qui suivent une puce seule, au retrait de son texte, la continuent.
fn blocs_de_page(
    page: &PageLue,
    numero: usize,
    titres: &[titres::TitreTrouve],
    repetes: &HashSet<String>,
    puces: &[[f64; 4]],
) -> Vec<Bloc> {
    page.zones
        .iter()
        .enumerate()
        .flat_map(|(rang_zone, zone)| {
            let (_, droite) = pdf_en_word::bords(&zone.lignes, page.largeur);
            // Coupés à chaque puce dessinée.
            let mut blocs: Vec<Vec<Ligne>> = Vec::new();
            for bloc in pdf_en_word::blocs(zone.lignes.clone(), droite) {
                let mut courant: Vec<Ligne> = Vec::new();
                for ligne in bloc {
                    if !courant.is_empty() && a_une_puce_dessinee(&ligne, puces) {
                        blocs.push(std::mem::take(&mut courant));
                    }
                    courant.push(ligne);
                }
                blocs.push(courant);
            }
            // Les suites d'une puce seule, rattachées à elle.
            let mut rattaches: Vec<Vec<Ligne>> = Vec::new();
            for bloc in blocs {
                match rattaches.last_mut() {
                    Some(element) if continue_l_element(element, &bloc) => element.extend(bloc),
                    _ => rattaches.push(bloc),
                }
            }
            rattaches.into_iter().map(move |lignes| (rang_zone, lignes))
        })
        .map(|(zone, lignes)| {
            let boite = boite_de_lignes(&lignes);
            let texte = texte_de_lignes(&lignes);
            let dans_la_marge =
                boite[3] < MARGE * page.hauteur || boite[1] > (1.0 - MARGE) * page.hauteur;
            let premiere = lignes[0]
                .segments
                .iter()
                .map(|s| s.texte())
                .collect::<Vec<_>>();
            let premiere = premiere.join(" ");
            let titre = titres.iter().find(|titre| {
                titre.page == numero
                    && !premiere.trim().is_empty()
                    && titre.titre.trim_start().starts_with(premiere.trim())
                    && (titre.y - boite[1]).abs() < 3.0 * lignes[0].taille.max(1.0)
            });
            let puce_seule = lignes[0].puce_isolee() && lignes[0].segments.len() == 2;
            let sorte = if dans_la_marge
                && (repetes.contains(&sans_chiffres(&texte)) || numero_de_page(&texte))
            {
                SorteBloc::Decoration
            } else if let Some(titre) = titre {
                SorteBloc::Titre(titre.niveau.max(1))
            } else if puce_seule || a_une_puce_dessinee(&lignes[0], puces) {
                SorteBloc::Puce
            } else if lignes.len() == 1 && lignes[0].segments.len() >= 2 {
                SorteBloc::Rangee
            } else if lignes[0].commence_par_une_puce() {
                SorteBloc::Puce
            } else {
                SorteBloc::Paragraphe
            };
            Bloc {
                lignes,
                sorte,
                boite,
                zone,
            }
        })
        .collect()
}

/// Le paragraphe (et, pour une rangée, la colonne) où est un texte de la page : la ligne de même
/// base qui le recouvre, sinon le paragraphe le plus proche.
fn place_du_texte(blocs: &[Bloc], dessin: &Dessin) -> Option<(usize, usize)> {
    let (cx, cy) = dessin.centre();
    let mut meilleur: Option<(f64, usize, usize)> = None;
    for (rang, bloc) in blocs.iter().enumerate() {
        for ligne in &bloc.lignes {
            let ecart = (ligne.base - dessin.base).abs();
            if ecart > (0.45 * ligne.taille.max(dessin.taille)).max(1.5) {
                continue;
            }
            if dessin.boite[2] < ligne.debut() - ligne.taille
                || dessin.boite[0] > ligne.fin() + ligne.taille
            {
                continue;
            }
            let colonne = ligne
                .segments
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    let distance = |s: &&pdf_en_word::Segment| {
                        if cx < s.debut {
                            s.debut - cx
                        } else if cx > s.fin {
                            cx - s.fin
                        } else {
                            0.0
                        }
                    };
                    distance(a).total_cmp(&distance(b))
                })
                .map_or(0, |(colonne, _)| colonne);
            if meilleur.is_none_or(|(e, _, _)| ecart < e) {
                meilleur = Some((ecart, rang, colonne));
            }
        }
    }
    if let Some((_, rang, colonne)) = meilleur {
        return Some((rang, colonne));
    }
    // Sinon : le paragraphe dont la boîte est la plus proche.
    blocs
        .iter()
        .enumerate()
        .filter(|(_, bloc)| bloc.sorte != SorteBloc::Decoration)
        .min_by(|(_, a), (_, b)| {
            let distance = |b: &[f64; 4]| {
                let dx = (b[0] - cx).max(cx - b[2]).max(0.0);
                let dy = (b[1] - cy).max(cy - b[3]).max(0.0);
                dx * dx + dy * dy
            };
            distance(&a.boite).total_cmp(&distance(&b.boite))
        })
        .map(|(rang, _)| (rang, 0))
}

/// Ce qui entoure des opérations de la page : une balise et son contenu balisé, ou une décoration.
#[derive(Debug, Clone)]
enum Marque {
    Balise { sorte: String, mcid: i64 },
    Decoration { pagination: bool },
}

#[derive(Debug, Clone)]
struct Enveloppe {
    debut: usize,
    fin: usize,
    marque: Marque,
}

/// Les opérations qui ne dessinent rien dans un objet texte : deux textes d'un même élément qui
/// ne sont séparés que par elles partagent un même contenu balisé.
fn neutre(operateur: &str) -> bool {
    matches!(
        operateur,
        "Tf" | "Td"
            | "TD"
            | "Tm"
            | "T*"
            | "Tc"
            | "Tw"
            | "Tz"
            | "TL"
            | "Ts"
            | "Tr"
            | "g"
            | "G"
            | "rg"
            | "RG"
            | "k"
            | "K"
            | "cs"
            | "CS"
            | "sc"
            | "scn"
            | "SC"
            | "SCN"
    )
}

/// Les opérations de la page, entourées de leurs balises. Un contenu déjà balisé (MCID) d'un PDF
/// sans arbre de balises perd son numéro : il serait imbriqué dans les nouveaux.
fn reecrire(operations: Vec<Operation>, mut enveloppes: Vec<Enveloppe>) -> Vec<Operation> {
    enveloppes.sort_by_key(|enveloppe| enveloppe.debut);
    let mut ouvertures: HashMap<usize, Vec<Operation>> = HashMap::new();
    let mut fermetures: HashMap<usize, usize> = HashMap::new();
    for enveloppe in &enveloppes {
        let ouverture = match &enveloppe.marque {
            Marque::Balise { sorte, mcid } => Operation::new(
                "BDC",
                vec![
                    Object::Name(sorte.as_bytes().to_vec()),
                    Object::Dictionary(dictionary! { "MCID" => *mcid }),
                ],
            ),
            Marque::Decoration { pagination: true } => Operation::new(
                "BDC",
                vec![
                    "Artifact".into(),
                    Object::Dictionary(dictionary! { "Type" => "Pagination" }),
                ],
            ),
            Marque::Decoration { pagination: false } => {
                Operation::new("BMC", vec!["Artifact".into()])
            }
        };
        ouvertures
            .entry(enveloppe.debut)
            .or_default()
            .push(ouverture);
        *fermetures.entry(enveloppe.fin).or_default() += 1;
    }
    let mut sortie = Vec::with_capacity(operations.len() + 2 * enveloppes.len());
    for (rang, mut operation) in operations.into_iter().enumerate() {
        if let Some(ouvertures) = ouvertures.remove(&rang) {
            sortie.extend(ouvertures);
        }
        if operation.operator == "BDC"
            && let Some(Object::Dictionary(proprietes)) = operation.operands.get(1)
            && proprietes.has(b"MCID")
        {
            let balise = operation.operands.first().cloned().into_iter().collect();
            operation = Operation::new("BMC", balise);
        }
        sortie.push(operation);
        for _ in 0..fermetures.remove(&rang).unwrap_or(0) {
            sortie.push(Operation::new("EMC", Vec::new()));
        }
    }
    sortie
}

/// Une page telle que le PDF l'écrit, lue avant le balisage : ses opérations, ses dessins, ses
/// annotations et sa taille affichée.
struct PageLueDuPdf {
    operations: Vec<Operation>,
    dessins: Vec<Dessin>,
    annotations: Vec<AnnotationLue>,
    taille: (f64, f64),
}

/// Où va un dessin de la page : l'élément qui le balise, ou une décoration.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Destination {
    Element(usize),
    Decoration { pagination: bool },
    Rien,
}

/// Balise un PDF qui ne l'est pas (voir le début du module).
fn baliser(
    document: &mut Document,
    octets: &Arc<Vec<u8>>,
    nom_fichier: &str,
    descriptions: &HashMap<&str, &Description>,
    bilan: &mut Bilan,
) -> Result<(), Erreur> {
    let mut lues: Vec<PageLue> = Vec::new();
    contenu::relever_une_a_une(
        octets.clone(),
        nom_fichier,
        None,
        Images::Aucune,
        |_, page| {
            lues.push(PageLue::lire(&page));
            Ok(())
        },
    )?;
    let titres = titres::trouver(octets.clone(), nom_fichier).unwrap_or_default();
    let repetes = repetes(&lues);
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();

    // Tout est lu avant de rien changer : le contenu, les dessins et les annotations des pages.
    let lectures: Vec<PageLueDuPdf> = pages
        .iter()
        .map(|&page| {
            let (operations, dessins) = lire_page(document, page);
            PageLueDuPdf {
                operations,
                dessins,
                annotations: annotations_lues(document, page),
                taille: taille_vue(document, page),
            }
        })
        .collect();

    let mut structure = Structure {
        noeuds: Vec::new(),
        parents: Vec::new(),
    };
    let racine_document = structure.noeud(document, "Document", None);
    let mut niveau_precedent = 0usize;
    let mut cle_suivante = pages.len() as i64;
    let vide = PageLue {
        zones: Vec::new(),
        caracteres: Vec::new(),
        largeur: 0.0,
        hauteur: 0.0,
    };
    for (numero, (&page, lecture)) in pages.iter().zip(lectures).enumerate() {
        let PageLueDuPdf {
            operations,
            dessins,
            annotations,
            taille,
        } = lecture;
        let lue = lues.get(numero).unwrap_or(&vide);
        let blocs = blocs_de_page(lue, numero, &titres, &repetes, &puces_dessinees(&dessins));
        if lue.en_colonnes() {
            bilan.colonnes += 1;
        }

        // L'ordre de lecture : zone par zone (une page en colonnes se lit colonne par colonne),
        // les paragraphes et les figures de haut en bas ; une figure se lit dans la zone de son
        // centre.
        let figures = images_a_decrire(&dessins, taille);
        enum Item {
            Bloc(usize),
            Figure(usize, usize),
        }
        let mut items: Vec<((usize, f64), Item)> = blocs
            .iter()
            .enumerate()
            .filter(|(_, bloc)| bloc.sorte != SorteBloc::Decoration)
            .map(|(rang, bloc)| ((bloc.zone, bloc.boite[1]), Item::Bloc(rang)))
            .collect();
        for (rang_figure, &rang) in figures.iter().enumerate() {
            let (x, y) = dessins[rang].centre();
            items.push((
                (lue.zone_de(x, y), dessins[rang].boite[1]),
                Item::Figure(rang, rang_figure),
            ));
        }
        items.sort_by(|a, b| a.0.0.cmp(&b.0.0).then(a.0.1.total_cmp(&b.0.1)));

        // Les éléments de la page, dans cet ordre ; les listes et les tableaux regroupés.
        let mut element_du_bloc: HashMap<usize, usize> = HashMap::new();
        let mut cellules: HashMap<(usize, usize), usize> = HashMap::new();
        let mut destination_figure: HashMap<usize, Destination> = HashMap::new();
        let mut liste_ouverte: Option<usize> = None;
        let mut tableau_ouvert: Option<(usize, Vec<f64>)> = None;
        for (rang_item, (_, item)) in items.iter().enumerate() {
            match item {
                Item::Bloc(rang) => {
                    let bloc = &blocs[*rang];
                    let suivant_meme = |sorte: SorteBloc| matches!(items.get(rang_item + 1), Some((_, Item::Bloc(s))) if blocs[*s].sorte == sorte);
                    let precedent_meme = |sorte: SorteBloc| {
                        rang_item > 0
                            && matches!(items.get(rang_item - 1), Some((_, Item::Bloc(s))) if blocs[*s].sorte == sorte)
                    };
                    if bloc.sorte != SorteBloc::Puce {
                        liste_ouverte = None;
                    }
                    if bloc.sorte != SorteBloc::Rangee {
                        tableau_ouvert = None;
                    }
                    match bloc.sorte {
                        SorteBloc::Titre(niveau) => {
                            let niveau = niveau.min(niveau_precedent + 1).clamp(1, 6);
                            niveau_precedent = niveau;
                            let element = structure.noeud(
                                document,
                                &format!("H{niveau}"),
                                Some(racine_document),
                            );
                            element_du_bloc.insert(*rang, element);
                            bilan.titres += 1;
                        }
                        SorteBloc::Puce => {
                            let liste = match liste_ouverte {
                                Some(liste) => liste,
                                None => {
                                    bilan.listes += 1;
                                    let liste =
                                        structure.noeud(document, "L", Some(racine_document));
                                    liste_ouverte = Some(liste);
                                    liste
                                }
                            };
                            let element = structure.noeud(document, "LI", Some(liste));
                            let corps = structure.noeud(document, "LBody", Some(element));
                            element_du_bloc.insert(*rang, corps);
                        }
                        SorteBloc::Rangee
                            if suivant_meme(SorteBloc::Rangee)
                                || precedent_meme(SorteBloc::Rangee) =>
                        {
                            if tableau_ouvert.is_none() {
                                bilan.tableaux += 1;
                                let tableau =
                                    structure.noeud(document, "Table", Some(racine_document));
                                // Les colonnes du tableau : les débuts des morceaux de ses rangées.
                                let mut debuts: Vec<f64> = Vec::new();
                                for (_, item) in &items[rang_item..] {
                                    let Item::Bloc(s) = item else { break };
                                    if blocs[*s].sorte != SorteBloc::Rangee {
                                        break;
                                    }
                                    for segment in &blocs[*s].lignes[0].segments {
                                        if !debuts.iter().any(|d| {
                                            (d - segment.debut).abs()
                                                < 0.8 * blocs[*s].lignes[0].taille.max(4.0)
                                        }) {
                                            debuts.push(segment.debut);
                                        }
                                    }
                                }
                                debuts.sort_by(f64::total_cmp);
                                tableau_ouvert = Some((tableau, debuts));
                            }
                            let Some((tableau, debuts)) = tableau_ouvert.clone() else {
                                continue;
                            };
                            let premiere = structure.noeuds[tableau].enfants.is_empty();
                            let rangee = structure.noeud(document, "TR", Some(tableau));
                            let colonnes: Vec<usize> = (0..debuts.len())
                                .map(|_| {
                                    let cellule = structure.noeud(
                                        document,
                                        if premiere { "TH" } else { "TD" },
                                        Some(rangee),
                                    );
                                    if premiere {
                                        structure.noeuds[cellule].attributs = Some(
                                            dictionary! { "O" => "Table", "Scope" => "Column" },
                                        );
                                    }
                                    cellule
                                })
                                .collect();
                            for (colonne_ligne, segment) in
                                bloc.lignes[0].segments.iter().enumerate()
                            {
                                let colonne = debuts
                                    .iter()
                                    .enumerate()
                                    .min_by(|(_, a), (_, b)| {
                                        (*a - segment.debut)
                                            .abs()
                                            .total_cmp(&(*b - segment.debut).abs())
                                    })
                                    .map_or(0, |(colonne, _)| colonne);
                                if let Some(&cellule) = colonnes.get(colonne) {
                                    cellules.insert((*rang, colonne_ligne), cellule);
                                }
                            }
                            if let Some(&premiere_cellule) = colonnes.first() {
                                element_du_bloc.insert(*rang, premiere_cellule);
                            }
                        }
                        _ => {
                            let element = structure.noeud(document, "P", Some(racine_document));
                            element_du_bloc.insert(*rang, element);
                            bilan.paragraphes += 1;
                        }
                    }
                }
                Item::Figure(rang, rang_figure) => {
                    liste_ouverte = None;
                    tableau_ouvert = None;
                    let id = format!("p{}-{}", numero + 1, rang_figure + 1);
                    let description = descriptions.get(id.as_str());
                    if description.is_some_and(|d| d.decorative) {
                        bilan.images_decoratives += 1;
                        destination_figure
                            .insert(*rang, Destination::Decoration { pagination: false });
                        continue;
                    }
                    let element = structure.noeud(document, "Figure", Some(racine_document));
                    let texte = description
                        .map(|d| d.texte.trim())
                        .filter(|t| !t.is_empty());
                    match texte {
                        Some(texte) => {
                            structure.noeuds[element].alt = Some(texte.to_string());
                            bilan.images_decrites += 1;
                        }
                        None => bilan.images_sans_description += 1,
                    }
                    let b = dessins[*rang].boite;
                    let (_, hauteur) = taille;
                    structure.noeuds[element].attributs = Some(dictionary! {
                        "O" => "Layout",
                        "BBox" => vec![b[0].into(), (hauteur - b[3]).into(), b[2].into(), (hauteur - b[1]).into()],
                    });
                    destination_figure.insert(*rang, Destination::Element(element));
                }
            }
        }
        bilan.decorations += blocs
            .iter()
            .filter(|b| b.sorte == SorteBloc::Decoration)
            .count();

        // Chaque dessin, à sa place.
        let mut destinations: Vec<Destination> = Vec::with_capacity(dessins.len());
        let mut sans_place: Option<usize> = None;
        for (rang, dessin) in dessins.iter().enumerate() {
            let destination = if dessin.artefact {
                Destination::Rien
            } else {
                match dessin.sorte {
                    SorteDessin::Texte | SorteDessin::Forme { texte: true, .. } => {
                        match place_du_texte(&blocs, dessin) {
                            Some((bloc, _)) if blocs[bloc].sorte == SorteBloc::Decoration => {
                                Destination::Decoration { pagination: true }
                            }
                            Some((bloc, colonne)) => match cellules.get(&(bloc, colonne)) {
                                Some(&cellule) => Destination::Element(cellule),
                                None => element_du_bloc
                                    .get(&bloc)
                                    .map_or(Destination::Rien, |&e| Destination::Element(e)),
                            },
                            None => {
                                let element = *sans_place.get_or_insert_with(|| {
                                    bilan.paragraphes += 1;
                                    structure.noeud(document, "P", Some(racine_document))
                                });
                                Destination::Element(element)
                            }
                        }
                    }
                    SorteDessin::Image | SorteDessin::Forme { .. } => {
                        destination_figure.get(&rang).copied().unwrap_or_else(|| {
                            if dessin.aire() >= FOND * taille.0 * taille.1 {
                                bilan.decorations += 1;
                            }
                            Destination::Decoration { pagination: false }
                        })
                    }
                    SorteDessin::Trace => Destination::Decoration { pagination: false },
                }
            };
            destinations.push(destination);
        }
        // Les enveloppes : deux textes voisins d'un même élément partagent un contenu balisé.
        let mut enveloppes: Vec<Enveloppe> = Vec::new();
        let mut mcids: Vec<usize> = Vec::new();
        let mut precedent: Option<(usize, Destination)> = None;
        for (rang, (dessin, destination)) in dessins.iter().zip(&destinations).enumerate() {
            match destination {
                Destination::Rien => {
                    precedent = None;
                }
                Destination::Decoration { pagination } => {
                    enveloppes.push(Enveloppe {
                        debut: dessin.debut,
                        fin: dessin.fin,
                        marque: Marque::Decoration {
                            pagination: *pagination,
                        },
                    });
                    precedent = None;
                }
                Destination::Element(element) => {
                    let continue_la_precedente =
                        precedent.is_some_and(|(avant, sa_destination)| {
                            sa_destination == *destination
                                && dessins[avant].sorte == SorteDessin::Texte
                                && dessin.sorte == SorteDessin::Texte
                                && operations[dessins[avant].fin + 1..dessin.debut]
                                    .iter()
                                    .all(|operation| neutre(&operation.operator))
                        });
                    if continue_la_precedente && let Some(derniere) = enveloppes.last_mut() {
                        derniere.fin = dessin.fin;
                    } else {
                        let mcid = mcids.len() as i64;
                        mcids.push(*element);
                        structure.mcid(*element, page, mcid);
                        enveloppes.push(Enveloppe {
                            debut: dessin.debut,
                            fin: dessin.fin,
                            marque: Marque::Balise {
                                sorte: structure.noeuds[*element].sorte.clone(),
                                mcid,
                            },
                        });
                    }
                    precedent = Some((rang, *destination));
                }
            }
        }

        // Les annotations : les liens dans leur paragraphe, les champs et les commentaires à
        // leur place.
        let mut a_des_annotations = false;
        for annotation in annotations {
            a_des_annotations = true;
            let (cx, cy) = (
                (annotation.boite[0] + annotation.boite[2]) / 2.0,
                (annotation.boite[1] + annotation.boite[3]) / 2.0,
            );
            let bloc_dessous = blocs.iter().enumerate().find(|(_, bloc)| {
                bloc.sorte != SorteBloc::Decoration
                    && bloc.boite[0] - 2.0 <= cx
                    && cx <= bloc.boite[2] + 2.0
                    && bloc.boite[1] - 2.0 <= cy
                    && cy <= bloc.boite[3] + 2.0
            });
            let parent = bloc_dessous
                .and_then(|(rang, _)| element_du_bloc.get(&rang).copied())
                .unwrap_or(racine_document);
            let (sorte, mise_a_jour): (&str, Dictionary) = match annotation.sorte.as_slice() {
                b"Link" => {
                    bilan.liens += 1;
                    let mut maj = Dictionary::new();
                    if annotation.contenu.is_none() {
                        let texte = texte_sous(&lue.caracteres, annotation.boite);
                        let description = if !texte.is_empty() {
                            texte
                        } else {
                            annotation.adresse.clone().unwrap_or_else(|| "Lien".into())
                        };
                        maj.set("Contents", lopdf::text_string(&description));
                    }
                    ("Link", maj)
                }
                b"Widget" => {
                    bilan.champs += 1;
                    if let Some((nom_champ, false, champ_id)) = &annotation.champ {
                        let mots = nom_en_mots(nom_champ);
                        if !mots.is_empty()
                            && let Ok(champ) = document.get_dictionary_mut(*champ_id)
                        {
                            champ.set("TU", lopdf::text_string(&mots));
                        }
                    }
                    ("Form", Dictionary::new())
                }
                _ => {
                    bilan.commentaires += 1;
                    ("Annot", Dictionary::new())
                }
            };
            let element = structure.noeud(document, sorte, Some(parent));
            if sorte == "Annot" {
                structure.noeuds[element].alt = Some(
                    annotation
                        .contenu
                        .clone()
                        .unwrap_or_else(|| sorte_de_commentaire(&annotation.sorte).to_string()),
                );
            }
            structure.objet(element, page, annotation.id);
            let cle = cle_suivante;
            cle_suivante += 1;
            structure
                .parents
                .push((cle, Object::Reference(structure.noeuds[element].id)));
            if let Ok(dict) = document.get_dictionary_mut(annotation.id) {
                dict.set("StructParent", cle);
                for (cle_maj, valeur) in mise_a_jour.into_iter() {
                    dict.set(cle_maj, valeur);
                }
            }
        }

        // Le contenu de la page, balisé ; sa clé dans le ParentTree ; l'ordre de tabulation.
        let contenu = Content {
            operations: reecrire(operations, enveloppes),
        }
        .encode()
        .map_err(|erreur| {
            Erreur::simple(format!(
                "Le contenu d'une page n'a pas pu être écrit : {erreur}"
            ))
        })?;
        let flux = document.add_object(Stream::new(Dictionary::new(), contenu));
        let page_dict = document
            .get_dictionary_mut(page)
            .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?;
        page_dict.set("Contents", flux);
        page_dict.set("StructParents", numero as i64);
        if a_des_annotations {
            page_dict.set("Tabs", "S");
        }
        let elements: Vec<Object> = mcids
            .iter()
            .map(|&element| Object::Reference(structure.noeuds[element].id))
            .collect();
        structure
            .parents
            .push((numero as i64, Object::Array(elements)));
    }

    // L'arbre des balises : chaque élément, puis la racine.
    let racine = document.new_object_id();
    let ids: Vec<ObjectId> = structure.noeuds.iter().map(|noeud| noeud.id).collect();
    for noeud in structure.noeuds {
        let mut element = dictionary! {
            "Type" => "StructElem",
            "S" => Object::Name(noeud.sorte.into_bytes()),
            "P" => noeud.parent.map_or(racine, |parent| ids[parent]),
            "K" => noeud.enfants,
        };
        if let Some(page) = noeud.page {
            element.set("Pg", page);
        }
        if let Some(alt) = noeud.alt {
            element.set("Alt", lopdf::text_string(&alt));
        }
        if let Some(attributs) = noeud.attributs {
            element.set("A", attributs);
        }
        document
            .objects
            .insert(noeud.id, Object::Dictionary(element));
    }
    structure.parents.sort_by_key(|(cle, _)| *cle);
    let nombres: Vec<Object> = structure
        .parents
        .into_iter()
        .flat_map(|(cle, valeur)| [Object::Integer(cle), valeur])
        .collect();
    let arbre_parents = document.add_object(dictionary! { "Nums" => nombres });
    document.objects.insert(
        racine,
        Object::Dictionary(dictionary! {
            "Type" => "StructTreeRoot",
            "K" => vec![Object::Reference(ids[racine_document])],
            "ParentTree" => arbre_parents,
            "ParentTreeNextKey" => cle_suivante,
        }),
    );
    let catalogue = document
        .catalog_mut()
        .map_err(|_| Erreur::simple("Le catalogue du PDF est introuvable."))?;
    catalogue.set("StructTreeRoot", racine);
    catalogue.set("MarkInfo", dictionary! { "Marked" => true });
    Ok(())
}

/// Les figures d'un PDF déjà balisé reçoivent leurs descriptions ; ses liens et ses champs sans
/// description, la leur ; ses pages qui ont des annotations, l'ordre de tabulation des balises.
fn completer(
    document: &mut Document,
    descriptions: &HashMap<&str, &Description>,
    bilan: &mut Bilan,
) {
    for (rang, figure) in figures(document).into_iter().enumerate() {
        let texte = descriptions
            .get(format!("f{rang}").as_str())
            .map(|d| d.texte.trim().to_string())
            .filter(|texte| !texte.is_empty());
        match texte {
            Some(texte) => {
                if let Ok(element) = document.get_dictionary_mut(figure.id) {
                    element.set("Alt", lopdf::text_string(&texte));
                }
                bilan.images_decrites += 1;
            }
            None if figure.alt.is_none() => bilan.images_sans_description += 1,
            None => {}
        }
    }
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for page in pages {
        let annotations = annotations_lues(document, page);
        if annotations.is_empty() {
            continue;
        }
        for annotation in annotations {
            let mut maj = Dictionary::new();
            match annotation.sorte.as_slice() {
                b"Link" => {
                    bilan.liens += 1;
                    if annotation.contenu.is_none() {
                        maj.set(
                            "Contents",
                            lopdf::text_string(annotation.adresse.as_deref().unwrap_or("Lien")),
                        );
                    }
                }
                b"Widget" => {
                    bilan.champs += 1;
                    if let Some((nom_champ, false, champ_id)) = &annotation.champ {
                        let mots = nom_en_mots(nom_champ);
                        if !mots.is_empty()
                            && let Ok(champ) = document.get_dictionary_mut(*champ_id)
                        {
                            champ.set("TU", lopdf::text_string(&mots));
                        }
                    }
                }
                _ => bilan.commentaires += 1,
            }
            if let Ok(dict) = document.get_dictionary_mut(annotation.id) {
                for (cle, valeur) in maj.into_iter() {
                    dict.set(cle, valeur);
                }
            }
        }
        if let Ok(page) = document.get_dictionary_mut(page) {
            page.set("Tabs", "S");
        }
    }
}

/// Le schéma de l'identifiant PDF/UA décrit pour un PDF/A, qui n'accepte dans ses métadonnées
/// que les schémas prédéfinis ou décrits.
const EXTENSION_PDFUA: &str = concat!(
    "<rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"http://www.aiim.org/pdfa/ns/extension/\" ",
    "xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">",
    "<pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">",
    "<pdfaSchema:schema>PDF/UA Universal Accessibility Schema</pdfaSchema:schema>",
    "<pdfaSchema:namespaceURI>http://www.aiim.org/pdfua/ns/id/</pdfaSchema:namespaceURI>",
    "<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>",
    "<pdfaSchema:property><rdf:Seq><rdf:li rdf:parseType=\"Resource\">",
    "<pdfaProperty:name>part</pdfaProperty:name>",
    "<pdfaProperty:valueType>Integer</pdfaProperty:valueType>",
    "<pdfaProperty:category>internal</pdfaProperty:category>",
    "<pdfaProperty:description>Indicates, which part of ISO 14289 standard is followed</pdfaProperty:description>",
    "</rdf:li></rdf:Seq></pdfaSchema:property></rdf:li></rdf:Bag></pdfaExtension:schemas></rdf:Description>"
);

/// Les métadonnées XMP qui déclarent le PDF conforme à PDF/UA-1 ; rien quand elles ne peuvent pas
/// l'être sans risque (un PDF/A qui décrit déjà d'autres schémas).
fn xmp_pdfua(xmp: &str) -> Option<String> {
    if xmp.contains("pdfuaid:part") {
        return Some(xmp.to_string());
    }
    let pdfa = xmp.contains("pdfaid:part");
    if !xmp.contains("</rdf:RDF>") || (pdfa && xmp.contains("pdfaExtension:schemas")) {
        return None;
    }
    let mut ajout = String::from(
        "<rdf:Description rdf:about=\"\" xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\"><pdfuaid:part>1</pdfuaid:part></rdf:Description>",
    );
    if pdfa {
        ajout.push_str(EXTENSION_PDFUA);
    }
    Some(xmp.replacen("</rdf:RDF>", &format!("{ajout}</rdf:RDF>"), 1))
}

/// Déclare le PDF conforme à PDF/UA-1 dans ses métadonnées : fait ou non.
fn declarer_pdfua(document: &mut Document) -> bool {
    let Some(id) = document
        .catalog()
        .ok()
        .and_then(|catalogue| catalogue.get(b"Metadata").ok())
        .and_then(|objet| objet.as_reference().ok())
    else {
        return false;
    };
    let Some(xmp) = document
        .get_object(id)
        .ok()
        .and_then(|objet| objet.as_stream().ok())
        .map(|flux| {
            String::from_utf8_lossy(
                &flux
                    .decompressed_content()
                    .unwrap_or_else(|_| flux.content.clone()),
            )
            .into_owned()
        })
    else {
        return false;
    };
    let Some(nouveau) = xmp_pdfua(&xmp) else {
        return false;
    };
    document.objects.insert(
        id,
        Object::Stream(Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            nouveau.into_bytes(),
        )),
    );
    true
}

/// Le type d'un fichier de vidéo ou de son, d'après son nom.
fn type_de_media(nom_fichier: &str) -> Option<&'static str> {
    let extension = nom_fichier.rsplit_once('.')?.1.to_ascii_lowercase();
    Some(match extension.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        _ => return None,
    })
}

/// Chaque vidéo, chaque son sans description (Alt) reçoit celle de son annotation, sinon le nom
/// de son fichier ; son type (CT) aussi, d'après ce nom : combien en ont reçu une.
fn decrire_medias(document: &mut Document) -> usize {
    fn completer(
        objet: &mut Object,
        description: Option<&str>,
        faits: &mut usize,
        profondeur: usize,
    ) {
        if profondeur > 32 {
            return;
        }
        match objet {
            Object::Dictionary(dict) => {
                let est = |dict: &Dictionary, cle: &[u8], valeur: &[u8]| {
                    dict.get(cle).and_then(Object::as_name).ok() == Some(valeur)
                };
                // Une annotation de vidéo : son texte décrit ce qu'elle montre.
                let contenu = dict
                    .get(b"Contents")
                    .ok()
                    .and_then(|c| lopdf::decode_text_string(c).ok())
                    .map(|c| c.trim().to_string())
                    .filter(|c| !c.is_empty());
                let description = contenu.as_deref().or(description).map(str::to_string);
                if est(dict, b"Type", b"MediaClip") && est(dict, b"S", b"MCD") {
                    let fichier = dict
                        .get(b"D")
                        .ok()
                        .and_then(|d| d.as_dict().ok())
                        .and_then(|d| d.get(b"UF").or_else(|_| d.get(b"F")).ok())
                        .and_then(|f| lopdf::decode_text_string(f).ok());
                    if !dict.has(b"CT")
                        && let Some(sorte) = fichier.as_deref().and_then(type_de_media)
                    {
                        dict.set("CT", Object::string_literal(sorte));
                    }
                    let decrit = dict
                        .get(b"Alt")
                        .and_then(Object::as_array)
                        .is_ok_and(|alt| !alt.is_empty());
                    if !decrit {
                        let son = dict
                            .get(b"CT")
                            .ok()
                            .and_then(|c| c.as_str().ok())
                            .is_some_and(|c| c.starts_with(b"audio"));
                        let texte = description
                            .clone()
                            .or_else(|| fichier.clone())
                            .unwrap_or_else(|| (if son { "Son" } else { "Vidéo" }).to_string());
                        dict.set(
                            "Alt",
                            vec![Object::string_literal(""), lopdf::text_string(&texte)],
                        );
                        *faits += 1;
                    }
                }
                for (_, valeur) in dict.iter_mut() {
                    completer(valeur, description.as_deref(), faits, profondeur + 1);
                }
            }
            Object::Array(elements) => {
                for element in elements {
                    completer(element, description, faits, profondeur + 1);
                }
            }
            _ => {}
        }
    }
    let mut faits = 0;
    let ids: Vec<ObjectId> = document.objects.keys().copied().collect();
    for id in ids {
        if let Some(objet) = document.objects.get_mut(&id)
            && matches!(objet, Object::Dictionary(_))
        {
            completer(objet, None, &mut faits, 0);
        }
    }
    faits
}

/// Les polices écrites directement dans les ressources (celles qu'ajoutent les numéros et le
/// filigrane, ou la reconnaissance du texte) deviennent des objets à part : l'incorporation des
/// polices standard ne prend que celles-là.
fn polices_en_objets(document: &mut Document) {
    let ids: Vec<ObjectId> = document.objects.keys().copied().collect();
    // Les listes de polices rangées à part, désignées par des ressources.
    let mut listes: HashSet<ObjectId> = HashSet::new();
    for id in &ids {
        let dict = match document.objects.get(id) {
            Some(Object::Dictionary(dict)) => dict,
            Some(Object::Stream(flux)) => &flux.dict,
            _ => continue,
        };
        let ressources = match dict.get(b"Resources") {
            Ok(Object::Dictionary(ressources)) => Some(ressources),
            _ => None,
        };
        for polices in [
            ressources.and_then(|r| r.get(b"Font").ok()),
            dict.get(b"Font").ok(),
        ]
        .into_iter()
        .flatten()
        {
            if let Object::Reference(liste) = polices {
                listes.insert(*liste);
            }
        }
    }
    for id in ids {
        // Les chemins (dans l'objet) des polices écrites directement, et ces polices.
        let mut a_ranger: Vec<(Vec<Vec<u8>>, Dictionary)> = Vec::new();
        {
            let dict = match document.objects.get(&id) {
                Some(Object::Dictionary(dict)) => dict,
                Some(Object::Stream(flux)) => &flux.dict,
                _ => continue,
            };
            let mut relever = |prefixe: Vec<Vec<u8>>, polices: &Dictionary| {
                for (nom_police, police) in polices.iter() {
                    if let Object::Dictionary(police) = police
                        && police.get(b"Type").and_then(Object::as_name).ok() == Some(b"Font")
                    {
                        let mut chemin = prefixe.clone();
                        chemin.push(nom_police.clone());
                        a_ranger.push((chemin, police.clone()));
                    }
                }
            };
            if let Ok(Object::Dictionary(ressources)) = dict.get(b"Resources")
                && let Ok(Object::Dictionary(polices)) = ressources.get(b"Font")
            {
                relever(vec![b"Resources".to_vec(), b"Font".to_vec()], polices);
            }
            if let Ok(Object::Dictionary(polices)) = dict.get(b"Font") {
                relever(vec![b"Font".to_vec()], polices);
            }
            if listes.contains(&id) {
                relever(Vec::new(), dict);
            }
        }
        for (chemin, police) in a_ranger {
            let nouvelle = document.add_object(police);
            let dict = match document.objects.get_mut(&id) {
                Some(Object::Dictionary(dict)) => dict,
                Some(Object::Stream(flux)) => &mut flux.dict,
                _ => continue,
            };
            ranger(dict, &chemin, nouvelle);
        }
    }
}

/// Met la référence `nouvelle` au bout du chemin, dans le dictionnaire.
fn ranger(dict: &mut Dictionary, chemin: &[Vec<u8>], nouvelle: ObjectId) {
    match chemin {
        [dernier] => dict.set(dernier.clone(), Object::Reference(nouvelle)),
        [premier, reste @ ..] => {
            if let Ok(Object::Dictionary(suivant)) = dict.get_mut(premier) {
                ranger(suivant, reste, nouvelle);
            }
        }
        [] => {}
    }
}

/// Le PDF rendu accessible, et ce qui a été fait.
pub fn rendre_accessible(
    octets: Arc<Vec<u8>>,
    nom_fichier: &str,
    options: &OptionsAccessibilite,
) -> Result<(Vec<u8>, Bilan), Erreur> {
    let langue = options.langue.trim();
    if !langue_valable(langue) {
        return Err(Erreur::simple(format!(
            "« {langue} » n'est pas une langue : écrivez par exemple fr-FR ou en-US."
        )));
    }
    let titre = options.titre.trim();
    if titre.is_empty() {
        return Err(Erreur::simple("Donnez un titre au document."));
    }
    let mut document = pdf::charger(&octets, nom_fichier)?;
    if signatures::a_des_signatures(&document, &octets) {
        return Err(Erreur::simple(
            "Ce PDF est signé numériquement : le rendre accessible le réécrirait, et sa signature ne vaudrait plus. Faites-le avant de le signer.",
        ));
    }
    if document.encryption_state.is_some() {
        return Err(Erreur::simple(
            "Ce PDF a des restrictions (impression, copie…) : retirez-les d'abord avec l'outil Mot de passe.",
        ));
    }
    let descriptions: HashMap<&str, &Description> = options
        .images
        .iter()
        .map(|description| (description.id.as_str(), description))
        .collect();
    let mut bilan = Bilan::default();
    let deja_balise = document
        .catalog()
        .is_ok_and(|catalogue| catalogue.has(b"StructTreeRoot"));
    if deja_balise {
        completer(&mut document, &descriptions, &mut bilan);
    } else {
        baliser(
            &mut document,
            &octets,
            nom_fichier,
            &descriptions,
            &mut bilan,
        )?;
        bilan.balise = true;
    }
    proprietes(&mut document, titre, langue)?;
    bilan.medias = decrire_medias(&mut document);
    polices_en_objets(&mut document);
    bilan.polices_incorporees = pdfa::incorporer_polices_standard(&mut document);
    let ecrit = pdf::ecrire(document)?;
    // Rien à corriger d'après la vérification : il se déclare conforme à PDF/UA-1 (l'ordre de
    // lecture et le contraste restent à vérifier soi-même).
    let verification = crate::accessibilite::verifier(Arc::new(ecrit.clone()), nom_fichier)?;
    if verification
        .regles
        .iter()
        .all(|regle| regle.etat != crate::accessibilite::Etat::Echec)
    {
        let mut document = pdf::charger(&ecrit, nom_fichier)?;
        if declarer_pdfua(&mut document) {
            bilan.pdfua = true;
            return Ok((pdf::ecrire(document)?, bilan));
        }
    }
    Ok((ecrit, bilan))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::accessibilite::{Etat as EtatRegle, Verification, verifier};

    /// Un rapport de trois pages sans balises, comme en écrivent bien des logiciels : un en-tête
    /// répété, un titre, un paragraphe de trois lignes, une liste, un tableau, une image, un filet,
    /// un lien vers un site, un pied de page « Page 1 sur 3 » ; puis un chapitre par page.
    pub(crate) fn pdf_a_baliser() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let normale = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let grasse = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Bold",
            "Encoding" => "WinAnsiEncoding",
        });
        let image = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![0, 255, 255, 0],
        ));
        let texte = |police: &str, taille: i64, x: i64, y: i64, mots: &str| {
            format!("BT /{police} {taille} Tf {x} {y} Td ({mots}) Tj ET\n")
        };
        let mut kids = Vec::new();
        for numero in 1..=3 {
            let mut contenu = texte("F1", 9, 72, 810, "Eau seche - Rapport annuel");
            if numero == 1 {
                contenu += &texte("F2", 20, 72, 760, "Rapport d'activite");
                contenu += concat!(
                    "BT /F1 11 Tf 72 730 Td 14 TL ",
                    "(Cette annee, l'equipe a livre plus de commandes que jamais, dans les delais) Tj T* ",
                    "(annonces, avec une clientele plus nombreuse et des produits mieux connus de) Tj T* ",
                    "(tous, grace au nouveau site.) Tj ET\n"
                );
                contenu += &texte("F1", 11, 72, 670, "- Premier point de la liste");
                contenu += &texte("F1", 11, 72, 655, "- Second point de la liste");
                for (rang, ligne) in [
                    ["Mois", "Commandes", "Livraisons"],
                    ["Octobre", "128", "121"],
                    ["Novembre", "140", "139"],
                ]
                .iter()
                .enumerate()
                {
                    for (colonne, mot) in ligne.iter().enumerate() {
                        let (x, y) = (72 + 150 * colonne as i64, 620 - 16 * rang as i64);
                        contenu += &texte("F1", 11, x, y, mot);
                    }
                }
                contenu += "q 120 0 0 60 72 470 cm /Im1 Do Q\n";
                contenu += "0.8 g 72 455 450 1 re f\n";
                contenu += &texte("F1", 11, 72, 430, "Voir le site de la societe");
            } else {
                contenu += &texte("F2", 16, 72, 760, &format!("Chapitre {numero}"));
                contenu += &texte("F1", 11, 72, 730, "Un paragraphe du chapitre, court.");
            }
            contenu += &texte("F1", 9, 260, 30, &format!("Page {numero} sur 3"));
            let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
            let page = document.add_object(dictionary! {
                "Type" => "Page", "Parent" => pages_id, "Contents" => flux,
            });
            if numero == 1 {
                let lien = document.add_object(dictionary! {
                    "Type" => "Annot", "Subtype" => "Link",
                    "Rect" => vec![70.into(), 425.into(), 230.into(), 442.into()],
                    "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://exemple.com") },
                    "Border" => vec![0.into(), 0.into(), 0.into()],
                });
                document
                    .get_dictionary_mut(page)
                    .unwrap()
                    .set("Annots", vec![Object::Reference(lien)]);
            }
            kids.push(Object::Reference(page));
        }
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => 3,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F1" => normale, "F2" => grasse },
                    "XObject" => dictionary! { "Im1" => image },
                },
            }),
        );
        let catalogue =
            document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// Une lettre d'information en deux colonnes, sans balises : un titre sur toute la largeur,
    /// chaque colonne avec son intertitre (à la même hauteur) et ses paragraphes, une image entre
    /// les deux paragraphes de la colonne de droite, un pied de page centré.
    pub(crate) fn pdf_en_deux_colonnes() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let normale = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let grasse = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Bold",
            "Encoding" => "WinAnsiEncoding",
        });
        let image = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![0, 255, 255, 0],
        ));
        let paragraphe = |x: i64, y: i64, lignes: &[&str]| {
            let mut texte = format!("BT /F1 10 Tf {x} {y} Td 12 TL ");
            for ligne in lignes {
                texte += &format!("({ligne}) Tj T* ");
            }
            texte + "ET\n"
        };
        let mut contenu =
            String::from("BT /F2 20 Tf 56 780 Td (La lettre de la maison, decembre 2026) Tj ET\n");
        contenu += "BT /F2 12 Tf 56 740 Td (Les nouvelles du mois) Tj ET\n";
        contenu += &paragraphe(
            56,
            720,
            &[
                "Ce mois-ci, l'equipe a accueilli trois",
                "nouveaux collegues au service des ventes",
                "et un apprenti a l'atelier de montage du",
                "quartier nord.",
            ],
        );
        contenu += &paragraphe(
            56,
            662,
            &[
                "Le nouveau site de commande en ligne est",
                "ouvert depuis lundi : les clients peuvent",
                "consulter leurs livraisons.",
            ],
        );
        contenu += "BT /F2 12 Tf 316 740 Td (Les rendez-vous) Tj ET\n";
        contenu += &paragraphe(
            316,
            720,
            &[
                "La reunion de rentree aura lieu ce jeudi",
                "matin dans la grande salle du premier",
                "etage du batiment principal.",
            ],
        );
        contenu += "q 120 0 0 40 316 630 cm /Im1 Do Q\n";
        contenu += &paragraphe(
            316,
            610,
            &[
                "Le repas de fin d'annee est prevu le jeudi",
                "dix-huit decembre au restaurant de la rue",
                "des Manguiers.",
            ],
        );
        contenu += "BT /F1 9 Tf 270 30 Td (Page 1 sur 1) Tj ET\n";
        let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => flux,
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F1" => normale, "F2" => grasse },
                    "XObject" => dictionary! { "Im1" => image },
                },
            }),
        );
        let catalogue =
            document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// Deux listes sans balises : l'une à puces dessinées (de petits carrés, comme les disques que
    /// dessine Chrome), son deuxième élément sur deux lignes ; l'autre comme les écrit Word, la
    /// puce seule avant une tabulation, son premier élément sur deux lignes. Un paragraphe entre
    /// elles, un autre après.
    pub(crate) fn pdf_avec_listes() -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let pages_id = document.new_object_id();
        let normale = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let texte =
            |x: i64, y: i64, mots: &str| format!("BT /F1 11 Tf {x} {y} Td ({mots}) Tj ET\n");
        let mut contenu = String::new();
        for (y, mots, puce) in [
            (730, "Lundi : accueil par le service du personnel.", true),
            (712, "Mardi : visite des locaux, des ateliers et des", true),
            (698, "bureaux du premier etage.", false),
            (680, "Jeudi : point d'etape avec la responsable.", true),
        ] {
            if puce {
                contenu += &format!("q 0 g 80 {} 3.6 3.6 re f Q\n", y + 2);
            }
            contenu += &texte(92, y, mots);
        }
        contenu += &texte(72, 656, "Pour le badge et le repas :");
        // \225 : la puce de WinAnsi (•).
        contenu += &texte(72, 634, "\\225");
        contenu += &texte(
            96,
            634,
            "Le badge se retire a l'accueil, au rez-de-chaussee,",
        );
        contenu += &texte(96, 620, "avec une piece d'identite.");
        contenu += &texte(72, 602, "\\225");
        contenu += &texte(96, 602, "Le repas de midi est offert le premier jour.");
        contenu += &texte(72, 570, "Bonne arrivee parmi nous !");
        let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "Contents" => flux,
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => normale } },
            }),
        );
        let catalogue =
            document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    fn options(images: Vec<Description>) -> OptionsAccessibilite {
        OptionsAccessibilite {
            titre: "Rapport d'activité".into(),
            langue: "fr-FR".into(),
            images,
        }
    }

    fn decrite(id: &str, texte: &str) -> Description {
        Description {
            id: id.into(),
            texte: texte.into(),
            decorative: false,
        }
    }

    fn rendre(octets: Vec<u8>, options: &OptionsAccessibilite) -> (Vec<u8>, Bilan, Verification) {
        let (ecrit, bilan) = rendre_accessible(Arc::new(octets), "rapport.pdf", options).unwrap();
        let verification = verifier(Arc::new(ecrit.clone()), "accessible.pdf").unwrap();
        (ecrit, bilan, verification)
    }

    fn echecs(verification: &Verification) -> Vec<&'static str> {
        verification
            .regles
            .iter()
            .filter(|regle| regle.etat == EtatRegle::Echec)
            .map(|regle| regle.cle)
            .collect()
    }

    fn etat(verification: &Verification, cle: &str) -> EtatRegle {
        verification.regle(cle).unwrap().etat
    }

    /// Les types des balises d'un PDF, dans l'ordre de l'arbre.
    fn types(octets: &[u8]) -> Vec<String> {
        let document = pdf::charger(octets, "lu.pdf").unwrap();
        let mut trouves = Vec::new();
        let racine = document
            .catalog()
            .unwrap()
            .get(b"StructTreeRoot")
            .unwrap()
            .as_reference()
            .unwrap();
        let mut pile = vec![racine];
        while let Some(id) = pile.pop() {
            let element = document.get_dictionary(id).unwrap();
            if let Ok(sorte) = element.get(b"S").and_then(Object::as_name) {
                trouves.push(String::from_utf8_lossy(sorte).into_owned());
            }
            if let Ok(k) = element.get(b"K") {
                let enfants: Vec<ObjectId> = liste(&document, k)
                    .into_iter()
                    .filter_map(|o| o.as_reference().ok())
                    .collect();
                pile.extend(enfants.into_iter().rev());
            }
        }
        trouves
    }

    /// L'ordre de lecture d'un PDF balisé : chaque balise qui a du contenu, dans l'ordre de
    /// l'arbre, avec le texte de ses contenus balisés (les chaînes de ses Tj et TJ, telles
    /// qu'écrites).
    pub(crate) fn ordre_de_lecture(octets: &[u8]) -> Vec<(String, String)> {
        let document = pdf::charger(octets, "lu.pdf").unwrap();
        // Le texte de chaque contenu balisé : (page, MCID) → texte.
        let mut textes: HashMap<(ObjectId, i64), String> = HashMap::new();
        for page in document.get_pages().into_values() {
            let Ok(contenu) = document.get_and_decode_page_content(page) else {
                continue;
            };
            let mut pile: Vec<Option<i64>> = Vec::new();
            for operation in contenu.operations {
                match operation.operator.as_str() {
                    "BDC" => pile.push(
                        operation
                            .operands
                            .get(1)
                            .and_then(|o| o.as_dict().ok())
                            .and_then(|d| d.get(b"MCID").ok())
                            .and_then(|o| o.as_i64().ok()),
                    ),
                    "BMC" => pile.push(None),
                    "EMC" => {
                        pile.pop();
                    }
                    "Tj" | "TJ" | "'" | "\"" => {
                        let Some(Some(mcid)) = pile.iter().rev().find(|m| m.is_some()) else {
                            continue;
                        };
                        let mut texte = String::new();
                        for operande in &operation.operands {
                            let chaines: Vec<&Object> = match operande {
                                Object::Array(elements) => elements.iter().collect(),
                                autre => vec![autre],
                            };
                            for chaine in chaines {
                                if let Object::String(octets, _) = chaine {
                                    texte.push_str(&String::from_utf8_lossy(octets));
                                }
                            }
                        }
                        let entree = textes.entry((page, *mcid)).or_default();
                        if !entree.is_empty() {
                            entree.push(' ');
                        }
                        entree.push_str(&texte);
                    }
                    _ => {}
                }
            }
        }
        let racine = document
            .catalog()
            .unwrap()
            .get(b"StructTreeRoot")
            .unwrap()
            .as_reference()
            .unwrap();
        let mut ordre = Vec::new();
        let mut pile = vec![racine];
        while let Some(id) = pile.pop() {
            let element = document.get_dictionary(id).unwrap();
            let sorte = element
                .get(b"S")
                .and_then(Object::as_name)
                .map(|s| String::from_utf8_lossy(s).into_owned())
                .unwrap_or_default();
            let page = element.get(b"Pg").and_then(Object::as_reference).ok();
            let mut morceaux = Vec::new();
            let mut enfants = Vec::new();
            let mut balise_du_contenu = false;
            if let Ok(k) = element.get(b"K") {
                for enfant in liste(&document, k) {
                    match enfant {
                        Object::Integer(mcid) => {
                            balise_du_contenu = true;
                            if let Some(texte) = page.and_then(|p| textes.get(&(p, *mcid))) {
                                morceaux.push(texte.clone());
                            }
                        }
                        Object::Reference(r) => {
                            let dict = document.get_dictionary(*r).ok();
                            let mcr = dict.filter(|d| {
                                d.get(b"Type").and_then(Object::as_name).ok() == Some(b"MCR")
                            });
                            match mcr {
                                Some(d) => {
                                    balise_du_contenu = true;
                                    let p =
                                        d.get(b"Pg").and_then(Object::as_reference).ok().or(page);
                                    let mcid = d.get(b"MCID").and_then(Object::as_i64).ok();
                                    if let (Some(p), Some(mcid)) = (p, mcid)
                                        && let Some(texte) = textes.get(&(p, mcid))
                                    {
                                        morceaux.push(texte.clone());
                                    }
                                }
                                None => enfants.push(*r),
                            }
                        }
                        Object::Dictionary(d) => {
                            balise_du_contenu = true;
                            if let (Some(p), Ok(mcid)) = (
                                d.get(b"Pg").and_then(Object::as_reference).ok().or(page),
                                d.get(b"MCID").and_then(Object::as_i64),
                            ) && let Some(texte) = textes.get(&(p, mcid))
                            {
                                morceaux.push(texte.clone());
                            }
                        }
                        _ => {}
                    }
                }
            }
            if balise_du_contenu {
                ordre.push((sorte, morceaux.join(" ")));
            }
            pile.extend(enfants.into_iter().rev());
        }
        ordre
    }

    /// L'ordre de lecture de chaque PDF balisé d'un dossier, pour comparer deux versions du code :
    /// `AUTOMAT_ORDRE_CORPUS=<dossier> cargo test --lib balisage::tests::ordre_corpus -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn ordre_corpus() {
        let dossier = std::env::var("AUTOMAT_ORDRE_CORPUS").expect("AUTOMAT_ORDRE_CORPUS");
        let mut chemins: Vec<std::path::PathBuf> = std::fs::read_dir(&dossier)
            .unwrap()
            .filter_map(|entree| entree.ok().map(|entree| entree.path()))
            .filter(|chemin| {
                chemin
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        chemins.sort();
        for chemin in chemins {
            println!("{}", chemin.file_name().unwrap().to_string_lossy());
            for (sorte, texte) in ordre_de_lecture(&std::fs::read(&chemin).unwrap()) {
                let court: String = texte.chars().take(70).collect();
                println!("    {sorte} : {court}");
            }
        }
    }

    #[test]
    fn fait_des_listes_des_puces_dessinees_et_des_puces_seules_avant_une_tabulation() {
        let (ecrit, bilan, verification) = rendre(pdf_avec_listes(), &options(Vec::new()));
        assert!(
            echecs(&verification).is_empty(),
            "{:?}",
            echecs(&verification)
        );
        assert!(bilan.pdfua);
        assert_eq!(
            (bilan.listes, bilan.tableaux),
            (2, 0),
            "{:#?}",
            ordre_de_lecture(&ecrit)
        );
        assert_eq!(
            types(&ecrit),
            [
                "Document", "L", "LI", "LBody", "LI", "LBody", "LI", "LBody", "P", "L", "LI",
                "LBody", "LI", "LBody", "P"
            ]
        );
        // Chaque élément garde toutes ses lignes ; la puce écrite reste dans son texte.
        let ordre: Vec<(String, String)> = ordre_de_lecture(&ecrit)
            .into_iter()
            .map(|(sorte, texte)| {
                let mots: Vec<&str> = texte
                    .split_whitespace()
                    .filter(|mot| mot.chars().any(char::is_alphanumeric))
                    .collect();
                (sorte, format!("{} … {}", mots[0], mots[mots.len() - 1]))
            })
            .collect();
        let attendu: Vec<(String, String)> = [
            ("LBody", "Lundi … personnel."),
            ("LBody", "Mardi … etage."),
            ("LBody", "Jeudi … responsable."),
            ("P", "Pour … repas"),
            ("LBody", "Le … d'identite."),
            ("LBody", "Le … jour."),
            ("P", "Bonne … nous"),
        ]
        .into_iter()
        .map(|(sorte, texte)| (sorte.to_string(), texte.to_string()))
        .collect();
        assert_eq!(ordre, attendu);
    }

    #[test]
    fn lit_une_page_en_deux_colonnes_colonne_par_colonne() {
        let (ecrit, bilan, verification) = rendre(
            pdf_en_deux_colonnes(),
            &options(vec![decrite("p1-1", "Le plan de la grande salle")]),
        );
        assert!(
            echecs(&verification).is_empty(),
            "{:?}",
            echecs(&verification)
        );
        assert!(bilan.pdfua);
        assert_eq!(
            (
                bilan.titres,
                bilan.paragraphes,
                bilan.tableaux,
                bilan.colonnes
            ),
            (3, 4, 0, 1),
            "{:#?}",
            ordre_de_lecture(&ecrit)
        );
        // Le titre, la colonne de gauche, puis celle de droite, son image à sa place ; le pied de
        // page en décoration.
        let ordre: Vec<(String, String)> = ordre_de_lecture(&ecrit)
            .into_iter()
            .map(|(sorte, texte)| {
                let debut = texte.split_whitespace().take(3).collect::<Vec<_>>();
                (sorte, debut.join(" "))
            })
            .collect();
        let attendu: Vec<(String, String)> = [
            ("H1", "La lettre de"),
            ("H1", "Les nouvelles du"),
            ("P", "Ce mois-ci, l'equipe"),
            ("P", "Le nouveau site"),
            ("H1", "Les rendez-vous"),
            ("P", "La reunion de"),
            ("Figure", ""),
            ("P", "Le repas de"),
        ]
        .into_iter()
        .map(|(sorte, texte)| (sorte.to_string(), texte.to_string()))
        .collect();
        assert_eq!(ordre, attendu);
    }

    #[test]
    fn prepare_le_titre_la_langue_et_les_images_a_decrire() {
        let preparation = preparer(Arc::new(pdf_a_baliser()), "rapport.pdf").unwrap();
        assert!(!preparation.balise);
        assert!(!preparation.signe && !preparation.protege);
        assert_eq!(preparation.titre, "Rapport d'activite");
        assert_eq!(preparation.langue, None);
        assert_eq!(preparation.images.len(), 1);
        let image = &preparation.images[0];
        assert_eq!((image.id.as_str(), image.page), ("p1-1", 0));
        // 120 × 60 points, à 72 points du bord gauche, son haut à 842 - 530 = 312 points du haut.
        assert!((image.zone.x - 72.0 / 595.0).abs() < 0.01, "{image:?}");
        assert!((image.zone.y - 312.0 / 842.0).abs() < 0.01, "{image:?}");
        assert!(
            (image.zone.largeur - 120.0 / 595.0).abs() < 0.01,
            "{image:?}"
        );
    }

    #[test]
    fn balise_un_pdf_qui_ne_l_est_pas_et_passe_la_verification() {
        let (ecrit, bilan, verification) = rendre(
            pdf_a_baliser(),
            &options(vec![decrite("p1-1", "Le logo de la société")]),
        );
        assert_eq!(
            echecs(&verification),
            Vec::<&str>::new(),
            "{verification:#?}"
        );
        assert!(bilan.balise);
        assert_eq!(bilan.titres, 3, "{bilan:?}");
        assert_eq!((bilan.listes, bilan.tableaux), (1, 1), "{bilan:?}");
        assert_eq!((bilan.images_decrites, bilan.liens), (1, 1), "{bilan:?}");
        // Les en-têtes et les pieds de page des trois pages.
        assert_eq!(bilan.decorations, 6, "{bilan:?}");
        assert!(
            bilan
                .polices_incorporees
                .iter()
                .any(|p| p.starts_with("Helvetica")),
            "{bilan:?}"
        );
        assert!(bilan.pdfua);
        // Chaque règle qui regarde ce que le PDF a maintenant est respectée.
        for cle in [
            "balise",
            "langue",
            "titre",
            "metadonnees",
            "contenuBalise",
            "annotationsBalisees",
            "annotationsDecrites",
            "ordreTabulation",
            "figures",
            "lignes",
            "cellules",
            "entetes",
            "regularite",
            "elementsListe",
            "etiquettesListe",
            "niveauxTitres",
        ] {
            assert_eq!(etat(&verification, cle), EtatRegle::Reussi, "{cle}");
        }
        // Dans l'ordre de lecture : le titre, le paragraphe, la liste, le tableau (en-têtes, puis
        // cellules), la figure, le lien dans son paragraphe ; puis les chapitres.
        let types = types(&ecrit);
        let position = |sorte: &str| types.iter().position(|t| t == sorte).unwrap();
        assert_eq!(types[..3], ["Document", "H1", "P"], "{types:?}");
        assert!(
            position("H1") < position("L") && position("L") < position("Table"),
            "{types:?}"
        );
        assert!(
            position("Table") < position("Figure") && position("Figure") < position("Link"),
            "{types:?}"
        );
        assert_eq!(types.iter().filter(|t| *t == "TH").count(), 3, "{types:?}");
        assert_eq!(types.iter().filter(|t| *t == "TD").count(), 6, "{types:?}");
        // Le titre du document reste au premier niveau avec les chapitres (comme pour les signets).
        assert_eq!(types.iter().filter(|t| *t == "H1").count(), 3, "{types:?}");
        // Le lien est décrit par son texte ; le document a sa langue et son titre.
        let document = pdf::charger(&ecrit, "lu.pdf").unwrap();
        let lien = document
            .objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .find(|d| d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Link"))
            .unwrap();
        assert_eq!(
            texte_de(&document, lien, b"Contents").as_deref(),
            Some("Voir le site de la societe")
        );
        assert_eq!(
            titre_actuel(&document).as_deref(),
            Some("Rapport d'activité")
        );
        // Le texte se lit toujours, page par page.
        let textes = crate::texte::textes(Arc::new(ecrit), "lu.pdf").unwrap();
        assert!(textes[0].contains("Rapport d'activite"));
        assert!(textes[2].contains("Chapitre 3"));
    }

    #[test]
    fn une_image_decorative_n_est_pas_une_figure_et_une_image_non_decrite_le_reste() {
        let decorative = Description {
            id: "p1-1".into(),
            texte: String::new(),
            decorative: true,
        };
        let (ecrit, bilan, verification) = rendre(pdf_a_baliser(), &options(vec![decorative]));
        assert_eq!(echecs(&verification), Vec::<&str>::new());
        assert_eq!(etat(&verification, "figures"), EtatRegle::SansObjet);
        assert_eq!(bilan.images_decoratives, 1);
        assert!(!types(&ecrit).contains(&"Figure".to_string()));
        // Sans description : la figure est là, sans texte ; la vérification le dit.
        let (_, bilan, verification) = rendre(pdf_a_baliser(), &options(Vec::new()));
        assert_eq!(echecs(&verification), ["figures"]);
        assert_eq!(bilan.images_sans_description, 1);
        assert!(!bilan.pdfua);
    }

    #[test]
    fn complete_un_pdf_deja_balise_sans_toucher_a_ses_balises() {
        let mut balise = crate::accessibilite::tests::pdf_balise();
        let (figure, catalogue, lien) = (balise.figure, balise.catalogue, balise.lien);
        balise.dictionnaire(figure).remove(b"Alt");
        balise.dictionnaire(lien).remove(b"Contents");
        balise.dictionnaire(catalogue).remove(b"Lang");
        let octets = balise.octets();
        let avant = types(&octets);
        let preparation = preparer(Arc::new(octets.clone()), "balisé.pdf").unwrap();
        assert!(preparation.balise);
        assert_eq!(preparation.titre, "Guide d'accueil");
        assert_eq!(preparation.images.len(), 1);
        assert_eq!(
            (
                preparation.images[0].id.as_str(),
                preparation.images[0].alt.as_deref()
            ),
            ("f0", None)
        );
        let mut options = options(vec![decrite("f0", "Logo de la société")]);
        options.langue = "en-US".into();
        let (ecrit, bilan, verification) = rendre(octets, &options);
        assert_eq!(
            echecs(&verification),
            Vec::<&str>::new(),
            "{verification:#?}"
        );
        assert!(!bilan.balise);
        assert_eq!(
            (bilan.images_decrites, bilan.liens, bilan.champs),
            (1, 1, 1)
        );
        assert_eq!(types(&ecrit), avant);
        let document = pdf::charger(&ecrit, "lu.pdf").unwrap();
        let catalogue = document.catalog().unwrap();
        assert_eq!(
            texte_de(&document, catalogue, b"Lang").as_deref(),
            Some("en-US")
        );
        let relue = preparer(Arc::new(ecrit), "relu.pdf").unwrap();
        assert_eq!(relue.images[0].alt.as_deref(), Some("Logo de la société"));
    }

    #[test]
    fn refuse_un_pdf_signe_une_langue_mal_ecrite_ou_un_titre_vide() {
        let erreur = |octets: Vec<u8>, options: &OptionsAccessibilite| {
            rendre_accessible(Arc::new(octets), "x.pdf", options)
                .unwrap_err()
                .message
        };
        let mut mauvaise_langue = options(Vec::new());
        mauvaise_langue.langue = "français".into();
        assert!(erreur(pdf_a_baliser(), &mauvaise_langue).contains("n'est pas une langue"));
        let mut sans_titre = options(Vec::new());
        sans_titre.titre = "  ".into();
        assert!(erreur(pdf_a_baliser(), &sans_titre).contains("titre"));
        // Un PDF horodaté (une signature) : il ne serait plus valable.
        let racine = crate::essais::Identite::autorite(
            crate::essais::CleEssai::p256("racine balisage"),
            "Racine d'essai",
        );
        let autorite = crate::essais::Identite::emise_par(
            &racine,
            crate::essais::CleEssai::p256("horodatage balisage"),
            "Horodatage d'essai",
            None,
            12,
        );
        let horodater = |morceaux: &[&[u8]]| {
            Ok(crate::essais::jeton_horodatage(
                &autorite,
                morceaux,
                1_796_000_000,
            ))
        };
        let signe =
            crate::signer::horodater_document(&pdf_a_baliser(), "x.pdf", &horodater).unwrap();
        assert!(preparer(Arc::new(signe.clone()), "x.pdf").unwrap().signe);
        assert!(erreur(signe, &options(Vec::new())).contains("signé"));
    }

    #[test]
    fn un_pdf_a_rendu_accessible_le_reste_et_le_dit_dans_ses_metadonnees() {
        let (archive, _) = crate::pdfa::convertir(
            Arc::new(pdf_a_baliser()),
            "rapport.pdf",
            crate::pdfa::OptionsPdfa::default(),
        )
        .unwrap();
        let (ecrit, bilan, verification) = rendre(
            archive,
            &options(vec![decrite("p1-1", "Le logo de la société")]),
        );
        assert_eq!(echecs(&verification), Vec::<&str>::new());
        assert!(bilan.pdfua);
        let document = pdf::charger(&ecrit, "lu.pdf").unwrap();
        assert_eq!(
            crate::pdfa::declaration(&document).as_deref(),
            Some("PDF/A-2b")
        );
        let xmp = String::from_utf8_lossy(
            &document
                .get_object(
                    document
                        .catalog()
                        .unwrap()
                        .get(b"Metadata")
                        .unwrap()
                        .as_reference()
                        .unwrap(),
                )
                .unwrap()
                .as_stream()
                .unwrap()
                .decompressed_content()
                .unwrap_or_default(),
        )
        .into_owned();
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"), "{xmp}");
        assert!(xmp.contains("<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>"));
        assert_eq!(titre_xmp(&xmp).as_deref(), Some("Rapport d'activité"));
        // Une seconde fois : déclaré une seule fois.
        assert_eq!(xmp_pdfua(&xmp).as_deref(), Some(xmp.as_str()));
    }

    #[test]
    fn incorpore_aussi_la_police_des_numeros_d_automat_pdf() {
        use crate::marques::{OptionsEnTete, OptionsMarques, Position, ZoneTexte};
        let mut document = pdf::charger(&pdf_a_baliser(), "rapport.pdf").unwrap();
        let options_marques = OptionsMarques {
            en_tete: Some(OptionsEnTete {
                zones: vec![ZoneTexte {
                    position: Position::HautDroite,
                    texte: "{{Fichier}}".into(),
                }],
                taille: 9.0,
                premier: 1,
                marge_mm: 8.0,
                date: "02/12/2026".into(),
                bates: None,
            }),
            tampon: None,
            pages: Vec::new(),
        };
        crate::marques::marquer(&mut document, &options_marques, "Rapport", None).unwrap();
        let numerote = pdf::ecrire(document).unwrap();
        let avant = verifier(Arc::new(numerote.clone()), "numéroté.pdf").unwrap();
        assert!(
            avant
                .regle("polices")
                .unwrap()
                .exemples
                .iter()
                .any(|p| p.starts_with("Helvetica"))
        );
        let (_, bilan, verification) = rendre(
            numerote,
            &options(vec![decrite("p1-1", "Le logo de la société")]),
        );
        assert_eq!(
            echecs(&verification),
            Vec::<&str>::new(),
            "{verification:#?}"
        );
        assert!(bilan.pdfua);
        // Le nom du fichier, en haut à droite de chaque page, sur la ligne de l'en-tête : avec lui,
        // une décoration par page, comme le pied de page.
        assert_eq!(bilan.decorations, 6, "{bilan:?}");
    }

    /// Un scan dont le texte a été reconnu (Vision, pour de vrai) : son image est le fond de la
    /// page, une décoration ; son texte est balisé.
    #[cfg(target_os = "macos")]
    #[test]
    fn un_scan_reconnu_garde_son_image_en_fond_et_balise_son_texte() {
        let (reconnu, _) = crate::ocr::reconnaitre_pdf(
            Arc::new(crate::essais::scan("Attestation de travail")),
            "scan.pdf",
            &|_, _| {},
        )
        .unwrap();
        let preparation = preparer(Arc::new(reconnu.clone()), "scan.pdf").unwrap();
        assert!(preparation.images.is_empty());
        let (_, bilan, verification) = rendre(reconnu, &options(Vec::new()));
        assert_eq!(
            echecs(&verification),
            Vec::<&str>::new(),
            "{verification:#?}"
        );
        assert!(bilan.paragraphes + bilan.titres >= 1);
        assert_eq!(bilan.decorations, 1);
        assert!(bilan.pdfua);
    }

    /// Un scan reconnu, puis rendu accessible, écrits pour les valider ailleurs (veraPDF) :
    /// `AUTOMAT_SCAN_ACCESSIBLE=<fichier> cargo test --lib balisage::tests::ecrire_le_scan_accessible -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn ecrire_le_scan_accessible() {
        let chemin = std::env::var("AUTOMAT_SCAN_ACCESSIBLE").expect("AUTOMAT_SCAN_ACCESSIBLE");
        let (reconnu, _) = crate::ocr::reconnaitre_pdf(
            Arc::new(crate::essais::scan("Attestation de travail")),
            "scan.pdf",
            &|_, _| {},
        )
        .unwrap();
        std::fs::write(format!("{chemin}.reconnu.pdf"), &reconnu).unwrap();
        let (ecrit, _) =
            rendre_accessible(Arc::new(reconnu), "scan.pdf", &options(Vec::new())).unwrap();
        std::fs::write(&chemin, ecrit).unwrap();
    }

    /// Chaque PDF d'un dossier rendu accessible (chaque image décrite « Image »), écrit dans un
    /// autre, et ce qu'en dit la vérification (ignoré d'office) :
    /// `AUTOMAT_BALISAGE_CORPUS=<dossier> AUTOMAT_BALISAGE_SORTIE=<dossier> cargo test --lib balisage::tests::corpus -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn corpus() {
        let dossier = std::env::var("AUTOMAT_BALISAGE_CORPUS").expect("AUTOMAT_BALISAGE_CORPUS");
        let sortie = std::env::var("AUTOMAT_BALISAGE_SORTIE").expect("AUTOMAT_BALISAGE_SORTIE");
        std::fs::create_dir_all(&sortie).unwrap();
        let mut fichiers: Vec<_> = std::fs::read_dir(dossier)
            .unwrap()
            .filter_map(|entree| entree.ok().map(|entree| entree.path()))
            .filter(|chemin| {
                chemin
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        fichiers.sort();
        for chemin in fichiers {
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            let octets = Arc::new(std::fs::read(&chemin).unwrap());
            let debut = std::time::Instant::now();
            let preparation = match preparer(octets.clone(), &nom) {
                Ok(preparation) => preparation,
                Err(erreur) => {
                    println!("{nom} : {}", erreur.message);
                    continue;
                }
            };
            let options = OptionsAccessibilite {
                titre: preparation.titre.clone(),
                langue: "fr-FR".into(),
                images: preparation
                    .images
                    .iter()
                    .map(|image| decrite(&image.id, "Image"))
                    .collect(),
            };
            match rendre_accessible(octets, &nom, &options) {
                Ok((ecrit, bilan)) => {
                    let verification = verifier(Arc::new(ecrit.clone()), &nom).unwrap();
                    std::fs::write(format!("{sortie}/{nom}"), &ecrit).unwrap();
                    println!(
                        "{nom} ({:.1} s) : titres {}, paragraphes {}, listes {}, tableaux {}, images {}, décorations {}, liens {}, champs {}, PDF/UA {} ; échecs {:?}",
                        debut.elapsed().as_secs_f64(),
                        bilan.titres,
                        bilan.paragraphes,
                        bilan.listes,
                        bilan.tableaux,
                        bilan.images_decrites,
                        bilan.decorations,
                        bilan.liens,
                        bilan.champs,
                        bilan.pdfua,
                        echecs(&verification)
                    );
                }
                Err(erreur) => println!("{nom} : {}", erreur.message),
            }
        }
    }

    /// Le rapport rendu accessible, écrit pour le valider ailleurs (veraPDF, profil PDF/UA-1) :
    /// `AUTOMAT_PDF_ACCESSIBLE=<fichier> cargo test --lib balisage::tests::ecrire_le_rapport_accessible -- --ignored`.
    #[test]
    #[ignore]
    fn ecrire_le_rapport_accessible() {
        let chemin = std::env::var("AUTOMAT_PDF_ACCESSIBLE").expect("AUTOMAT_PDF_ACCESSIBLE");
        let (ecrit, _, _) = rendre(
            pdf_a_baliser(),
            &options(vec![decrite("p1-1", "Le logo de la société")]),
        );
        std::fs::write(&chemin, &ecrit).unwrap();
        std::fs::write(format!("{chemin}.source.pdf"), pdf_a_baliser()).unwrap();
        let (archive, _) = crate::pdfa::convertir(
            Arc::new(pdf_a_baliser()),
            "rapport.pdf",
            crate::pdfa::OptionsPdfa::default(),
        )
        .unwrap();
        let (archive_accessible, _, _) = rendre(
            archive,
            &options(vec![decrite("p1-1", "Le logo de la société")]),
        );
        std::fs::write(format!("{chemin}.pdfa.pdf"), archive_accessible).unwrap();
    }
}
