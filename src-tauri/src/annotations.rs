//! Éditeur de PDF, première étape : les annotations faites dans le lecteur, écrites dans un nouveau
//! PDF (l'original n'est jamais modifié).
//!
//! - Surlignages et notes deviennent de vraies annotations PDF (Highlight, Text), avec leur
//!   apparence : visibles partout, et modifiables dans Acrobat ou Aperçu.
//! - Texte et images s'écrivent dans le contenu de la page, comme Numéros et tampon et Signature
//!   ou cachet.
//! - Correction d'un mot ou d'un montant : ses caractères sont retirés du fichier (comme le fait
//!   Masquer des passages), puis le nouveau texte est écrit à sa place, à la même taille et dans la
//!   même couleur : dans la police d'origine quand elle a toutes ses lettres (0.10.0 ; une police
//!   incorporée en partie n'a que celles du document), sinon dans une police standard proche.
//! - Correcteur blanc : tout ce qui est sous la zone est retiré du fichier, puis recouvert de blanc.
//! - Commentaires (0.6.0) : passages soulignés ou barrés, formes (rectangle, ellipse, ligne, flèche),
//!   dessin à main levée et tampons prêts (APPROUVÉ, PAYÉ…) deviennent de vraies annotations PDF
//!   (Underline, StrikeOut, Square, Circle, Line, Ink, Stamp), avec leur apparence, dessinée dans le
//!   sens de la page affichée.
//!
//! Les positions viennent du lecteur : en points de la page affichée (rotation et recadrage
//! compris), depuis son coin en haut à gauche, comme les mots de `texte::mots`.

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_6;

use crate::caviardage::{self, Nettoyage, Rect, Retire};
use crate::erreur::Erreur;
use crate::formulaires;
use crate::geometrie::{Cadre, Matrice, boite};
use crate::images::ImagePdf;
use crate::liens;
use crate::marques::{self, Placement};
use crate::police::{self, Famille};
use crate::police_origine::{self, Ecrit, EtatTexte, PoliceOrigine};

/// Interligne du texte écrit, en tailles de police (le lecteur affiche le même).
pub const INTERLIGNE: f64 = 1.2;
/// Du haut d'une ligne à sa ligne de base, en tailles de police, avec cet interligne : la moitié de
/// l'interligne en trop, puis la hauteur des capitales et des lettres hautes d'Helvetica (0,718).
pub const LIGNE_DE_BASE: f64 = (INTERLIGNE - 0.925) / 2.0 + 0.718;
/// Côté de l'icône d'une note, en points.
const COTE_NOTE: f64 = 20.0;

/// Rectangle sur la page affichée, en points, depuis le coin en haut à gauche.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Zone {
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
}

/// Couleurs proposées : celles du surligneur, puis celles du texte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Teinte {
    Jaune,
    Vert,
    Rose,
    Bleu,
    Noir,
    Rouge,
    Marine,
}

impl Teinte {
    fn rvb(self) -> [f64; 3] {
        match self {
            Teinte::Jaune => [1.0, 0.86, 0.12],
            Teinte::Vert => [0.42, 0.88, 0.45],
            Teinte::Rose => [1.0, 0.52, 0.76],
            Teinte::Bleu => [0.45, 0.76, 1.0],
            Teinte::Noir => [0.1, 0.11, 0.13],
            Teinte::Rouge => [0.78, 0.12, 0.12],
            Teinte::Marine => [0.1, 0.24, 0.55],
        }
    }

    fn operateur(self, remplissage: bool) -> String {
        let [r, v, b] = self.rvb();
        format!(
            "{r:.3} {v:.3} {b:.3} {}",
            if remplissage { "rg" } else { "RG" }
        )
    }
}

/// Point de la page affichée, en points, depuis son coin en haut à gauche.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// Signature ou initiales dessinées à la main (0.7.0) : les traits, en fractions de leur boîte
/// (0 à 1 ; y vers le bas), et l'épaisseur du trait, en fraction de sa hauteur. La boîte a pour
/// largeur `proportion` fois sa hauteur : posée dans une zone de mêmes proportions, rien ne se déforme.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Trace {
    pub proportion: f64,
    pub traits: Vec<Vec<Point>>,
    pub epaisseur: f64,
}

/// Forme tracée sur la page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Forme {
    Rectangle,
    Ellipse,
    Ligne,
    Fleche,
}

/// Mot d'un tampon prêt à poser.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MotTampon {
    Approuve,
    Paye,
    Recu,
    Vu,
    Copie,
    Confidentiel,
    Annule,
    Urgent,
}

impl MotTampon {
    fn texte(self) -> &'static str {
        match self {
            MotTampon::Approuve => "APPROUVÉ",
            MotTampon::Paye => "PAYÉ",
            MotTampon::Recu => "REÇU",
            MotTampon::Vu => "VU",
            MotTampon::Copie => "COPIE",
            MotTampon::Confidentiel => "CONFIDENTIEL",
            MotTampon::Annule => "ANNULÉ",
            MotTampon::Urgent => "URGENT",
        }
    }

    /// Encre du tampon : vert pour approuvé ; bleu pour payé, reçu et vu ; gris pour une copie ;
    /// rouge pour le reste. Les mêmes que le lecteur (`TAMPONS`).
    fn rvb(self) -> [f64; 3] {
        match self {
            MotTampon::Approuve => [0.09, 0.48, 0.25],
            MotTampon::Paye | MotTampon::Recu | MotTampon::Vu => [0.1, 0.24, 0.55],
            MotTampon::Copie => [0.33, 0.35, 0.38],
            MotTampon::Confidentiel | MotTampon::Annule | MotTampon::Urgent => [0.78, 0.12, 0.12],
        }
    }

    /// Nom de tampon standard (/Name), pour un lecteur de PDF qui n'afficherait pas l'apparence.
    fn nom_pdf(self) -> &'static str {
        match self {
            MotTampon::Approuve => "Approved",
            MotTampon::Confidentiel => "Confidential",
            MotTampon::Annule => "NotApproved",
            _ => "Final",
        }
    }
}

/// Une annotation du lecteur ; `page` compte à partir de 0.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "sorte", rename_all = "lowercase")]
pub enum Annotation {
    /// Passages surlignés : une zone par ligne ; `extrait` : le texte surligné, gardé dans le
    /// commentaire (comme Acrobat), vide pour un cadre tracé sur une page numérisée.
    Surlignage {
        page: usize,
        teinte: Teinte,
        zones: Vec<Zone>,
        #[serde(default)]
        extrait: Option<String>,
    },
    /// Note : une icône à cet endroit, et son texte, qui s'ouvre au clic dans les lecteurs de PDF.
    Note {
        page: usize,
        x: f64,
        y: f64,
        texte: String,
    },
    /// Texte écrit sur la page ; (x, y) : le coin en haut à gauche de la première ligne.
    Texte {
        page: usize,
        x: f64,
        y: f64,
        texte: String,
        taille: f64,
        teinte: Teinte,
    },
    /// Image (signature, cachet, logo) posée dans la zone, sans être déformée.
    Image {
        page: usize,
        zone: Zone,
        chemin: String,
    },
    /// Mot ou montant corrigé. `zone` couvre l'ancien texte ; `x` et `fin` sont ses bords gauche
    /// et droit, `ligne` sa ligne de base ; `droite` : le nouveau texte garde le bord droit
    /// (montant dans une colonne). Police et couleur : celles de l'ancien texte.
    Correction {
        page: usize,
        zone: Zone,
        x: f64,
        fin: f64,
        ligne: f64,
        texte: String,
        taille: f64,
        famille: String,
        gras: bool,
        italique: bool,
        couleur: [u8; 3],
        droite: bool,
    },
    /// Correcteur blanc : ce qui est sous la zone est retiré du fichier, puis recouvert de blanc.
    Blanc { page: usize, zone: Zone },
    /// Passages soulignés : une zone par ligne, et le texte souligné.
    Soulignage {
        page: usize,
        teinte: Teinte,
        zones: Vec<Zone>,
        #[serde(default)]
        extrait: Option<String>,
    },
    /// Passages barrés : une zone par ligne, et le texte barré.
    Barre {
        page: usize,
        teinte: Teinte,
        zones: Vec<Zone>,
        #[serde(default)]
        extrait: Option<String>,
    },
    /// Forme tracée de `debut` à `fin` : deux coins opposés, ou les deux bouts d'une ligne.
    Forme {
        page: usize,
        forme: Forme,
        debut: Point,
        fin: Point,
        teinte: Teinte,
        epaisseur: f64,
    },
    /// Dessin à main levée : un trait, par les points du geste.
    Dessin {
        page: usize,
        points: Vec<Point>,
        teinte: Teinte,
        epaisseur: f64,
    },
    /// Tampon prêt (APPROUVÉ, PAYÉ…) dans la zone, avec la date si elle est donnée.
    Tampon {
        page: usize,
        zone: Zone,
        mot: MotTampon,
        #[serde(default)]
        date: Option<String>,
    },
    /// Signature ou initiales dessinées à la main (0.7.0), dans la zone : écrites dans le contenu
    /// de la page, comme une image, en traits vectoriels nets à toute taille (dans une annotation
    /// sur un PDF signé numériquement, voir `annoter`).
    Signature {
        page: usize,
        zone: Zone,
        trace: Trace,
        teinte: Teinte,
        #[serde(default)]
        initiales: bool,
    },
    /// Champ de formulaire à créer (1.0.0) : ni dessiné ni posé ici, mais ajouté au formulaire du
    /// PDF par `formulaires::creer_champs`.
    #[serde(rename = "nouveauChamp")]
    NouveauChamp(formulaires::NouveauChamp),
    /// Lien (1.5.0) : la zone mène à une page du document (en haut, ou à `y` points de son haut),
    /// ou ouvre une page web ou un e-mail. Sans bordure : la page montre déjà où cliquer.
    Lien {
        page: usize,
        zone: Zone,
        #[serde(default)]
        destination: Option<crate::navigation::Destination>,
        #[serde(default)]
        adresse: Option<String>,
    },
}

impl Annotation {
    pub fn page(&self) -> usize {
        match self {
            Annotation::Surlignage { page, .. }
            | Annotation::Note { page, .. }
            | Annotation::Texte { page, .. }
            | Annotation::Image { page, .. }
            | Annotation::Correction { page, .. }
            | Annotation::Blanc { page, .. }
            | Annotation::Soulignage { page, .. }
            | Annotation::Barre { page, .. }
            | Annotation::Forme { page, .. }
            | Annotation::Dessin { page, .. }
            | Annotation::Tampon { page, .. }
            | Annotation::Signature { page, .. }
            | Annotation::Lien { page, .. } => *page,
            Annotation::NouveauChamp(champ) => champ.page,
        }
    }
}

/// Texte d'un champ PDF (contenu d'une note) : en UTF-16 avec sa marque, pour les accents.
pub(crate) fn texte_pdf(texte: &str) -> Object {
    if texte.is_ascii() {
        return Object::String(texte.as_bytes().to_vec(), StringFormat::Literal);
    }
    let mut octets = vec![0xFE, 0xFF];
    for unite in texte.encode_utf16() {
        octets.extend_from_slice(&unite.to_be_bytes());
    }
    Object::String(octets, StringFormat::Hexadecimal)
}

fn nombres(valeurs: impl IntoIterator<Item = f64>) -> Object {
    Object::Array(
        valeurs
            .into_iter()
            .map(|v| Object::Real(v as f32))
            .collect(),
    )
}

/// Ajoute l'annotation à la liste de la page (directe ou en référence).
pub(crate) fn rattacher(
    document: &mut Document,
    page: ObjectId,
    mut annotation: Dictionary,
) -> Result<(), Erreur> {
    annotation.set("P", Object::Reference(page));
    let id = document.add_object(annotation);
    let existantes = document
        .get_dictionary(page)
        .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
        .get(b"Annots")
        .ok()
        .cloned();
    let liste = match existantes {
        Some(Object::Reference(reference)) => {
            if let Ok(Object::Array(liste)) = document.get_object_mut(reference) {
                liste.push(Object::Reference(id));
                return Ok(());
            }
            vec![Object::Reference(id)]
        }
        Some(Object::Array(mut liste)) => {
            liste.push(Object::Reference(id));
            liste
        }
        _ => vec![Object::Reference(id)],
    };
    document
        .get_dictionary_mut(page)
        .map_err(|_| Erreur::simple("Une page n'a pas pu être modifiée."))?
        .set("Annots", liste);
    Ok(())
}

/// Apparence d'une annotation : un dessin (formulaire PDF) cadré sur son rectangle.
fn apparence(
    document: &mut Document,
    rectangle: [f64; 4],
    ressources: Dictionary,
    contenu: String,
) -> Object {
    let flux = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => nombres(rectangle),
            "Resources" => ressources,
        },
        contenu.into_bytes(),
    );
    Object::Dictionary(dictionary! { "N" => Object::Reference(document.add_object(flux)) })
}

/// Passages surlignés : une annotation Highlight, un quadrilatère par zone. Son apparence les
/// colore en mode « produit » : le texte dessous reste lisible.
fn surligner(
    document: &mut Document,
    plan: &Plan,
    teinte: Teinte,
    zones: &[Zone],
    extrait: Option<&str>,
) -> Result<(), Erreur> {
    let Plan {
        page,
        vers_page,
        hauteur,
    } = *plan;
    let zones: Vec<&Zone> = zones
        .iter()
        .filter(|z| z.largeur > 0.0 && z.hauteur > 0.0)
        .collect();
    if zones.is_empty() {
        return Ok(());
    }
    let mut quadrilateres = Vec::new();
    let mut points = Vec::new();
    let mut trace = String::from("/Surligneur gs ");
    trace.push_str(&teinte.operateur(true));
    trace.push('\n');
    for zone in zones {
        // Ordre des QuadPoints : haut gauche, haut droite, bas gauche, bas droite (comme Acrobat).
        let (haut, bas) = (hauteur - zone.y, hauteur - zone.y - zone.hauteur);
        let coins = [
            vers_page.point(zone.x, haut),
            vers_page.point(zone.x + zone.largeur, haut),
            vers_page.point(zone.x, bas),
            vers_page.point(zone.x + zone.largeur, bas),
        ];
        for (x, y) in coins {
            quadrilateres.push(x);
            quadrilateres.push(y);
            points.push((x, y));
        }
        let [hg, hd, bg, bd] = coins;
        trace.push_str(&format!(
            "{:.2} {:.2} m {:.2} {:.2} l {:.2} {:.2} l {:.2} {:.2} l h f\n",
            hg.0, hg.1, hd.0, hd.1, bd.0, bd.1, bg.0, bg.1
        ));
    }
    let rectangle = boite(Matrice::IDENTITE, &points);
    let etat = dictionary! { "Type" => "ExtGState", "BM" => "Multiply", "ca" => 0.5 };
    let ressources = dictionary! { "ExtGState" => dictionary! { "Surligneur" => etat } };
    let vue = apparence(document, rectangle, ressources, trace);
    let mut annotation = dictionary! {
        "Type" => "Annot",
        "Subtype" => "Highlight",
        "Rect" => nombres(rectangle),
        "QuadPoints" => nombres(quadrilateres),
        "C" => nombres(teinte.rvb()),
        "F" => 4,
        "AP" => vue,
    };
    garder_extrait(&mut annotation, extrait);
    rattacher(document, page, annotation)
}

/// Le texte surligné, souligné ou barré, en contenu du commentaire : les lecteurs de PDF le
/// montrent dans leur liste des commentaires.
fn garder_extrait(annotation: &mut Dictionary, extrait: Option<&str>) {
    if let Some(extrait) = extrait.map(str::trim).filter(|e| !e.is_empty()) {
        annotation.set("Contents", texte_pdf(extrait));
    }
}

/// Une page où écrire une annotation : son objet, le passage de la page affichée (axe vertical vers
/// le haut) au repère de la page, et la hauteur de la page affichée.
#[derive(Clone, Copy)]
struct Plan {
    page: ObjectId,
    vers_page: Matrice,
    hauteur: f64,
}

/// Couleur RVB en opérateur de contenu, de trait ou de remplissage.
fn encre([r, v, b]: [f64; 3], remplissage: bool) -> String {
    format!(
        "{r:.3} {v:.3} {b:.3} {}",
        if remplissage { "rg" } else { "RG" }
    )
}

/// Rectangle de la page affichée (axe vertical vers le haut), dans le repère de la page.
fn cadre_page(plan: &Plan, [gauche, bas, droite, haut]: [f64; 4]) -> [f64; 4] {
    boite(
        plan.vers_page,
        &[(gauche, bas), (droite, bas), (gauche, haut), (droite, haut)],
    )
}

/// Passages soulignés ou barrés : une annotation Underline ou StrikeOut, un quadrilatère par zone,
/// et son apparence : un trait sous les mots, ou au travers, de l'épaisseur des lettres.
fn rayer(
    document: &mut Document,
    plan: &Plan,
    teinte: Teinte,
    zones: &[Zone],
    barre: bool,
    extrait: Option<&str>,
) -> Result<(), Erreur> {
    let zones: Vec<&Zone> = zones
        .iter()
        .filter(|z| z.largeur > 0.0 && z.hauteur > 0.0)
        .collect();
    if zones.is_empty() {
        return Ok(());
    }
    let mut quadrilateres = Vec::new();
    let mut points = Vec::new();
    let mut trace = format!(
        "q {} {} 0 J\n",
        plan.vers_page.operateur(),
        teinte.operateur(false)
    );
    for zone in zones {
        let (haut, bas) = (plan.hauteur - zone.y, plan.hauteur - zone.y - zone.hauteur);
        for (x, y) in [
            (zone.x, haut),
            (zone.x + zone.largeur, haut),
            (zone.x, bas),
            (zone.x + zone.largeur, bas),
        ] {
            let (px, py) = plan.vers_page.point(x, y);
            quadrilateres.extend([px, py]);
            points.push((px, py));
        }
        // Juste sous la ligne de base, ou au milieu des minuscules.
        let y = plan.hauteur - zone.y - zone.hauteur * if barre { 0.55 } else { 0.9 };
        let epaisseur = (zone.hauteur * 0.07).max(0.6);
        trace.push_str(&format!(
            "{epaisseur:.2} w {:.2} {y:.2} m {:.2} {y:.2} l S\n",
            zone.x,
            zone.x + zone.largeur
        ));
    }
    trace.push_str("Q\n");
    let rectangle = boite(Matrice::IDENTITE, &points);
    let vue = apparence(document, rectangle, Dictionary::new(), trace);
    let mut annotation = dictionary! {
        "Type" => "Annot",
        "Subtype" => if barre { "StrikeOut" } else { "Underline" },
        "Rect" => nombres(rectangle),
        "QuadPoints" => nombres(quadrilateres),
        "C" => nombres(teinte.rvb()),
        "F" => 4,
        "AP" => vue,
    };
    garder_extrait(&mut annotation, extrait);
    rattacher(document, plan.page, annotation)
}

/// Longueur des branches d'une flèche, selon l'épaisseur du trait.
fn branche(epaisseur: f64) -> f64 {
    (epaisseur * 3.0 + 6.0).min(40.0)
}

/// Ellipse inscrite dans le rectangle : quatre courbes de Bézier.
fn ellipse(gauche: f64, bas: f64, droite: f64, haut: f64) -> String {
    let (cx, cy) = ((gauche + droite) / 2.0, (bas + haut) / 2.0);
    let (rx, ry) = ((droite - gauche) / 2.0, (haut - bas) / 2.0);
    let (kx, ky) = (rx * 0.5523, ry * 0.5523);
    let mut chemin = format!("{:.2} {cy:.2} m\n", cx + rx);
    for [a, b, c, d, e, f] in [
        [cx + rx, cy + ky, cx + kx, cy + ry, cx, cy + ry],
        [cx - kx, cy + ry, cx - rx, cy + ky, cx - rx, cy],
        [cx - rx, cy - ky, cx - kx, cy - ry, cx, cy - ry],
        [cx + kx, cy - ry, cx + rx, cy - ky, cx + rx, cy],
    ] {
        chemin.push_str(&format!("{a:.2} {b:.2} {c:.2} {d:.2} {e:.2} {f:.2} c\n"));
    }
    chemin.push_str("h S\n");
    chemin
}

/// Forme tracée : une annotation Square, Circle ou Line (avec une pointe de flèche), et son
/// apparence.
fn tracer(
    document: &mut Document,
    plan: &Plan,
    forme: Forme,
    (debut, fin): (Point, Point),
    teinte: Teinte,
    epaisseur: f64,
) -> Result<(), Erreur> {
    let w = epaisseur.clamp(0.5, 20.0);
    let (x0, y0, x1, y1) = (debut.x, plan.hauteur - debut.y, fin.x, plan.hauteur - fin.y);
    if (x1 - x0).hypot(y1 - y0) < 1.0 {
        return Ok(());
    }
    let (gauche, droite, bas, haut) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
    let mut dessin = format!(
        "q {} {} {w:.2} w 1 J 1 j\n",
        plan.vers_page.operateur(),
        teinte.operateur(false)
    );
    let mut ligne = None;
    let sous_type = match forme {
        Forme::Rectangle => {
            dessin.push_str(&format!(
                "{gauche:.2} {bas:.2} {:.2} {:.2} re S\n",
                droite - gauche,
                haut - bas
            ));
            "Square"
        }
        Forme::Ellipse => {
            dessin.push_str(&ellipse(gauche, bas, droite, haut));
            "Circle"
        }
        Forme::Ligne | Forme::Fleche => {
            dessin.push_str(&format!("{x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S\n"));
            if forme == Forme::Fleche {
                // Deux branches à 30° de part et d'autre de la ligne, au bout.
                let retour = (y0 - y1).atan2(x0 - x1);
                let longueur = branche(w);
                let bout = |ecart: f64| {
                    (
                        x1 + longueur * (retour + ecart).cos(),
                        y1 + longueur * (retour + ecart).sin(),
                    )
                };
                let ((ax, ay), (bx, by)) = (bout(-FRAC_PI_6), bout(FRAC_PI_6));
                dessin.push_str(&format!(
                    "{ax:.2} {ay:.2} m {x1:.2} {y1:.2} l {bx:.2} {by:.2} l S\n"
                ));
            }
            ligne = Some((plan.vers_page.point(x0, y0), plan.vers_page.point(x1, y1)));
            "Line"
        }
    };
    dessin.push_str("Q\n");
    let marge = w + if forme == Forme::Fleche {
        branche(w)
    } else {
        0.0
    };
    let rectangle = cadre_page(
        plan,
        [gauche - marge, bas - marge, droite + marge, haut + marge],
    );
    let vue = apparence(document, rectangle, Dictionary::new(), dessin);
    let mut annotation = dictionary! {
        "Type" => "Annot",
        "Subtype" => sous_type,
        "Rect" => nombres(rectangle),
        "C" => nombres(teinte.rvb()),
        "BS" => dictionary! { "W" => Object::Real(w as f32) },
        "F" => 4,
        "AP" => vue,
    };
    if let Some(((ax, ay), (bx, by))) = ligne {
        annotation.set("L", nombres([ax, ay, bx, by]));
        let pointe = if forme == Forme::Fleche {
            "OpenArrow"
        } else {
            "None"
        };
        annotation.set(
            "LE",
            Object::Array(vec![
                Object::Name(b"None".to_vec()),
                Object::Name(pointe.as_bytes().to_vec()),
            ]),
        );
    }
    rattacher(document, plan.page, annotation)
}

/// Points d'un dessin gardés au plus (un geste de plusieurs secondes en donne quelques centaines).
const POINTS_MAX: usize = 4000;

/// Dessin à main levée : une annotation Ink, par les points du geste, et son apparence.
fn dessiner(
    document: &mut Document,
    plan: &Plan,
    points: &[Point],
    teinte: Teinte,
    epaisseur: f64,
) -> Result<(), Erreur> {
    let points: Vec<(f64, f64)> = points
        .iter()
        .take(POINTS_MAX)
        .map(|p| (p.x, plan.hauteur - p.y))
        .collect();
    if points.len() < 2 {
        return Ok(());
    }
    let w = epaisseur.clamp(0.5, 20.0);
    let mut dessin = format!(
        "q {} {} {w:.2} w 1 J 1 j\n{:.2} {:.2} m\n",
        plan.vers_page.operateur(),
        teinte.operateur(false),
        points[0].0,
        points[0].1
    );
    for (x, y) in &points[1..] {
        dessin.push_str(&format!("{x:.2} {y:.2} l\n"));
    }
    dessin.push_str("S Q\n");
    let [gauche, bas, droite, haut] = boite(Matrice::IDENTITE, &points);
    let rectangle = cadre_page(plan, [gauche - w, bas - w, droite + w, haut + w]);
    let trait_page: Vec<f64> = points
        .iter()
        .flat_map(|&(x, y)| {
            let (px, py) = plan.vers_page.point(x, y);
            [px, py]
        })
        .collect();
    let vue = apparence(document, rectangle, Dictionary::new(), dessin);
    rattacher(
        document,
        plan.page,
        dictionary! {
            "Type" => "Annot",
            "Subtype" => "Ink",
            "Rect" => nombres(rectangle),
            "InkList" => Object::Array(vec![nombres(trait_page)]),
            "C" => nombres(teinte.rvb()),
            "BS" => dictionary! { "W" => Object::Real(w as f32) },
            "F" => 4,
            "AP" => vue,
        },
    )
}

/// Rectangle aux coins arrondis, tracé (pas rempli).
fn rectangle_arrondi(x: f64, y: f64, l: f64, h: f64, r: f64) -> String {
    let r = r.min(l / 2.0).min(h / 2.0);
    let k = r * 0.5523;
    format!(
        "{a:.2} {y:.2} m {b:.2} {y:.2} l {c1:.2} {y:.2} {d:.2} {e1:.2} {d:.2} {e:.2} c \
         {d:.2} {f:.2} l {d:.2} {f1:.2} {c1:.2} {g:.2} {b:.2} {g:.2} c \
         {a:.2} {g:.2} l {a1:.2} {g:.2} {x:.2} {f1:.2} {x:.2} {f:.2} c \
         {x:.2} {e:.2} l {x:.2} {e1:.2} {a1:.2} {y:.2} {a:.2} {y:.2} c h S\n",
        a = x + r,
        a1 = x + r - k,
        b = x + l - r,
        c1 = x + l - r + k,
        d = x + l,
        e = y + r,
        e1 = y + r - k,
        f = y + h - r,
        f1 = y + h - r + k,
        g = y + h,
    )
}

/// Tampon prêt : une annotation Stamp. Son apparence : un cadre aux coins arrondis, le mot en
/// capitales grasses et, dessous, la date ; à l'encre de son mot.
fn tamponner(
    document: &mut Document,
    plan: &Plan,
    zone: &Zone,
    mot: MotTampon,
    date: Option<&str>,
) -> Result<(), Erreur> {
    let (l, h) = (zone.largeur, zone.hauteur);
    if l < 8.0 || h < 6.0 {
        return Ok(());
    }
    // Coin bas gauche, dans la page affichée (axe vertical vers le haut).
    let (x, y) = (zone.x, plan.hauteur - zone.y - h);
    let texte = mot.texte();
    let date = date.map(str::trim).filter(|d| !d.is_empty());
    let couleur = mot.rvb();
    let bord = (h * 0.06).clamp(0.8, 4.0);
    let utile = l - 2.0 * bord - 0.24 * h;
    let taille = (h * if date.is_some() { 0.42 } else { 0.56 })
        .min(utile / police::largeur(texte, true, 1.0).max(0.001));
    let base = if date.is_some() {
        y + h * 0.42
    } else {
        y + (h - 0.72 * taille) / 2.0
    };
    let mut dessin = format!(
        "q {} {} {} {bord:.2} w\n",
        plan.vers_page.operateur(),
        encre(couleur, false),
        encre(couleur, true)
    );
    dessin.push_str(&rectangle_arrondi(
        x + bord / 2.0,
        y + bord / 2.0,
        l - bord,
        h - bord,
        h.min(l) * 0.14,
    ));
    dessin.push_str(&format!(
        "BT /F1 {taille:.2} Tf {:.2} {base:.2} Td {} Tj ET\n",
        x + (l - police::largeur(texte, true, taille)) / 2.0,
        police::chaine(texte)
    ));
    if let Some(date) = date {
        let petite = (h * 0.2).min(utile / police::largeur(date, true, 1.0).max(0.001));
        dessin.push_str(&format!(
            "BT /F1 {petite:.2} Tf {:.2} {:.2} Td {} Tj ET\n",
            x + (l - police::largeur(date, true, petite)) / 2.0,
            y + h * 0.15,
            police::chaine(date)
        ));
    }
    dessin.push_str("Q\n");
    let rectangle = cadre_page(plan, [x, y, x + l, y + h]);
    let ressources =
        dictionary! { "Font" => dictionary! { "F1" => Object::Dictionary(police::police(true)) } };
    let vue = apparence(document, rectangle, ressources, dessin);
    let contenu = match date {
        Some(date) => format!("{texte} {date}"),
        None => texte.to_string(),
    };
    rattacher(
        document,
        plan.page,
        dictionary! {
            "Type" => "Annot",
            "Subtype" => "Stamp",
            "Name" => mot.nom_pdf(),
            "Rect" => nombres(rectangle),
            "Contents" => texte_pdf(&contenu),
            "C" => nombres(couleur),
            "F" => 4,
            "AP" => vue,
        },
    )
}

/// Note : une annotation Text (l'icône « commentaire »), qui garde son texte.
fn noter(
    document: &mut Document,
    page: ObjectId,
    vers_page: Matrice,
    hauteur: f64,
    (x, y): (f64, f64),
    texte: &str,
) -> Result<(), Erreur> {
    // L'icône reste droite et à sa taille (indicateurs NoZoom et NoRotate) : coin haut gauche à
    // l'endroit choisi.
    let (px, py) = vers_page.point(x, hauteur - y);
    let rectangle = [px, py - COTE_NOTE, px + COTE_NOTE, py];
    let icone = "q 1 0.82 0.2 rg 0.55 0.42 0.05 RG 1 w 1 1 18 18 re B \
         0.42 0.32 0.04 RG 1.2 w 5 13.5 m 15 13.5 l S 5 10 m 15 10 l S 5 6.5 m 11.5 6.5 l S Q";
    let flux = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => nombres([0.0, 0.0, COTE_NOTE, COTE_NOTE]),
            "Matrix" => nombres([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
        },
        icone.as_bytes().to_vec(),
    );
    let vue =
        Object::Dictionary(dictionary! { "N" => Object::Reference(document.add_object(flux)) });
    rattacher(
        document,
        page,
        dictionary! {
            "Type" => "Annot",
            "Subtype" => "Text",
            "Rect" => nombres(rectangle),
            "Contents" => texte_pdf(texte),
            "Name" => "Comment",
            "C" => nombres([1.0, 0.82, 0.2]),
            "F" => 4 | 8 | 16,
            "Open" => false,
            "AP" => vue,
        },
    )
}

/// Texte écrit sur la page, ligne par ligne, en Helvetica (accents du français compris).
fn ecrire(
    document: &mut Document,
    plan: &Plan,
    (x, y): (f64, f64),
    texte: &str,
    (taille, teinte): (f64, Teinte),
    pages_intactes: bool,
) -> Result<(), Erreur> {
    let taille = taille.clamp(4.0, 144.0);
    let lignes: Vec<&str> = texte.lines().collect();
    if lignes.iter().all(|ligne| ligne.trim().is_empty()) {
        return Ok(());
    }
    let haut = plan.hauteur - y;
    let base = haut - LIGNE_DE_BASE * taille;
    let dessin = |nom: &str| {
        let mut dessin = format!(
            "{} BT /{nom} {taille:.2} Tf {:.2} TL 1 0 0 1 {x:.2} {base:.2} Tm\n",
            teinte.operateur(true),
            INTERLIGNE * taille
        );
        for (rang, ligne) in lignes.iter().enumerate() {
            if rang > 0 {
                dessin.push_str("T* ");
            }
            dessin.push_str(&police::chaine(ligne));
            dessin.push_str(" Tj\n");
        }
        dessin.push_str("ET\n");
        dessin
    };
    let helvetica = Object::Dictionary(police::police(false));
    if pages_intactes {
        let largeur = lignes
            .iter()
            .map(|ligne| police::largeur(ligne, false, taille))
            .fold(0.0, f64::max);
        // Les lignes, et de quoi ne rogner ni les accents des capitales ni l'italique.
        let marge = 0.25 * taille + 1.0;
        let bas = haut - lignes.len() as f64 * INTERLIGNE * taille;
        return poser(
            document,
            plan,
            [x - marge, bas - marge, x + largeur + marge, haut + marge],
            dictionary! { "Font" => dictionary! { "F1" => helvetica } },
            &dessin("F1"),
            texte,
        );
    }
    marques::surimprimer(
        document,
        plan.page,
        &[("Font", "AutomatTexte", helvetica)],
        |noms| dessin(&noms[0]),
    )
}

/// Ce qui irait dans le contenu de la page (texte écrit, image, signature dessinée), posé à la
/// place dans une annotation Stamp qui couvre `cadre` (page affichée, axe vertical vers le haut),
/// quand ce contenu ne doit pas changer : sur un PDF signé numériquement, une page modifiée
/// rendrait ses signatures douteuses, un commentaire ajouté non. Les lecteurs de PDF l'affichent et
/// l'impriment de même ; verrouillée, elle n'est ni déplacée ni effacée par mégarde.
fn poser(
    document: &mut Document,
    plan: &Plan,
    cadre: [f64; 4],
    ressources: Dictionary,
    dessin: &str,
    contenu: &str,
) -> Result<(), Erreur> {
    let rectangle = cadre_page(plan, cadre);
    let vue = apparence(
        document,
        rectangle,
        ressources,
        format!("q {}\n{dessin}Q\n", plan.vers_page.operateur()),
    );
    rattacher(
        document,
        plan.page,
        dictionary! {
            "Type" => "Annot",
            "Subtype" => "Stamp",
            "Rect" => nombres(rectangle),
            "Contents" => texte_pdf(contenu),
            "F" => 4 | 128,
            "AP" => vue,
        },
    )
}

/// Traits et points d'une signature au plus : au-delà, ce n'en est plus une ; le reste est laissé.
const TRAITS_MAX: usize = 400;
const POINTS_SIGNATURE_MAX: usize = 20_000;

/// Le chemin lissé d'un trait, en opérateurs du contenu PDF : des courbes qui passent par le
/// milieu de chaque segment (comme l'aperçu du lecteur) ; un seul point : un point rond.
pub(crate) fn chemin_lisse(points: &[(f64, f64)]) -> String {
    let milieu = |(xa, ya): (f64, f64), (xb, yb): (f64, f64)| ((xa + xb) / 2.0, (ya + yb) / 2.0);
    match points {
        [] => String::new(),
        [(x, y)] => format!("{x:.2} {y:.2} m {x:.2} {y:.2} l\n"),
        [(x0, y0), (x1, y1)] => format!("{x0:.2} {y0:.2} m {x1:.2} {y1:.2} l\n"),
        _ => {
            let mut chemin = format!("{:.2} {:.2} m\n", points[0].0, points[0].1);
            let mut courant = points[0];
            for paire in points[1..].windows(2) {
                let (controle, fin) = (paire[0], milieu(paire[0], paire[1]));
                // La courbe du second degré (courant, contrôle, fin), écrite en courbe du troisième.
                let tiers = |a: (f64, f64)| {
                    (
                        a.0 + 2.0 / 3.0 * (controle.0 - a.0),
                        a.1 + 2.0 / 3.0 * (controle.1 - a.1),
                    )
                };
                let (c1, c2) = (tiers(courant), tiers(fin));
                chemin.push_str(&format!(
                    "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c\n",
                    c1.0, c1.1, c2.0, c2.1, fin.0, fin.1
                ));
                courant = fin;
            }
            let dernier = points[points.len() - 1];
            chemin.push_str(&format!("{:.2} {:.2} l\n", dernier.0, dernier.1));
            chemin
        }
    }
}

/// Signature ou initiales dessinées : leurs traits lissés, dans la zone de la page affichée, à
/// l'encre choisie (bouts et angles arrondis, comme un stylo).
fn signer(
    document: &mut Document,
    plan: &Plan,
    zone: &Zone,
    (trace, teinte, initiales): (&Trace, Teinte, bool),
    pages_intactes: bool,
) -> Result<(), Erreur> {
    let bas = plan.hauteur - zone.y - zone.hauteur;
    let epaisseur = (trace.epaisseur * zone.hauteur).clamp(0.2, 12.0);
    let mut dessin = format!("{} {epaisseur:.3} w 1 J 1 j\n", teinte.operateur(false));
    let mut restants = POINTS_SIGNATURE_MAX;
    for trait_ in trace.traits.iter().take(TRAITS_MAX) {
        let points: Vec<(f64, f64)> = trait_
            .iter()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .take(restants)
            .map(|p| {
                (
                    zone.x + p.x.clamp(0.0, 1.0) * zone.largeur,
                    bas + (1.0 - p.y.clamp(0.0, 1.0)) * zone.hauteur,
                )
            })
            .collect();
        restants = restants.saturating_sub(points.len());
        if !points.is_empty() {
            dessin.push_str(&chemin_lisse(&points));
            dessin.push_str("S\n");
        }
    }
    if pages_intactes {
        // La zone, et de quoi ne pas rogner les traits qui la touchent.
        let cadre = [
            zone.x - epaisseur,
            bas - epaisseur,
            zone.x + zone.largeur + epaisseur,
            bas + zone.hauteur + epaisseur,
        ];
        let contenu = if initiales { "Initiales" } else { "Signature" };
        return poser(document, plan, cadre, Dictionary::new(), &dessin, contenu);
    }
    marques::surimprimer(document, plan.page, &[], |_| dessin)
}

/// Zone de la page affichée (depuis le haut) dans le repère de la page.
fn en_page(vers_page: Matrice, hauteur: f64, zone: &Zone) -> Rect {
    let (haut, bas) = (hauteur - zone.y, hauteur - zone.y - zone.hauteur);
    boite(
        vers_page,
        &[
            (zone.x, haut),
            (zone.x + zone.largeur, haut),
            (zone.x, bas),
            (zone.x + zone.largeur, bas),
        ],
    )
}

/// Zones recouvertes de blanc, sans rien retirer dessous : quand le contenu ne se nettoie pas
/// (formulaire PDF, image dans le flux du texte).
fn couvrir_de_blanc(
    document: &mut Document,
    page: ObjectId,
    hauteur: f64,
    zones: &[Zone],
) -> Result<(), Erreur> {
    marques::surimprimer(document, page, &[], |_| {
        let mut dessin = String::from("1 g\n");
        for zone in zones {
            dessin.push_str(&format!(
                "{:.2} {:.2} {:.2} {:.2} re f\n",
                zone.x,
                hauteur - zone.y - zone.hauteur,
                zone.largeur,
                zone.hauteur
            ));
        }
        dessin
    })
}

/// Bande à nettoyer pour corriger un mot : au milieu de la hauteur de ses lettres, d'un bord du mot
/// à l'autre. Elle touche les caractères du mot (leur boîte va de la descente à la montée de la
/// police), pas ceux des lignes du dessus et du dessous ; le nettoyage d'une correction ne retire
/// que ceux dont le milieu est entre ses bords : pas ceux d'à côté, même une espace qui déborde sur
/// le mot (texte justifié serré).
fn bande(x: f64, fin: f64, ligne: f64, taille: f64) -> Zone {
    Zone {
        x,
        y: ligne - 0.55 * taille,
        largeur: (fin - x).max(0.1),
        hauteur: 0.4 * taille,
    }
}

/// Un nombre d'un contenu de page, avec au plus `decimales` chiffres après la virgule.
fn nombre(valeur: f64, decimales: usize) -> String {
    let ecrit = format!("{valeur:.decimales$}");
    let ecrit = if ecrit.contains('.') {
        ecrit.trim_end_matches('0').trim_end_matches('.')
    } else {
        &ecrit
    };
    match ecrit {
        "-0" | "" => "0".to_string(),
        autre => autre.to_string(),
    }
}

/// Les six nombres d'une matrice, pour Tm ou cm.
fn operandes_matrice(matrice: Matrice) -> String {
    let [a, b, c, d, e, f] = matrice.0;
    format!(
        "{} {} {} {} {} {}",
        nombre(a, 6),
        nombre(b, 6),
        nombre(c, 6),
        nombre(d, 6),
        nombre(e, 3),
        nombre(f, 3)
    )
}

/// L'état du texte d'origine qui n'est pas celui par défaut : échelle, espacements, élévation.
fn operateurs_etat(etat: &EtatTexte) -> String {
    let mut operateurs = String::new();
    if (etat.echelle - 1.0).abs() > 1e-6 {
        operateurs.push_str(&format!("{} Tz ", nombre(etat.echelle * 100.0, 3)));
    }
    for (valeur, operateur) in [
        (etat.espacement, "Tc"),
        (etat.espacement_mots, "Tw"),
        (etat.elevation, "Ts"),
    ] {
        // Un espacement mesuré presque nul (arrondis des positions) ne s'écrit pas.
        let ecrit = nombre(valeur, 4);
        if ecrit != "0" {
            operateurs.push_str(&format!("{ecrit} {operateur} "));
        }
    }
    operateurs
}

/// La valeur de la ressource /Font `nom` d'une page (une référence, le plus souvent).
fn police_de_la_page(document: &Document, page: ObjectId, nom: &[u8]) -> Option<Object> {
    let dictionnaire = document.get_dictionary(page).ok()?;
    let ressources = crate::pdf::dictionnaire(document, dictionnaire, b"Resources")?;
    let polices = crate::pdf::dictionnaire(document, ressources, b"Font")?;
    polices.get(nom).ok().cloned()
}

/// L'espace moyen entre deux lettres voisines de l'ancien texte, en plus de leurs largeurs, dans
/// le repère du texte de `premier` : celui de Tc, et des décalages d'un texte posé lettre par
/// lettre. Les espaces entre les mots n'y comptent pas. `None` pour une seule lettre.
fn espacement_mesure(retires: &[&Retire], premier: &Retire) -> Option<f64> {
    let inverse = premier.matrice.inverse();
    let mut places: Vec<(f64, &Retire)> = retires
        .iter()
        .map(|r| {
            let (x, y) = r.matrice.point(0.0, 0.0);
            (inverse.point(x, y).0, *r)
        })
        .collect();
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    let ecarts: Vec<f64> = places
        .windows(2)
        .filter_map(|paire| {
            let ((x0, lettre), (x1, _)) = (paire[0], paire[1]);
            let ecart = x1 - x0 - lettre.largeur;
            (lettre.octets != b" " && ecart.abs() < 0.25 * premier.taille.abs() * premier.echelle)
                .then_some(ecart)
        })
        .collect();
    (!ecarts.is_empty()).then(|| ecarts.iter().sum::<f64>() / ecarts.len() as f64)
}

/// La police des caractères qu'une correction retire, et l'état de leur texte : de quoi écrire le
/// nouveau texte à leur place, comme eux.
struct Origine {
    /// La ressource de la police sur la page (le même objet sera désigné), et ce qu'elle sait écrire.
    objet: Object,
    police: PoliceOrigine,
    etat: EtatTexte,
    /// Matrice du texte au début de l'ancien texte, et le bout du dessin de son dernier caractère,
    /// dans le repère de la page.
    matrice: Matrice,
    fin: (f64, f64),
}

impl Origine {
    /// D'après les caractères retirés sous une correction et les bords du mot sur la ligne de base
    /// (`debut`, `fin`, dans le repère de la page) : le caractère retiré qui commence le mot donne
    /// la police et l'état du texte (pas une espace d'avant, que la bande a pu toucher). `None`
    /// s'il n'y en a pas, si le texte était invisible (scan), ou si sa police ne se prête pas à
    /// l'écriture. `contours_pour` : les lettres à tracer.
    fn de(
        document: &Document,
        page: ObjectId,
        retires: &[&Retire],
        (debut, fin): ((f64, f64), (f64, f64)),
        contours_pour: &str,
    ) -> Option<Origine> {
        let distance = |r: &Retire| {
            let (x, y) = r.matrice.point(0.0, 0.0);
            (x - debut.0).hypot(y - debut.1)
        };
        let premier = retires
            .iter()
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
        if premier.invisible() {
            return None;
        }
        let objet = police_de_la_page(document, page, &premier.police)?;
        let police = PoliceOrigine::lire(document, &objet, contours_pour)?;
        // L'espacement des lettres de l'ancien texte, Tc et décalages de TJ compris (texte posé
        // lettre par lettre) : le nouveau texte le reprend.
        let espacement = espacement_mesure(retires, premier)
            .map_or(premier.espacement, |mesure| mesure / premier.echelle);
        Some(Origine {
            objet,
            police,
            etat: EtatTexte {
                taille: premier.taille,
                echelle: premier.echelle,
                espacement,
                espacement_mots: premier.espacement_mots,
                elevation: premier.elevation,
            },
            matrice: premier.matrice,
            fin,
        })
    }

    /// Le nouveau texte écrit dans cette police, et la matrice de son début (repère de la page) :
    /// au début de l'ancien texte, ou pour finir où il finissait (`droite`, un montant). `None`
    /// s'il manque une lettre à la police.
    fn placer(&self, texte: &str, droite: bool) -> Option<(Ecrit, Matrice)> {
        let ecrit = self.police.ecrire(texte)?;
        let [a, b, c, d, e, f] = self.matrice.0;
        let (x, y) = if droite {
            let largeur = ecrit.largeur(&self.etat);
            (self.fin.0 - a * largeur, self.fin.1 - b * largeur)
        } else {
            (e, f)
        };
        Some((ecrit, Matrice([a, b, c, d, x, y])))
    }
}

/// La police du document sous un mot à corriger, quand elle peut écrire : son nom, et les
/// caractères qu'elle a (les espaces s'écrivent toujours).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PoliceDuMot {
    pub nom: String,
    pub lettres: String,
}

/// Ce que deviendra une correction, avant de l'enregistrer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ApercuCorrection {
    /// La police du document sous le mot ; absente quand le nouveau texte ne peut s'écrire que
    /// dans une police proche (texte d'un scan, police faite de dessins…).
    pub police: Option<PoliceDuMot>,
    /// Le nouveau texte dans la police du document, tel qu'il sera dessiné : un tracé SVG, en
    /// points depuis le coin en haut à gauche de la zone corrigée. Absent quand il sera écrit dans
    /// une police proche (une lettre manque à celle du document).
    pub trace: Option<String>,
}

/// Ce que deviendra une correction du lecteur : écrite dans la police du document (et son
/// tracé), ou dans une police proche. Le même chemin que l'enregistrement, sans rien changer.
pub(crate) fn apercu_correction(
    document: &Document,
    correction: &Annotation,
) -> Result<ApercuCorrection, Erreur> {
    let Annotation::Correction {
        page,
        zone,
        x,
        fin,
        ligne,
        texte,
        taille,
        droite,
        ..
    } = correction
    else {
        return Err(Erreur::simple("Ce n'est pas une correction."));
    };
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    let &id = pages
        .get(*page)
        .ok_or_else(|| Erreur::simple(format!("La page {} n'existe pas dans ce PDF.", page + 1)))?;
    let dictionnaire = document
        .get_dictionary(id)
        .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?;
    let cadre = Cadre::de_page(document, dictionnaire);
    let (_, hauteur) = cadre.taille_vue();
    let vers_page = cadre.depuis_vue();
    let a_nettoyer = en_page(vers_page, hauteur, &bande(*x, *fin, *ligne, *taille));
    let bords = (
        vers_page.point(*x, hauteur - ligne),
        vers_page.point(*fin, hauteur - ligne),
    );
    let origine = caviardage::caracteres_sous(document, id, &[a_nettoyer]).and_then(|retires| {
        let sous: Vec<&Retire> = retires.iter().collect();
        Origine::de(document, id, &sous, bords, texte)
    });
    let Some(origine) = origine else {
        return Ok(ApercuCorrection {
            police: None,
            trace: None,
        });
    };
    let trace = origine.placer(texte, *droite).map(|(ecrit, matrice)| {
        let mut dessin = ecrit.contour(&origine.etat);
        // Du repère du texte à la page, à la page affichée, puis vers le bas depuis la zone.
        let vers_zone = matrice.puis(cadre.vers_vue()).puis(Matrice([
            1.0,
            0.0,
            0.0,
            -1.0,
            -zone.x,
            hauteur - zone.y,
        ]));
        dessin.apply_affine(hayro_font::kurbo::Affine::new(vers_zone.0));
        police_origine::svg(&dessin)
    });
    Ok(ApercuCorrection {
        police: Some(PoliceDuMot {
            nom: origine.police.nom.clone(),
            lettres: origine.police.lettres(),
        }),
        trace,
    })
}

/// Retire ce qu'il faut sous les correcteurs et sous les mots corrigés, puis écrit les corrections :
/// dans la police d'origine quand elle a toutes les lettres du nouveau texte, sinon dans une police
/// standard proche. Le nettoyage réécrit le contenu de la page : il passe avant les autres
/// annotations, qui restent ainsi par-dessus.
fn corriger(document: &mut Document, annotations: &[Annotation]) -> Result<(), Erreur> {
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for (index, &page) in pages.iter().enumerate() {
        let blancs: Vec<Zone> = annotations
            .iter()
            .filter_map(|a| match a {
                Annotation::Blanc { page, zone } if *page == index => Some(*zone),
                _ => None,
            })
            .collect();
        let corrections: Vec<&Annotation> = annotations
            .iter()
            .filter(|a| matches!(a, Annotation::Correction { page, .. } if *page == index))
            .collect();
        if blancs.is_empty() && corrections.is_empty() {
            continue;
        }
        let dictionnaire = document
            .get_dictionary(page)
            .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
            .clone();
        let cadre = Cadre::de_page(document, &dictionnaire);
        let (_, hauteur) = cadre.taille_vue();
        let vers_page = cadre.depuis_vue();
        if !blancs.is_empty() {
            let zones: Vec<Rect> = blancs
                .iter()
                .map(|z| en_page(vers_page, hauteur, z))
                .collect();
            if caviardage::nettoyer_page(document, page, &zones, &[], Nettoyage::Blanc).is_none() {
                couvrir_de_blanc(document, page, hauteur, &blancs)?;
            }
        }
        if corrections.is_empty() {
            continue;
        }
        let mut bandes = Vec::new();
        let mut couvertures = Vec::new();
        for correction in &corrections {
            if let Annotation::Correction {
                zone,
                x,
                fin,
                ligne,
                taille,
                ..
            } = correction
            {
                bandes.push(en_page(
                    vers_page,
                    hauteur,
                    &bande(*x, *fin, *ligne, *taille),
                ));
                couvertures.push(*zone);
            }
        }
        let retires =
            match caviardage::nettoyer_page(document, page, &bandes, &[], Nettoyage::Texte) {
                Some(retires) => retires,
                // Un mot ne se nettoie pas (texte d'un formulaire de la page…) : chaque correction à
                // part, comme dans l'aperçu ; celles qui ne se nettoient pas sont couvertes de blanc.
                None => {
                    let mut retires = Vec::new();
                    for (rang, bande) in bandes.iter().enumerate() {
                        match caviardage::nettoyer_page(
                            document,
                            page,
                            std::slice::from_ref(bande),
                            &[],
                            Nettoyage::Texte,
                        ) {
                            Some(trouves) => {
                                retires.extend(trouves.into_iter().map(|retire| Retire {
                                    zone: rang,
                                    ..retire
                                }))
                            }
                            None => couvrir_de_blanc(
                                document,
                                page,
                                hauteur,
                                std::slice::from_ref(&couvertures[rang]),
                            )?,
                        }
                    }
                    retires
                }
            };
        for (rang, correction) in corrections.into_iter().enumerate() {
            if let Annotation::Correction {
                x,
                fin,
                ligne,
                texte,
                taille,
                famille,
                gras,
                italique,
                couleur,
                droite,
                ..
            } = correction
            {
                if texte.trim().is_empty() {
                    continue;
                }
                let [r, v, b] = couleur.map(|c| f64::from(c) / 255.0);
                // Dans la police d'origine, si elle a toutes les lettres du nouveau texte.
                let sous: Vec<&Retire> = retires.iter().filter(|c| c.zone == rang).collect();
                let bords = (
                    vers_page.point(*x, hauteur - ligne),
                    vers_page.point(*fin, hauteur - ligne),
                );
                let origine = Origine::de(document, page, &sous, bords, "")
                    .and_then(|o| o.placer(texte, *droite).map(|place| (o, place)));
                if let Some((origine, (ecrit, matrice))) = origine {
                    let tm = matrice.puis(cadre.vers_vue());
                    marques::surimprimer(
                        document,
                        page,
                        &[("Font", "AutomatCorrection", origine.objet.clone())],
                        |noms| {
                            format!(
                                "{r:.3} {v:.3} {b:.3} rg BT /{} {} Tf {}{} Tm {} TJ ET\n",
                                noms[0],
                                nombre(origine.etat.taille, 4),
                                operateurs_etat(&origine.etat),
                                operandes_matrice(tm),
                                ecrit.operande()
                            )
                        },
                    )?;
                    continue;
                }
                // Sinon dans une police standard proche.
                let famille = Famille::de(famille);
                let taille = taille.clamp(2.0, 300.0);
                let depart = if *droite {
                    fin - famille.largeur(texte, *gras, taille)
                } else {
                    *x
                };
                let base = hauteur - ligne;
                let police = Object::Dictionary(police::police_standard(famille, *gras, *italique));
                marques::surimprimer(
                    document,
                    page,
                    &[("Font", "AutomatCorrection", police)],
                    |noms| {
                        format!(
                            "{r:.3} {v:.3} {b:.3} rg BT /{} {taille:.2} Tf 1 0 0 1 {depart:.2} {base:.2} Tm {} Tj ET\n",
                            noms[0],
                            police::chaine(texte)
                        )
                    },
                )?;
            }
        }
    }
    Ok(())
}

fn plan(page: ObjectId, vers_page: Matrice, hauteur: f64) -> Plan {
    Plan {
        page,
        vers_page,
        hauteur,
    }
}

/// Écrit les annotations dans le document. `image` lit et prépare une image d'après son chemin.
/// `pages_intactes` : le contenu des pages ne doit pas changer (PDF signé numériquement, enregistré
/// à la suite de sa version signée) ; le texte écrit, les images et les signatures dessinées vont
/// alors dans des annotations. Corriger un mot et le correcteur blanc changent toujours la page.
pub(crate) fn annoter(
    document: &mut Document,
    annotations: &[Annotation],
    image: impl Fn(&str) -> Result<ImagePdf, Erreur>,
    pages_intactes: bool,
) -> Result<(), Erreur> {
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    if let Some(absente) = annotations
        .iter()
        .map(Annotation::page)
        .find(|&p| p >= pages.len())
    {
        return Err(Erreur::simple(format!(
            "La page {} n'existe pas dans ce PDF.",
            absente + 1
        )));
    }
    corriger(document, annotations)?;
    for annotation in annotations {
        let index = annotation.page();
        let &page = pages.get(index).ok_or_else(|| {
            Erreur::simple(format!("La page {} n'existe pas dans ce PDF.", index + 1))
        })?;
        let dictionnaire = document
            .get_dictionary(page)
            .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
            .clone();
        let cadre = Cadre::de_page(document, &dictionnaire);
        let (largeur, hauteur) = cadre.taille_vue();
        let vers_page = cadre.depuis_vue();
        match annotation {
            Annotation::Surlignage {
                teinte,
                zones,
                extrait,
                ..
            } => surligner(
                document,
                &plan(page, vers_page, hauteur),
                *teinte,
                zones,
                extrait.as_deref(),
            )?,
            Annotation::Note { x, y, texte, .. } => {
                noter(document, page, vers_page, hauteur, (*x, *y), texte)?
            }
            Annotation::Texte {
                x,
                y,
                texte,
                taille,
                teinte,
                ..
            } => ecrire(
                document,
                &plan(page, vers_page, hauteur),
                (*x, *y),
                texte,
                (*taille, *teinte),
                pages_intactes,
            )?,
            Annotation::Image { zone, chemin, .. } => {
                let placement = Placement {
                    x: zone.x / largeur,
                    y: zone.y / hauteur,
                    largeur: zone.largeur / largeur,
                    hauteur: zone.hauteur / hauteur,
                };
                if pages_intactes {
                    let (objet, taille) = marques::ajouter_image(document, image(chemin)?);
                    let cadre = marques::cadre_image(taille, placement, (largeur, hauteur));
                    poser(
                        document,
                        &plan(page, vers_page, hauteur),
                        cadre,
                        dictionary! { "XObject" => dictionary! { "Im1" => Object::Reference(objet) } },
                        &marques::dessin_image("Im1", cadre),
                        "Image",
                    )?;
                } else {
                    marques::apposer(document, image(chemin)?, placement, &[index])?;
                }
            }
            Annotation::Soulignage {
                teinte,
                zones,
                extrait,
                ..
            } => rayer(
                document,
                &plan(page, vers_page, hauteur),
                *teinte,
                zones,
                false,
                extrait.as_deref(),
            )?,
            Annotation::Barre {
                teinte,
                zones,
                extrait,
                ..
            } => rayer(
                document,
                &plan(page, vers_page, hauteur),
                *teinte,
                zones,
                true,
                extrait.as_deref(),
            )?,
            Annotation::Forme {
                forme,
                debut,
                fin,
                teinte,
                epaisseur,
                ..
            } => tracer(
                document,
                &plan(page, vers_page, hauteur),
                *forme,
                (*debut, *fin),
                *teinte,
                *epaisseur,
            )?,
            Annotation::Dessin {
                points,
                teinte,
                epaisseur,
                ..
            } => dessiner(
                document,
                &plan(page, vers_page, hauteur),
                points,
                *teinte,
                *epaisseur,
            )?,
            Annotation::Tampon {
                zone, mot, date, ..
            } => tamponner(
                document,
                &plan(page, vers_page, hauteur),
                zone,
                *mot,
                date.as_deref(),
            )?,
            Annotation::Signature {
                zone,
                trace,
                teinte,
                initiales,
                ..
            } => signer(
                document,
                &plan(page, vers_page, hauteur),
                zone,
                (trace, *teinte, *initiales),
                pages_intactes,
            )?,
            Annotation::Lien {
                zone,
                destination,
                adresse,
                ..
            } => {
                let (haut, bas) = (hauteur - zone.y, hauteur - zone.y - zone.hauteur);
                let rectangle = boite(
                    vers_page,
                    &[
                        (zone.x, haut),
                        (zone.x + zone.largeur, haut),
                        (zone.x, bas),
                        (zone.x + zone.largeur, bas),
                    ],
                );
                let (cle, valeur) =
                    liens::cible(document, destination.as_ref(), adresse.as_deref())?;
                let mut lien = dictionary! {
                    "Type" => "Annot",
                    "Subtype" => "Link",
                    "Rect" => nombres(rectangle),
                    "Border" => nombres([0.0, 0.0, 0.0]),
                    "F" => 4,
                };
                lien.set(cle, valeur);
                rattacher(document, page, lien)?;
            }
            // Déjà faits, avant le reste ; les champs créés, par `formulaires::creer_champs`.
            Annotation::Correction { .. }
            | Annotation::Blanc { .. }
            | Annotation::NouveauChamp(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::Arc;

    use super::*;
    use crate::essais::pdf_herite;
    use crate::images::image_decodee;
    use crate::pdf::{charger, ecrire as ecrire_pdf};
    use crate::{rendu, texte};

    fn annote(octets: &[u8], annotations: &[Annotation]) -> Vec<u8> {
        let mut document = charger(octets, "essai.pdf").unwrap();
        annoter_sur(&mut document, annotations, false);
        ecrire_pdf(document).unwrap()
    }

    /// Annote, avec un cachet bleu pour toute image ; `pages_intactes` : comme pour un PDF signé.
    fn annoter_sur(document: &mut Document, annotations: &[Annotation], pages_intactes: bool) {
        annoter(
            document,
            annotations,
            |_| {
                let mut png = Vec::new();
                image::RgbImage::from_pixel(40, 20, image::Rgb([20, 60, 160]))
                    .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
                    .unwrap();
                image_decodee(&png, "cachet.png")
            },
            pages_intactes,
        )
        .unwrap();
    }

    /// Couleur du pixel (x, y) de la page `page`, rendue à 72 points par pouce : un pixel par point.
    fn pixel(octets: &[u8], page: usize, (x, y): (u32, u32)) -> [u8; 3] {
        let (largeur, _, pixels) =
            rendu::pixels_page(Arc::new(octets.to_vec()), "essai.pdf", page, 72).unwrap();
        let i = ((y * largeur + x) * 3) as usize;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    }

    fn annotations_de(octets: &[u8], page: usize) -> Vec<Dictionary> {
        let document = charger(octets, "essai.pdf").unwrap();
        let id = *document.get_pages().get(&(page as u32 + 1)).unwrap();
        let liste = match document.get_dictionary(id).unwrap().get(b"Annots") {
            Ok(Object::Array(liste)) => liste.clone(),
            Ok(Object::Reference(r)) => {
                document.get_object(*r).unwrap().as_array().unwrap().clone()
            }
            _ => Vec::new(),
        };
        liste
            .iter()
            .map(|a| {
                document
                    .get_dictionary(a.as_reference().unwrap())
                    .unwrap()
                    .clone()
            })
            .collect()
    }

    /// PDF d'une page A4 tournée d'un quart de tour, avec du texte.
    fn page_tournee() -> Vec<u8> {
        let mut document = charger(&pdf_herite(1, "Tourner"), "essai.pdf").unwrap();
        let id = *document.get_pages().get(&1).unwrap();
        document.get_dictionary_mut(id).unwrap().set("Rotate", 90);
        ecrire_pdf(document).unwrap()
    }

    #[test]
    fn surligne_sans_cacher_le_texte() {
        let source = pdf_herite(1, "Bonjour");
        let zone = Zone {
            x: 300.0,
            y: 300.0,
            largeur: 120.0,
            hauteur: 20.0,
        };
        let sortie = annote(
            &source,
            &[Annotation::Surlignage {
                page: 0,
                teinte: Teinte::Jaune,
                zones: vec![zone],
                extrait: None,
            }],
        );
        let annotations = annotations_de(&sortie, 0);
        assert_eq!(annotations.len(), 1);
        assert_eq!(
            annotations[0].get(b"Subtype").unwrap().as_name().unwrap(),
            b"Highlight"
        );
        let quadrilateres = annotations[0]
            .get(b"QuadPoints")
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(quadrilateres.len(), 8, "un quadrilatère par zone");
        assert!(
            !annotations[0].has(b"Contents"),
            "un cadre tracé n'a pas de texte"
        );
        // Haut gauche de la zone : (300, 842 − 300) sur la page, qui n'est pas tournée.
        let premier: Vec<f32> = quadrilateres[..2]
            .iter()
            .map(|v| v.as_float().unwrap())
            .collect();
        assert_eq!(premier, vec![300.0, 542.0]);
        // Au milieu de la zone, la page n'est plus blanche, mais jaune.
        let [r, v, b] = pixel(&sortie, 0, (360, 310));
        assert!(
            r > 200 && v > 180 && b < 160,
            "jaune attendu, vu {r} {v} {b}"
        );
        assert_eq!(
            pixel(&sortie, 0, (200, 310)),
            [255, 255, 255],
            "hors de la zone, rien"
        );
    }

    #[test]
    fn surligne_au_bon_endroit_sur_une_page_tournee() {
        // La page affichée fait 842 × 595 points : on surligne près de son coin en haut à gauche.
        let sortie = annote(
            &page_tournee(),
            &[Annotation::Surlignage {
                page: 0,
                teinte: Teinte::Bleu,
                zones: vec![Zone {
                    x: 40.0,
                    y: 40.0,
                    largeur: 100.0,
                    hauteur: 30.0,
                }],
                extrait: None,
            }],
        );
        let (largeur, hauteur, _) =
            rendu::pixels_page(Arc::new(sortie.clone()), "essai.pdf", 0, 72).unwrap();
        assert_eq!((largeur, hauteur), (842, 595), "rendue redressée");
        let [r, v, b] = pixel(&sortie, 0, (90, 55));
        assert!(
            b > 200 && r < 200,
            "bleu attendu en haut à gauche de la page affichée, vu {r} {v} {b}"
        );
        assert_eq!(pixel(&sortie, 0, (790, 540)), [255, 255, 255]);
    }

    #[test]
    fn garde_le_texte_de_la_note_avec_ses_accents() {
        let texte = "À vérifier : le montant du 3e trimestre";
        let sortie = annote(
            &pdf_herite(2, "Note"),
            &[Annotation::Note {
                page: 1,
                x: 500.0,
                y: 100.0,
                texte: texte.into(),
            }],
        );
        assert!(
            annotations_de(&sortie, 0).is_empty(),
            "rien sur la première page"
        );
        let annotations = annotations_de(&sortie, 1);
        assert_eq!(
            annotations[0].get(b"Subtype").unwrap().as_name().unwrap(),
            b"Text"
        );
        let Object::String(octets, _) = annotations[0].get(b"Contents").unwrap() else {
            panic!("pas de texte")
        };
        assert_eq!(&octets[..2], &[0xFE, 0xFF]);
        let unites: Vec<u16> = octets[2..]
            .chunks(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16(&unites).unwrap(), texte);
        assert!(annotations[0].has(b"AP"), "l'icône a son apparence");
        let [r, v, b] = pixel(&sortie, 1, (503, 103));
        assert!(
            r > 200 && v > 150 && b < 120,
            "icône jaune attendue, vue {r} {v} {b}"
        );
    }

    #[test]
    fn ecrit_le_texte_la_ou_le_lecteur_l_affiche() {
        let taille = 14.0;
        let sortie = annote(
            &pdf_herite(1, "Texte"),
            &[Annotation::Texte {
                page: 0,
                x: 100.0,
                y: 400.0,
                texte: "Reçu le 25/11\nPayé".into(),
                taille,
                teinte: Teinte::Rouge,
            }],
        );
        let mots = texte::mots(Arc::new(sortie), "essai.pdf", 0).unwrap();
        let recu = mots
            .iter()
            .find(|m| m.texte == "Reçu")
            .expect("le mot écrit est lu dans la page");
        assert!((recu.x - 100.0).abs() < 1.0, "x : {}", recu.x);
        // Le lecteur place le haut d'un mot à sa ligne de base moins 0,8 fois sa taille.
        let haut_attendu = 400.0 + LIGNE_DE_BASE * taille - 0.8 * taille;
        assert!(
            (recu.y - haut_attendu).abs() < 1.0,
            "y : {} au lieu de {haut_attendu}",
            recu.y
        );
        let paye = mots
            .iter()
            .find(|m| m.texte == "Payé")
            .expect("deuxième ligne");
        assert!(
            (paye.y - recu.y - INTERLIGNE * taille).abs() < 1.0,
            "une ligne plus bas"
        );
    }

    #[test]
    fn pose_l_image_dans_sa_zone() {
        let zone = Zone {
            x: 400.0,
            y: 700.0,
            largeur: 120.0,
            hauteur: 60.0,
        };
        let sortie = annote(
            &pdf_herite(1, "Image"),
            &[Annotation::Image {
                page: 0,
                zone,
                chemin: "cachet.png".into(),
            }],
        );
        let [r, v, b] = pixel(&sortie, 0, (460, 730));
        assert!(b > 120 && r < 80, "bleu du cachet attendu, vu {r} {v} {b}");
        assert_eq!(pixel(&sortie, 0, (300, 730)), [255, 255, 255]);
    }

    #[test]
    fn ajoute_aux_annotations_existantes_et_refuse_une_page_absente() {
        let source = crate::essais::pdf_avec_lien(2, "Lien");
        let sortie = annote(
            &source,
            &[Annotation::Note {
                page: 0,
                x: 10.0,
                y: 10.0,
                texte: "Vu".into(),
            }],
        );
        let sous_types: Vec<Vec<u8>> = annotations_de(&sortie, 0)
            .iter()
            .map(|a| a.get(b"Subtype").unwrap().as_name().unwrap().to_vec())
            .collect();
        assert_eq!(
            sous_types,
            vec![b"Link".to_vec(), b"Text".to_vec()],
            "le lien reste"
        );
        let mut document = charger(&source, "essai.pdf").unwrap();
        let erreur = annoter(
            &mut document,
            &[Annotation::Note {
                page: 5,
                x: 0.0,
                y: 0.0,
                texte: String::new(),
            }],
            |_| unreachable!(),
            false,
        )
        .unwrap_err();
        assert!(erreur.message.contains("page 6"), "{}", erreur.message);
    }

    /// Correction du mot `ancien` de la page 1, comme l'interface la construit d'après les mots.
    fn correction(
        source: &[u8],
        ancien: &str,
        texte: &str,
        droite: bool,
    ) -> (texte::Mot, Annotation) {
        let mots = texte::mots(Arc::new(source.to_vec()), "essai.pdf", 0).unwrap();
        let mot = mots
            .into_iter()
            .find(|m| m.texte == ancien)
            .expect("le mot à corriger");
        let annotation = Annotation::Correction {
            page: 0,
            zone: Zone {
                x: mot.x,
                y: mot.y,
                largeur: mot.longueur,
                hauteur: mot.taille,
            },
            x: mot.x,
            fin: mot.x + mot.longueur,
            ligne: mot.y + 0.8 * mot.taille,
            texte: texte.into(),
            taille: mot.taille,
            famille: mot.famille.clone(),
            gras: mot.gras,
            italique: mot.italique,
            couleur: mot.couleur,
            droite,
        };
        (mot, annotation)
    }

    #[test]
    fn corrige_un_mot_a_sa_place_sans_toucher_ses_voisins() {
        let source = pdf_herite(1, "Total");
        let (ancien, annotation) = correction(&source, "1", "42", false);
        let sortie = annote(&source, &[annotation]);
        let mots = texte::mots(Arc::new(sortie), "essai.pdf", 0).unwrap();
        let textes: Vec<&str> = mots.iter().map(|m| m.texte.as_str()).collect();
        assert_eq!(
            textes,
            vec!["Total", "42"],
            "l'ancien mot a disparu du fichier, son voisin reste"
        );
        let nouveau = &mots[1];
        assert!(
            (nouveau.x - ancien.x).abs() < 0.5 && (nouveau.y - ancien.y).abs() < 0.5,
            "à la place de l'ancien"
        );
        assert!((nouveau.taille - ancien.taille).abs() < 0.1);
        assert_eq!(nouveau.couleur, ancien.couleur);
    }

    /// Une ligne de bulletin : « Net à payer » à gauche, le montant « 389 250 » seul plus à droite.
    fn pdf_montant() -> Vec<u8> {
        use lopdf::dictionary;
        let mut document = Document::with_version("1.5");
        let police = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
        });
        let contenu =
            "BT /F1 12 Tf 72 700 Td (Net a payer :) Tj ET BT /F1 12 Tf 420 700 Td (389 250) Tj ET";
        let flux = document.add_object(Stream::new(Dictionary::new(), contenu.as_bytes().to_vec()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Contents" => flux,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => police } },
        });
        let arbre = document.add_object(dictionary! { "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1 });
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Parent", arbre);
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    #[test]
    fn garde_le_bord_droit_d_un_montant() {
        let source = pdf_montant();
        let mots = texte::mots(Arc::new(source.clone()), "essai.pdf", 0).unwrap();
        let (milliers, unites) = (
            mots.iter().find(|m| m.texte == "389").unwrap(),
            mots.iter().find(|m| m.texte == "250").unwrap(),
        );
        // Les deux mots du montant, choisis ensemble, deviennent « 1 389 250 », aligné à droite.
        let bord = unites.x + unites.longueur;
        let annotation = Annotation::Correction {
            page: 0,
            zone: Zone {
                x: milliers.x,
                y: milliers.y,
                largeur: bord - milliers.x,
                hauteur: milliers.taille,
            },
            x: milliers.x,
            fin: bord,
            ligne: milliers.y + 0.8 * milliers.taille,
            texte: "1 389 250".into(),
            taille: milliers.taille,
            famille: milliers.famille.clone(),
            gras: milliers.gras,
            italique: milliers.italique,
            couleur: milliers.couleur,
            droite: true,
        };
        let sortie = annote(&source, &[annotation]);
        let apres = texte::mots(Arc::new(sortie), "essai.pdf", 0).unwrap();
        let textes: Vec<&str> = apres.iter().map(|m| m.texte.as_str()).collect();
        assert_eq!(textes, vec!["Net", "a", "payer", ":", "1", "389", "250"]);
        let dernier = apres.last().unwrap();
        assert!(
            (dernier.x + dernier.longueur - bord).abs() < 0.5,
            "bord droit {} au lieu de {bord}",
            dernier.x + dernier.longueur
        );
    }

    #[test]
    fn le_correcteur_blanc_retire_et_recouvre() {
        let source = pdf_herite(1, "Effacer");
        let mots = texte::mots(Arc::new(source.clone()), "essai.pdf", 0).unwrap();
        let mot = &mots[0];
        let zone = Zone {
            x: mot.x - 2.0,
            y: mot.y - 2.0,
            largeur: mot.longueur + 4.0,
            hauteur: mot.taille + 4.0,
        };
        let sortie = annote(&source, &[Annotation::Blanc { page: 0, zone }]);
        let restants: Vec<String> = texte::mots(Arc::new(sortie.clone()), "essai.pdf", 0)
            .unwrap()
            .into_iter()
            .map(|m| m.texte)
            .collect();
        assert_eq!(
            restants,
            vec!["1".to_string()],
            "le mot sous le correcteur a disparu du fichier"
        );
        let (x, y) = (
            (mot.x + mot.longueur / 2.0) as u32,
            (mot.y + mot.taille / 2.0) as u32,
        );
        assert_eq!(pixel(&sortie, 0, (x, y)), [255, 255, 255]);
    }

    #[test]
    fn lit_les_annotations_envoyees_par_l_interface() {
        let json = r#"[
            {"sorte": "surlignage", "page": 0, "teinte": "jaune", "zones": [{"x": 1, "y": 2, "largeur": 3, "hauteur": 4}], "extrait": "le total"},
            {"sorte": "note", "page": 1, "x": 5, "y": 6, "texte": "Vu"},
            {"sorte": "texte", "page": 0, "x": 7, "y": 8, "texte": "Payé", "taille": 12, "teinte": "marine"},
            {"sorte": "image", "page": 2, "zone": {"x": 1, "y": 1, "largeur": 9, "hauteur": 9}, "chemin": "C:\\cachet.png"},
            {"sorte": "correction", "page": 3, "zone": {"x": 1, "y": 1, "largeur": 9, "hauteur": 9}, "x": 1, "fin": 10, "ligne": 8, "texte": "12", "taille": 9, "famille": "Times New Roman", "gras": false, "italique": false, "couleur": [0, 0, 0], "droite": true},
            {"sorte": "blanc", "page": 4, "zone": {"x": 1, "y": 1, "largeur": 9, "hauteur": 9}},
            {"sorte": "soulignage", "page": 5, "teinte": "rouge", "zones": [{"x": 1, "y": 2, "largeur": 3, "hauteur": 4}]},
            {"sorte": "barre", "page": 5, "teinte": "noir", "zones": [{"x": 1, "y": 2, "largeur": 3, "hauteur": 4}]},
            {"sorte": "forme", "page": 6, "forme": "fleche", "debut": {"x": 1, "y": 2}, "fin": {"x": 30, "y": 40}, "teinte": "marine", "epaisseur": 2},
            {"sorte": "dessin", "page": 6, "points": [{"x": 1, "y": 2}, {"x": 3, "y": 4}], "teinte": "rouge", "epaisseur": 1},
            {"sorte": "tampon", "page": 7, "zone": {"x": 1, "y": 1, "largeur": 110, "hauteur": 54}, "mot": "confidentiel", "date": null},
            {"sorte": "tampon", "page": 7, "zone": {"x": 1, "y": 1, "largeur": 110, "hauteur": 54}, "mot": "paye", "date": "25/11/2026"}
        ]"#;
        let lues: Vec<Annotation> = serde_json::from_str(json).unwrap();
        assert_eq!(
            lues.iter().map(Annotation::page).collect::<Vec<_>>(),
            vec![0, 1, 0, 2, 3, 4, 5, 5, 6, 6, 7, 7]
        );
        assert_eq!(
            lues[8],
            Annotation::Forme {
                page: 6,
                forme: Forme::Fleche,
                debut: Point { x: 1.0, y: 2.0 },
                fin: Point { x: 30.0, y: 40.0 },
                teinte: Teinte::Marine,
                epaisseur: 2.0
            }
        );
        assert!(
            matches!(&lues[11], Annotation::Tampon { mot: MotTampon::Paye, date: Some(date), .. } if date == "25/11/2026")
        );
        assert!(
            matches!(&lues[0], Annotation::Surlignage { extrait: Some(extrait), .. } if extrait == "le total")
        );
        assert!(matches!(
            &lues[6],
            Annotation::Soulignage { extrait: None, .. }
        ));
        assert_eq!(
            lues[2],
            Annotation::Texte {
                page: 0,
                x: 7.0,
                y: 8.0,
                texte: "Payé".into(),
                taille: 12.0,
                teinte: Teinte::Marine
            }
        );
    }

    fn sous_types(octets: &[u8], page: usize) -> Vec<String> {
        annotations_de(octets, page)
            .iter()
            .map(|a| {
                String::from_utf8_lossy(a.get(b"Subtype").unwrap().as_name().unwrap()).into_owned()
            })
            .collect()
    }

    fn rougeatre([r, v, b]: [u8; 3]) -> bool {
        r > 140 && v < 120 && b < 120
    }

    #[test]
    fn souligne_et_barre_les_mots() {
        let zone = Zone {
            x: 300.0,
            y: 300.0,
            largeur: 120.0,
            hauteur: 40.0,
        };
        let sortie = annote(
            &pdf_herite(1, "Bonjour"),
            &[
                Annotation::Soulignage {
                    page: 0,
                    teinte: Teinte::Rouge,
                    zones: vec![zone],
                    extrait: Some("Le délai de paiement".into()),
                },
                Annotation::Barre {
                    page: 0,
                    teinte: Teinte::Rouge,
                    zones: vec![zone],
                    extrait: Some("  ".into()),
                },
            ],
        );
        assert_eq!(sous_types(&sortie, 0), vec!["Underline", "StrikeOut"]);
        let annotations = annotations_de(&sortie, 0);
        // Le texte souligné, dans le commentaire (comme Acrobat) ; rien pour un extrait blanc.
        assert_eq!(
            lopdf::decode_text_string(annotations[0].get(b"Contents").unwrap()).unwrap(),
            "Le délai de paiement"
        );
        assert!(!annotations[1].has(b"Contents"));
        // Le soulignement à 0,9 de la hauteur (y = 336), la rature au milieu des lettres (y = 322).
        assert!(rougeatre(pixel(&sortie, 0, (360, 336))), "soulignement");
        assert!(rougeatre(pixel(&sortie, 0, (360, 322))), "rature");
        assert_eq!(
            pixel(&sortie, 0, (360, 306)),
            [255, 255, 255],
            "au-dessus, rien"
        );
    }

    #[test]
    fn trace_les_formes_et_la_fleche() {
        let forme = |forme, (x0, y0), (x1, y1)| Annotation::Forme {
            page: 0,
            forme,
            debut: Point { x: x0, y: y0 },
            fin: Point { x: x1, y: y1 },
            teinte: Teinte::Rouge,
            epaisseur: 4.0,
        };
        let sortie = annote(
            &pdf_herite(1, "Formes"),
            &[
                forme(Forme::Rectangle, (100.0, 100.0), (200.0, 160.0)),
                forme(Forme::Ellipse, (300.0, 100.0), (400.0, 160.0)),
                forme(Forme::Fleche, (100.0, 300.0), (300.0, 300.0)),
                forme(Forme::Ligne, (100.0, 400.0), (100.4, 400.3)),
            ],
        );
        assert_eq!(
            sous_types(&sortie, 0),
            vec!["Square", "Circle", "Line"],
            "une ligne de moins d'un point n'est pas gardée"
        );
        assert!(
            rougeatre(pixel(&sortie, 0, (100, 130))),
            "bord gauche du rectangle"
        );
        assert_eq!(
            pixel(&sortie, 0, (150, 130)),
            [255, 255, 255],
            "intérieur du rectangle"
        );
        assert!(
            rougeatre(pixel(&sortie, 0, (399, 130))),
            "bord droit de l'ellipse"
        );
        assert_eq!(
            pixel(&sortie, 0, (350, 130)),
            [255, 255, 255],
            "intérieur de l'ellipse"
        );
        assert!(rougeatre(pixel(&sortie, 0, (200, 300))), "la flèche");
        assert!(
            rougeatre(pixel(&sortie, 0, (292, 296))),
            "une branche de la pointe"
        );
        let fleche = &annotations_de(&sortie, 0)[2];
        let bouts = fleche.get(b"LE").unwrap().as_array().unwrap();
        assert_eq!(bouts[1].as_name().unwrap(), b"OpenArrow");
    }

    #[test]
    fn dessine_a_main_levee() {
        let points = [(100.0, 400.0), (150.0, 420.0), (200.0, 400.0)]
            .map(|(x, y)| Point { x, y })
            .to_vec();
        let sortie = annote(
            &pdf_herite(1, "Dessin"),
            &[Annotation::Dessin {
                page: 0,
                points,
                teinte: Teinte::Marine,
                epaisseur: 3.0,
            }],
        );
        assert_eq!(sous_types(&sortie, 0), vec!["Ink"]);
        let encre = &annotations_de(&sortie, 0)[0];
        let traits = encre.get(b"InkList").unwrap().as_array().unwrap();
        assert_eq!(traits[0].as_array().unwrap().len(), 6, "trois points");
        let [r, _, b] = pixel(&sortie, 0, (150, 420));
        assert!(b > r + 40, "bleu marine au milieu du trait, vu {r} … {b}");
    }

    #[test]
    fn signe_a_la_main_dans_la_zone_et_dans_la_page() {
        let source = pdf_herite(1, "Contrat");
        // Une boîte deux fois plus large que haute : un trait en zigzag, et un point en dessous.
        let trace = Trace {
            proportion: 2.0,
            traits: vec![
                vec![
                    Point { x: 0.05, y: 0.5 },
                    Point { x: 0.3, y: 0.2 },
                    Point { x: 0.6, y: 0.8 },
                    Point { x: 0.95, y: 0.5 },
                ],
                vec![Point { x: 0.5, y: 0.95 }],
            ],
            epaisseur: 0.06,
        };
        let zone = Zone {
            x: 300.0,
            y: 500.0,
            largeur: 200.0,
            hauteur: 100.0,
        };
        let sortie = annote(
            &source,
            &[Annotation::Signature {
                page: 0,
                zone,
                trace,
                teinte: Teinte::Marine,
                initiales: false,
            }],
        );
        // Le début du trait (à gauche, à mi-hauteur) : à l'encre bleu marine ; le coin : blanc.
        let [r, _, b] = pixel(&sortie, 0, (312, 550));
        assert!(r < 120 && b > r + 40, "encre bleu marine : {r} {b}");
        assert_eq!(pixel(&sortie, 0, (302, 502)), [255, 255, 255]);
        // Le point, en bas au milieu.
        let [r, _, b] = pixel(&sortie, 0, (400, 595));
        assert!(r < 120 && b > r + 40, "le point : {r} {b}");
        // Pas d'annotation : la signature fait partie de la page, comme une image posée.
        assert!(annotations_de(&sortie, 0).is_empty());
        let document = charger(&sortie, "essai.pdf").unwrap();
        let id = *document.get_pages().get(&1).unwrap();
        let contenu = String::from_utf8_lossy(
            &crate::pdf::contenu_page(&document, document.get_dictionary(id).unwrap()).unwrap(),
        )
        .into_owned();
        assert!(
            contenu.contains("1 J 1 j") && contenu.contains(" c\n"),
            "traits lissés, bouts ronds"
        );
    }

    #[test]
    fn sur_un_pdf_signe_pose_signature_texte_et_image_sans_changer_la_page() {
        let posees = [
            Annotation::Signature {
                page: 0,
                zone: Zone {
                    x: 300.0,
                    y: 350.0,
                    largeur: 200.0,
                    hauteur: 100.0,
                },
                trace: Trace {
                    proportion: 2.0,
                    traits: vec![vec![Point { x: 0.0, y: 0.5 }, Point { x: 1.0, y: 0.5 }]],
                    epaisseur: 0.08,
                },
                teinte: Teinte::Marine,
                initiales: false,
            },
            Annotation::Texte {
                page: 0,
                x: 60.0,
                y: 200.0,
                texte: "Lu et approuvé".into(),
                taille: 20.0,
                teinte: Teinte::Noir,
            },
            Annotation::Image {
                page: 0,
                zone: Zone {
                    x: 60.0,
                    y: 450.0,
                    largeur: 120.0,
                    hauteur: 60.0,
                },
                chemin: "cachet.png".into(),
            },
        ];
        for source in [pdf_herite(1, "Contrat"), page_tournee()] {
            let mut document = charger(&source, "essai.pdf").unwrap();
            let id = *document.get_pages().get(&1).unwrap();
            let contenu = |document: &Document| {
                crate::pdf::contenu_page(document, document.get_dictionary(id).unwrap()).unwrap()
            };
            let avant = contenu(&document);
            annoter_sur(&mut document, &posees, true);
            assert_eq!(
                contenu(&document),
                avant,
                "le contenu de la page ne change pas"
            );
            let sortie = ecrire_pdf(document).unwrap();
            assert_eq!(sous_types(&sortie, 0), vec!["Stamp"; 3]);
            let posees = annotations_de(&sortie, 0);
            let textes: Vec<String> = posees
                .iter()
                .map(|a| lopdf::decode_text_string(a.get(b"Contents").unwrap()).unwrap())
                .collect();
            assert_eq!(textes, ["Signature", "Lu et approuvé", "Image"]);
            for annotation in &posees {
                assert_eq!(annotation.get(b"F").unwrap().as_i64().unwrap(), 4 | 128);
            }
            // Chacune s'affiche à sa place, comme si elle était dans la page.
            let (largeur, _, pixels) =
                rendu::pixels_page(Arc::new(sortie.clone()), "essai.pdf", 0, 72).unwrap();
            let pixel = |x: u32, y: u32| {
                let i = ((y * largeur + x) * 3) as usize;
                [pixels[i], pixels[i + 1], pixels[i + 2]]
            };
            let [r, _, b] = pixel(400, 400);
            assert!(
                r < 120 && b > r + 40,
                "le trait, à l'encre bleu marine : {r} {b}"
            );
            let [r, _, b] = pixel(120, 480);
            assert!(b > 120 && r < 80, "le cachet bleu : {r} {b}");
            let encre = (200..224)
                .flat_map(|y| (60..220).map(move |x| (x, y)))
                .filter(|&(x, y)| pixel(x, y)[0] < 100)
                .count();
            assert!(encre > 100, "les lettres du texte : {encre} pixels foncés");
            assert_eq!(pixel(560, 300), [255, 255, 255]);
        }
    }

    #[test]
    fn pose_un_tampon_avec_la_date_meme_sur_une_page_tournee() {
        let zone = Zone {
            x: 60.0,
            y: 60.0,
            largeur: 200.0,
            hauteur: 70.0,
        };
        for source in [pdf_herite(1, "Tampon"), page_tournee()] {
            let sortie = annote(
                &source,
                &[Annotation::Tampon {
                    page: 0,
                    zone,
                    mot: MotTampon::Paye,
                    date: Some("25/11/2026".into()),
                }],
            );
            assert_eq!(sous_types(&sortie, 0), vec!["Stamp"]);
            let tampon = &annotations_de(&sortie, 0)[0];
            let contenu = lopdf::decode_text_string(tampon.get(b"Contents").unwrap()).unwrap();
            assert_eq!(contenu, "PAYÉ 25/11/2026");
            // Le cadre, à gauche de la zone affichée, est à l'encre bleue du tampon.
            let [r, _, b] = pixel(&sortie, 0, (61, 95));
            assert!(b > 100 && r < 90, "bord bleu attendu, vu {r} … {b}");
            // Les lettres, au milieu, aussi ; hors de la zone, rien.
            assert_eq!(pixel(&sortie, 0, (300, 95)), [255, 255, 255]);
        }
    }

    #[test]
    fn pose_un_lien_vers_une_page_un_site_ou_un_e_mail_meme_sur_une_page_tournee() {
        use crate::navigation::{Destination, navigation};
        let zone = Zone {
            x: 72.0,
            y: 100.0,
            largeur: 150.0,
            hauteur: 20.0,
        };
        let plus_bas = Zone { y: 200.0, ..zone };
        let encore_plus_bas = Zone { y: 300.0, ..zone };
        for source in [pdf_herite(2, "Sommaire"), page_tournee()] {
            let derniere = charger(&source, "essai.pdf").unwrap().get_pages().len() - 1;
            let sortie = annote(
                &source,
                &[
                    Annotation::Lien {
                        page: 0,
                        zone,
                        destination: Some(Destination {
                            page: derniere,
                            y: Some(50.0),
                        }),
                        adresse: None,
                    },
                    Annotation::Lien {
                        page: 0,
                        zone: plus_bas,
                        destination: None,
                        adresse: Some("https://www.sitech-global.com/fr".into()),
                    },
                    Annotation::Lien {
                        page: 0,
                        zone: encore_plus_bas,
                        destination: None,
                        adresse: Some("mailto:contact@exemple.com".into()),
                    },
                ],
            );
            assert_eq!(sous_types(&sortie, 0), vec!["Link", "Link", "Link"]);
            // Sans bordure, imprimable (PDF/A) ; relus à leur place, avec leur cible.
            let lien = &annotations_de(&sortie, 0)[0];
            let bordure: Vec<f32> = lien
                .get(b"Border")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|o| o.as_float().unwrap())
                .collect();
            assert_eq!(bordure, [0.0; 3]);
            assert_eq!(lien.get(b"F").unwrap().as_i64().unwrap(), 4);
            let liens = navigation(&charger(&sortie, "essai.pdf").unwrap())
                .liens
                .remove(0);
            let lus: Vec<_> = liens
                .iter()
                .map(|l| {
                    let arrondi = |v: f64| (v * 100.0).round() / 100.0;
                    let place = (
                        arrondi(l.x),
                        arrondi(l.y),
                        arrondi(l.largeur),
                        arrondi(l.hauteur),
                    );
                    (place, l.destination.clone(), l.adresse.clone())
                })
                .collect();
            assert_eq!(
                lus,
                vec![
                    (
                        (72.0, 100.0, 150.0, 20.0),
                        Some(Destination {
                            page: derniere,
                            y: Some(50.0)
                        }),
                        None
                    ),
                    (
                        (72.0, 200.0, 150.0, 20.0),
                        None,
                        Some("https://www.sitech-global.com/fr".to_string())
                    ),
                    (
                        (72.0, 300.0, 150.0, 20.0),
                        None,
                        Some("mailto:contact@exemple.com".to_string())
                    ),
                ]
            );
            // Rien n'est dessiné.
            assert_eq!(pixel(&sortie, 0, (73, 101)), [255, 255, 255]);
        }
        // Une adresse qui n'est ni une page web ni un e-mail : rien n'est enregistré.
        let mut document = charger(&pdf_herite(1, "Script"), "essai.pdf").unwrap();
        assert!(
            annoter(
                &mut document,
                &[Annotation::Lien {
                    page: 0,
                    zone,
                    destination: None,
                    adresse: Some("javascript:alert(1)".into()),
                }],
                |_| unreachable!(),
                false,
            )
            .is_err()
        );
    }

    /// Un PDF d'une page dont le texte (`contenu`, en /F1) est écrit dans une police incorporée :
    /// le programme d'Helvetica sous le nom « Essai », qui n'a que les lettres de `lettres` (les
    /// autres sans largeur, comme une police incorporée en partie).
    fn pdf_police_incorporee(contenu: &str, lettres: &str) -> Vec<u8> {
        use lopdf::dictionary;
        let mut document = Document::with_version("1.7");
        let (donnees, _) = hayro_font::StandardFont::Helvetica.get_font_data();
        let programme = document.add_object(Stream::new(
            dictionary! { "Subtype" => "Type1C" },
            (*donnees).as_ref().to_vec(),
        ));
        let descripteur = document.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => "ABCDEF+Essai", "Flags" => 32,
            "FontBBox" => vec![(-166).into(), (-225).into(), 1000.into(), 931.into()],
            "ItalicAngle" => 0, "Ascent" => 718, "Descent" => -207, "CapHeight" => 718,
            "StemV" => 88, "FontFile3" => programme,
        });
        let largeurs: Vec<Object> = (32u8..=255)
            .map(|code| {
                let presente = lettres.chars().any(|c| police::octet_winansi(c) == code);
                let largeur = police::largeur_standard("Helvetica", code).unwrap_or(556.0);
                Object::Real(if presente { largeur as f32 } else { 0.0 })
            })
            .collect();
        let police = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ABCDEF+Essai",
            "FirstChar" => 32, "LastChar" => 255, "Widths" => largeurs,
            "Encoding" => "WinAnsiEncoding", "FontDescriptor" => descripteur,
        });
        let flux = document.add_object(Stream::new(Dictionary::new(), contenu.as_bytes().to_vec()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Contents" => flux,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => police } },
        });
        let arbre = document.add_object(dictionary! {
            "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
        });
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Parent", arbre);
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// La police (/BaseFont) de chaque texte écrit dans le contenu de la page 1, dans l'ordre.
    fn polices_ecrites(octets: &[u8]) -> Vec<String> {
        let document = charger(octets, "essai.pdf").unwrap();
        let page = document.get_pages()[&1];
        let dictionnaire = document.get_dictionary(page).unwrap();
        let ressources = crate::pdf::dictionnaire(&document, dictionnaire, b"Resources").unwrap();
        let polices = crate::pdf::dictionnaire(&document, ressources, b"Font").unwrap();
        let contenu = crate::pdf::contenu_page(&document, dictionnaire).unwrap();
        let operations = lopdf::content::Content::decode(&contenu)
            .unwrap()
            .operations;
        operations
            .iter()
            .filter(|o| o.operator == "Tf")
            .map(|o| {
                let nom = o.operands[0].as_name().unwrap();
                let police = crate::geometrie::resoudre(&document, polices.get(nom).unwrap());
                let base = police.as_dict().unwrap().get(b"BaseFont").unwrap();
                String::from_utf8_lossy(base.as_name().unwrap()).into_owned()
            })
            .collect()
    }

    #[test]
    fn garde_la_police_d_origine_quand_elle_a_les_lettres() {
        let source = pdf_police_incorporee(
            "BT /F1 12 Tf 72 700 Td (Total 1250 EUR) Tj ET",
            "Total 0125EUR",
        );
        let (ancien, annotation) = correction(&source, "1250", "2105", false);
        let document = charger(&source, "essai.pdf").unwrap();
        let apercu = apercu_correction(&document, &annotation).unwrap();
        let police = apercu.police.expect("la police du document se lit");
        assert_eq!(police.nom, "Essai");
        assert!(police.lettres.contains('5') && !police.lettres.contains('9'));
        assert!(apercu.trace.is_some_and(|t| t.starts_with('M')));
        let sortie = annote(&source, &[annotation]);
        // Le nouveau texte désigne la police d'origine (le même objet), pas Helvetica.
        assert_eq!(
            polices_ecrites(&sortie),
            vec!["ABCDEF+Essai".to_string(), "ABCDEF+Essai".to_string()]
        );
        let mots = texte::mots(Arc::new(sortie), "essai.pdf", 0).unwrap();
        let nouveau = mots
            .iter()
            .find(|m| m.texte == "2105")
            .expect("le nouveau mot");
        assert!((nouveau.x - ancien.x).abs() < 0.01 && (nouveau.y - ancien.y).abs() < 0.01);
        assert_eq!(nouveau.famille, ancien.famille);
        assert!(
            (nouveau.longueur - ancien.longueur).abs() < 0.01,
            "mêmes chiffres, même largeur"
        );
    }

    #[test]
    fn passe_a_une_police_proche_s_il_manque_une_lettre() {
        let source =
            pdf_police_incorporee("BT /F1 12 Tf 72 700 Td (Total 1250) Tj ET", "Total 0125");
        let (_, annotation) = correction(&source, "1250", "1290", false);
        let document = charger(&source, "essai.pdf").unwrap();
        let apercu = apercu_correction(&document, &annotation).unwrap();
        assert_eq!(apercu.police.map(|p| p.nom), Some("Essai".to_string()));
        assert_eq!(apercu.trace, None, "pas de 9 dans la police du document");
        let sortie = annote(&source, &[annotation]);
        assert_eq!(
            polices_ecrites(&sortie),
            vec!["ABCDEF+Essai".to_string(), "Helvetica".to_string()]
        );
        let mots: Vec<String> = texte::mots(Arc::new(sortie), "essai.pdf", 0)
            .unwrap()
            .into_iter()
            .map(|m| m.texte)
            .collect();
        assert_eq!(mots, vec!["Total", "1290"]);
    }

    #[test]
    fn aligne_un_montant_a_droite_dans_la_police_d_origine() {
        let source =
            pdf_police_incorporee("BT /F1 12 Tf 400 700 Td (1 250,00) Tj ET", "0123456789 ,");
        let mots = texte::mots(Arc::new(source.clone()), "essai.pdf", 0).unwrap();
        let (milliers, unites) = (&mots[0], &mots[1]);
        let bord = unites.x + unites.longueur;
        let annotation = Annotation::Correction {
            page: 0,
            zone: Zone {
                x: milliers.x,
                y: milliers.y,
                largeur: bord - milliers.x,
                hauteur: milliers.taille,
            },
            x: milliers.x,
            fin: bord,
            ligne: milliers.y + 0.8 * milliers.taille,
            texte: "12 250,00".into(),
            taille: milliers.taille,
            famille: milliers.famille.clone(),
            gras: false,
            italique: false,
            couleur: [0, 0, 0],
            droite: true,
        };
        let sortie = annote(&source, &[annotation]);
        assert_eq!(polices_ecrites(&sortie).last().unwrap(), "ABCDEF+Essai");
        let apres = texte::mots(Arc::new(sortie), "essai.pdf", 0).unwrap();
        let textes: Vec<&str> = apres.iter().map(|m| m.texte.as_str()).collect();
        assert_eq!(textes, vec!["12", "250,00"]);
        let dernier = apres.last().unwrap();
        assert!(
            (dernier.x + dernier.longueur - bord).abs() < 0.01,
            "même bord droit"
        );
    }

    #[test]
    fn garde_l_espace_d_avant_qui_deborde_sur_le_mot() {
        // Texte justifié serré : l'espace après « aux » déborde d'un point sur « ajustements ».
        let source = pdf_police_incorporee(
            "BT /F1 9 Tf 72 700 Td [(aux ) 120 (ajustements)] TJ ET",
            "auxjstemn ",
        );
        let (ancien, annotation) = correction(&source, "ajustements", "ajustement", false);
        let sortie = annote(&source, &[annotation]);
        let mots = texte::mots(Arc::new(sortie.clone()), "essai.pdf", 0).unwrap();
        let textes: Vec<&str> = mots.iter().map(|m| m.texte.as_str()).collect();
        assert_eq!(
            textes,
            vec!["aux", "ajustement"],
            "l'espace dessinée sépare encore les mots"
        );
        assert!((mots[1].x - ancien.x).abs() < 0.01);
        assert!(
            texte::textes(Arc::new(sortie), "essai.pdf").unwrap()[0].contains("aux ajustement")
        );
    }

    #[test]
    fn reprend_l_espacement_des_lettres_d_origine() {
        // Lettres espacées d'un point (Tc), puis posées une à une avec un décalage (TJ).
        for contenu in [
            "BT /F1 10 Tf 1 Tc 72 700 Td (Durand) Tj ET",
            "BT /F1 10 Tf 72 700 Td [(D) -100 (u) -100 (r) -100 (a) -100 (n) -100 (d)] TJ ET",
        ] {
            let source = pdf_police_incorporee(contenu, "DurandMti");
            let (ancien, annotation) = correction(&source, "Durand", "Martin", false);
            let sortie = annote(&source, &[annotation]);
            let mots = texte::mots(Arc::new(sortie), "essai.pdf", 0).unwrap();
            let nouveau = mots.iter().find(|m| m.texte == "Martin").expect(contenu);
            // « Martin » sans espacement ferait 30,57 points : avec, cinq points de plus.
            let naturel = police::largeur("Martin", false, 10.0);
            assert!(
                (nouveau.longueur - naturel - 5.0).abs() < 0.01,
                "{contenu} : {} au lieu de {}",
                nouveau.longueur,
                naturel + 5.0
            );
            assert!((nouveau.x - ancien.x).abs() < 0.01);
        }
    }

    #[test]
    fn l_apercu_trace_le_mot_la_ou_il_sera_dessine() {
        let source = pdf_police_incorporee("BT /F1 30 Tf 100 600 Td (Total) Tj ET", "Total");
        let (ancien, annotation) = correction(&source, "Total", "lotTa", false);
        let document = charger(&source, "essai.pdf").unwrap();
        let trace = apercu_correction(&document, &annotation)
            .unwrap()
            .trace
            .unwrap();
        // La boîte du tracé, en points depuis le coin de la zone.
        let nombres: Vec<f64> = trace
            .split(|c: char| c.is_ascii_alphabetic() || c == ' ')
            .filter(|n| !n.is_empty())
            .map(|n| n.parse().unwrap())
            .collect();
        let (xs, ys): (Vec<f64>, Vec<f64>) = nombres.chunks(2).map(|p| (p[0], p[1])).unzip();
        let boite_trace = [
            xs.iter().cloned().fold(f64::MAX, f64::min),
            ys.iter().cloned().fold(f64::MAX, f64::min),
            xs.iter().cloned().fold(f64::MIN, f64::max),
            ys.iter().cloned().fold(f64::MIN, f64::max),
        ];
        // La boîte de l'encre du mot écrit, à 4 pixels par point.
        let sortie = annote(&source, &[annotation]);
        let (largeur, hauteur, pixels) =
            rendu::pixels_page(Arc::new(sortie), "essai.pdf", 0, 288).unwrap();
        let mut boite = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for y in 0..hauteur {
            for x in 0..largeur {
                let i = ((y * largeur + x) * 3) as usize;
                if pixels[i] < 128 {
                    let (px, py) = (f64::from(x) / 4.0 - ancien.x, f64::from(y) / 4.0 - ancien.y);
                    boite = [
                        boite[0].min(px),
                        boite[1].min(py),
                        boite[2].max(px + 0.25),
                        boite[3].max(py + 0.25),
                    ];
                }
            }
        }
        for (trace, encre) in boite_trace.iter().zip(boite) {
            assert!(
                (trace - encre).abs() < 0.6,
                "tracé {boite_trace:?}, encre {boite:?}"
            );
        }
    }

    /// Mots de la page 1 d'un PDF que l'on peut corriger : horizontaux, de deux lettres au moins.
    fn mots_a_corriger(octets: &[u8], nom: &str) -> Vec<texte::Mot> {
        texte::mots(Arc::new(octets.to_vec()), nom, 0)
            .unwrap_or_default()
            .into_iter()
            .filter(|m| m.sens == 0 && m.texte.chars().filter(|c| c.is_alphanumeric()).count() >= 2)
            .collect()
    }

    /// La correction du mot `mot` en `texte`, comme l'interface la construit.
    fn correction_de(mot: &texte::Mot, texte: &str) -> Annotation {
        Annotation::Correction {
            page: 0,
            zone: Zone {
                x: mot.x,
                y: mot.y,
                largeur: mot.longueur,
                hauteur: mot.taille,
            },
            x: mot.x,
            fin: mot.x + mot.longueur,
            ligne: mot.y + 0.8 * mot.taille,
            texte: texte.into(),
            taille: mot.taille,
            famille: mot.famille.clone(),
            gras: mot.gras,
            italique: mot.italique,
            couleur: mot.couleur,
            droite: false,
        }
    }

    /// Sur de vrais PDF (dossier `AUTOMAT_CORRECTION_CORPUS`) : des mots de la première page,
    /// réécrits avec leurs propres lettres dans l'ordre inverse, gardent leur police, leur place et
    /// leur taille ; avec une lettre que leur police n'a pas, ils passent à une police proche.
    #[test]
    #[ignore = "corpus de PDF réels, à lancer à la main"]
    fn corpus() {
        let dossier =
            std::env::var("AUTOMAT_CORRECTION_CORPUS").expect("AUTOMAT_CORRECTION_CORPUS");
        let mut fichiers: Vec<_> = std::fs::read_dir(&dossier)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")))
            .collect();
        fichiers.sort();
        let (mut gardes, mut proches, mut erreurs) = (0, 0, 0);
        for chemin in fichiers {
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            let octets = std::fs::read(&chemin).unwrap();
            let Ok(document) = charger(&octets, &nom) else {
                println!("{nom} : illisible");
                continue;
            };
            let mots = mots_a_corriger(&octets, &nom);
            let choisis: Vec<&texte::Mot> = mots
                .iter()
                .step_by((mots.len() / 6).max(1))
                .take(6)
                .collect();
            let mut corrections = Vec::new();
            let mut attendus = Vec::new();
            let mut lignes = Vec::new();
            for mot in &choisis {
                let inverse: String = mot.texte.chars().rev().collect();
                let correction = correction_de(mot, &inverse);
                let debut = std::time::Instant::now();
                let apercu = apercu_correction(&document, &correction).unwrap();
                let duree = debut.elapsed().as_millis();
                let absente = apercu_correction(&document, &correction_de(mot, "Ŵẞ")).unwrap();
                assert!(
                    absente.trace.is_none(),
                    "{nom} : « Ŵẞ » ne s'écrit pas dans la police du document"
                );
                match (&apercu.police, &apercu.trace) {
                    (Some(police), Some(_)) => {
                        gardes += 1;
                        lignes.push(format!(
                            "  « {} » → « {inverse} » : {} ({duree} ms)",
                            mot.texte, police.nom
                        ));
                        attendus.push(((*mot).clone(), inverse));
                    }
                    (Some(police), None) => {
                        proches += 1;
                        let manquantes: String = inverse
                            .chars()
                            .filter(|c| !c.is_whitespace() && !police.lettres.contains(*c))
                            .collect();
                        lignes.push(format!(
                            "  « {} » : {} n'a pas « {manquantes} » ({duree} ms)",
                            mot.texte, police.nom
                        ));
                    }
                    (None, _) => {
                        proches += 1;
                        lignes.push(format!(
                            "  « {} » : pas de police du document ({}) ({duree} ms)",
                            mot.texte, mot.famille
                        ));
                    }
                }
                corrections.push(correction);
            }
            let sortie = annote(&octets, &corrections);
            let apres = texte::mots(Arc::new(sortie), &nom, 0).unwrap();
            for (ancien, nouveau) in &attendus {
                let trouve = apres.iter().find(|m| {
                    &m.texte == nouveau
                        && (m.x - ancien.x).abs() < 1.0
                        && (m.y - ancien.y).abs() < 1.0
                });
                match trouve {
                    Some(m)
                        if m.famille == ancien.famille
                            && (m.taille - ancien.taille).abs() < 0.2 => {}
                    autre => {
                        erreurs += 1;
                        lignes.push(format!(
                            "  ERREUR « {nouveau} » : relu {:?}",
                            autre.map(|m| (&m.texte, m.x, m.y, &m.famille, m.taille))
                        ));
                    }
                }
            }
            println!("{nom} : {} mots", choisis.len());
            for ligne in lignes {
                println!("{ligne}");
            }
        }
        println!("police gardée : {gardes}, police proche : {proches}, erreurs : {erreurs}");
        assert_eq!(erreurs, 0);
    }
}
