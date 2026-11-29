//! Écrire un nouveau texte dans une police du PDF : la correction d'un mot garde ainsi la police
//! d'origine, quand elle a toutes les lettres du nouveau texte. La police est lue par hayro-font,
//! comme pour l'affichage : ses codes, ses glyphes, ses largeurs et leurs contours sont ceux que
//! le lecteur dessine. Les polices incorporées en partie (seulement les lettres du document) n'ont
//! que ces lettres-là.

use std::collections::{BTreeMap, HashMap, HashSet};

use hayro::hayro_interpret::InterpreterSettings;
use hayro_font::hayro_cmap::BfString;
use hayro_font::hayro_syntax::Pdf;
use hayro_font::hayro_syntax::object::{Dict, ObjectIdentifier};
use hayro_font::kurbo::{Affine, BezPath, PathEl};
use hayro_font::{Font, FontCache, FontGlyph, GlyphId};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};

use crate::contenu::police_nommee;
use crate::geometrie::resoudre;

/// Avance d'une espace que la police n'a pas, en millièmes de la taille : un quart de cadratin.
const ESPACE_PAR_DEFAUT: f64 = 250.0;
/// Profondeur des objets recopiés avec la police (descripteur, programme, codages…).
const PROFONDEUR_MAX: usize = 16;

/// Un caractère que la police sait écrire.
#[derive(Debug, Clone)]
struct Lettre {
    /// Son code dans la police (un ou deux octets).
    octets: Vec<u8>,
    /// Son avance dans le PDF, en millièmes de la taille.
    avance: f64,
    /// Contour de son glyphe (millièmes de la taille, y vers le haut), étirement du rendu compris :
    /// seulement pour les lettres dont on veut le tracé.
    contour: Option<BezPath>,
}

/// Une police du PDF, lue pour y écrire.
#[derive(Debug, Clone)]
pub(crate) struct PoliceOrigine {
    /// Son nom, comme un traitement de texte le donne (« Calibri », « Times New Roman »).
    pub nom: String,
    lettres: BTreeMap<char, Lettre>,
    /// Avance d'une espace qu'elle n'a pas (millièmes) : un décalage de cette largeur la remplace.
    espace: f64,
}

/// L'état du texte qui écrit : taille (Tf), échelle horizontale (Tz, 1 pour 100 %), espacement
/// des caractères (Tc) et des mots (Tw), élévation (Ts).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EtatTexte {
    pub taille: f64,
    pub echelle: f64,
    pub espacement: f64,
    pub espacement_mots: f64,
    pub elevation: f64,
}

/// Ce qui se pose, dans l'ordre : un glyphe, ou un décalage (une espace que la police n'a pas).
#[derive(Debug, Clone)]
enum Pose {
    Glyphe(Lettre),
    Decalage(f64),
}

/// Un texte écrit dans une police du PDF.
#[derive(Debug, Clone)]
pub(crate) struct Ecrit {
    poses: Vec<Pose>,
}

impl PoliceOrigine {
    /// Lit la police `objet` (la valeur d'une ressource /Font) pour y écrire ; `contours_pour` :
    /// les caractères dont on voudra le tracé. `None` si elle ne se prête pas à l'écriture : police
    /// Type 3 (des dessins), écriture verticale, police illisible.
    pub fn lire(document: &Document, objet: &Object, contours_pour: &str) -> Option<PoliceOrigine> {
        let dictionnaire = resoudre(document, objet).as_dict().ok()?;
        let nom_pdf = |cle: &[u8]| {
            dictionnaire
                .get(cle)
                .ok()
                .and_then(|n| resoudre(document, n).as_name().ok())
        };
        let composee = match nom_pdf(b"Subtype")? {
            b"Type0" => true,
            b"Type1" | b"MMType1" | b"TrueType" => false,
            _ => return None,
        };
        let nom = police_nommee(&String::from_utf8_lossy(
            nom_pdf(b"BaseFont").unwrap_or(b""),
        ))
        .famille;
        let (octets, numero) = pdf_de_police(document, objet)?;
        let pdf = Pdf::new(octets).ok()?;
        let dict: Dict<'_> = pdf.xref().get(ObjectIdentifier::new(numero, 0))?;
        let reglages = InterpreterSettings::default();
        let cache = FontCache::new();
        let police = cache.font(&dict, &reglages.font_resolver, &reglages.cmap_resolver)?;
        if !police.is_horizontal() {
            return None;
        }
        let voulues: HashSet<char> = contours_pour.chars().collect();
        let mut lettres = BTreeMap::new();
        for (code, octets) in codes(&police, composee) {
            let glyphe = police.map_code(code);
            if glyphe == GlyphId::NOTDEF {
                continue;
            }
            let FontGlyph::Outline(contour) = police.glyph(glyphe, code) else {
                return None;
            };
            let Some(BfString::Char(c)) = contour.as_unicode() else {
                continue;
            };
            if c == '\0' || c.is_control() || lettres.contains_key(&c) {
                continue;
            }
            // Une largeur nulle : le code est hors des largeurs du PDF (lettre absente du document).
            let avance = police.code_advance(code).x;
            if avance <= 0.0 {
                continue;
            }
            // Un glyphe sans contour : absent de la police incorporée en partie (sauf les espaces).
            let mut dessin = contour.outline();
            if dessin.is_empty() && !c.is_whitespace() {
                continue;
            }
            let contour = voulues.contains(&c).then(|| {
                dessin.apply_affine(Affine::scale_non_uniform(
                    police.glyph_stretch(glyphe, code),
                    1.0,
                ));
                dessin
            });
            lettres.insert(
                c,
                Lettre {
                    octets,
                    avance,
                    contour,
                },
            );
        }
        if lettres.is_empty() {
            return None;
        }
        // L'espace sans glyphe garde la largeur que le PDF lui donne, s'il en donne une.
        let espace = Some(police.code_advance(32).x)
            .filter(|largeur| !composee && *largeur > 0.0)
            .unwrap_or(ESPACE_PAR_DEFAUT);
        Some(PoliceOrigine {
            nom,
            lettres,
            espace,
        })
    }

    /// Les caractères qu'elle sait écrire, dans l'ordre (les espaces s'écrivent toujours).
    pub fn lettres(&self) -> String {
        self.lettres.keys().collect()
    }

    /// Le texte écrit dans cette police ; `None` s'il lui manque une lettre.
    pub fn ecrire(&self, texte: &str) -> Option<Ecrit> {
        let mut poses = Vec::new();
        for c in texte.chars() {
            match self.lettres.get(&c) {
                Some(lettre) => poses.push(Pose::Glyphe(lettre.clone())),
                // Une espace (insécable comprise) qu'elle n'a pas : son espace, ou un décalage.
                None if c.is_whitespace() => match self.lettres.get(&' ') {
                    Some(espace) => poses.push(Pose::Glyphe(espace.clone())),
                    None => poses.push(Pose::Decalage(self.espace)),
                },
                None => return None,
            }
        }
        Some(Ecrit { poses })
    }
}

impl Ecrit {
    /// Le tableau de l'opérateur TJ : les codes, et les décalages des espaces absentes.
    pub fn elements(&self) -> Vec<Object> {
        let mut elements = Vec::new();
        let mut morceau: Vec<u8> = Vec::new();
        for pose in &self.poses {
            match pose {
                Pose::Glyphe(lettre) => morceau.extend_from_slice(&lettre.octets),
                Pose::Decalage(largeur) => {
                    if !morceau.is_empty() {
                        elements.push(Object::String(
                            std::mem::take(&mut morceau),
                            StringFormat::Hexadecimal,
                        ));
                    }
                    elements.push(Object::Real(-*largeur as f32));
                }
            }
        }
        if !morceau.is_empty() {
            elements.push(Object::String(morceau, StringFormat::Hexadecimal));
        }
        elements
    }

    /// Les opérandes de TJ, écrits comme dans un contenu de page : « [<0041> -250 <0042>] ».
    pub fn operande(&self) -> String {
        let morceaux: Vec<String> = self
            .elements()
            .iter()
            .map(|element| match element {
                Object::String(octets, _) => {
                    let hexa: String = octets.iter().map(|o| format!("{o:02X}")).collect();
                    format!("<{hexa}>")
                }
                autre => format!("{:.1}", autre.as_float().unwrap_or(0.0)),
            })
            .collect();
        format!("[{}]", morceaux.join(" "))
    }

    /// Place de chaque glyphe dans le repère du texte : (début, fin de son dessin), puis l'avance
    /// totale.
    fn places(&self, etat: &EtatTexte) -> (Vec<(f64, f64)>, f64) {
        let mut x = 0.0;
        let mut places = Vec::new();
        for pose in &self.poses {
            match pose {
                Pose::Glyphe(lettre) => {
                    let largeur = lettre.avance / 1000.0 * etat.taille * etat.echelle;
                    places.push((x, x + largeur));
                    // Tw ne s'ajoute qu'à l'espace d'un octet (code 32).
                    let mots = if lettre.octets == b" " {
                        etat.espacement_mots
                    } else {
                        0.0
                    };
                    x += largeur + (etat.espacement + mots) * etat.echelle;
                }
                Pose::Decalage(largeur) => x += largeur / 1000.0 * etat.taille * etat.echelle,
            }
        }
        (places, x)
    }

    /// Largeur du texte dans le repère du texte, jusqu'au bout du dessin de son dernier glyphe
    /// (sans l'espacement qui le suit) : de quoi l'aligner à droite.
    pub fn largeur(&self, etat: &EtatTexte) -> f64 {
        let (places, avance) = self.places(etat);
        match self.poses.last() {
            Some(Pose::Glyphe(_)) => places.last().map_or(avance, |(_, fin)| *fin),
            _ => avance,
        }
    }

    /// Le dessin du texte dans le repère du texte (y vers le haut, origine au début de la ligne
    /// de base), tel que le lecteur le dessinera.
    pub fn contour(&self, etat: &EtatTexte) -> BezPath {
        let (places, _) = self.places(etat);
        let mut dessin = BezPath::new();
        let glyphes = self.poses.iter().filter_map(|pose| match pose {
            Pose::Glyphe(lettre) => Some(lettre),
            Pose::Decalage(_) => None,
        });
        for (lettre, (debut, _)) in glyphes.zip(places) {
            if let Some(contour) = &lettre.contour {
                let mut place = contour.clone();
                place.apply_affine(Affine::new([
                    etat.taille * etat.echelle / 1000.0,
                    0.0,
                    0.0,
                    etat.taille / 1000.0,
                    debut,
                    etat.elevation,
                ]));
                dessin.extend(place.elements().iter().copied());
            }
        }
        dessin
    }
}

/// Un tracé SVG (« M 1.00 2.00 L … Z »), au centième de point.
pub(crate) fn svg(dessin: &BezPath) -> String {
    let mut trace = String::new();
    for element in dessin.elements() {
        let morceau = match *element {
            PathEl::MoveTo(p) => format!("M{:.2} {:.2}", p.x, p.y),
            PathEl::LineTo(p) => format!("L{:.2} {:.2}", p.x, p.y),
            PathEl::QuadTo(a, p) => format!("Q{:.2} {:.2} {:.2} {:.2}", a.x, a.y, p.x, p.y),
            PathEl::CurveTo(a, b, p) => format!(
                "C{:.2} {:.2} {:.2} {:.2} {:.2} {:.2}",
                a.x, a.y, b.x, b.y, p.x, p.y
            ),
            PathEl::ClosePath => "Z".to_string(),
        };
        trace.push_str(&morceau);
    }
    trace
}

/// Les codes de la police et leurs octets : les 256 d'une police simple ; ceux d'un ou deux
/// octets que le codage d'une police composée reconnaît.
fn codes(police: &Font<'_>, composee: bool) -> Vec<(u32, Vec<u8>)> {
    if !composee {
        return (0..=255u8).map(|o| (u32::from(o), vec![o])).collect();
    }
    let mut codes = Vec::new();
    for premier in 0..=255u8 {
        if premier != 0 && police.read_code(&[premier], 0) == (u32::from(premier), 1) {
            codes.push((u32::from(premier), vec![premier]));
            continue;
        }
        for second in 0..=255u8 {
            let code = (u32::from(premier) << 8) | u32::from(second);
            if police.read_code(&[premier, second], 0) == (code, 2) {
                codes.push((code, vec![premier, second]));
            }
        }
    }
    codes
}

/// Un PDF qui ne contient que la police (et ce qu'elle désigne : descripteur, programme,
/// codages…), pour la lire avec hayro-font ; et le numéro de son objet.
fn pdf_de_police(document: &Document, objet: &Object) -> Option<(Vec<u8>, u32)> {
    let mut copie = Document::with_version("1.7");
    let mut faites = HashMap::new();
    let police = match recopier(document, &mut copie, &mut faites, objet, 0)? {
        Object::Reference(id) => id,
        directe => copie.add_object(directe),
    };
    let pages = copie.new_object_id();
    let page = copie.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F" => police } },
    });
    copie.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
        }),
    );
    let catalogue = copie.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    copie.trailer.set("Root", catalogue);
    let mut octets = Vec::new();
    copie.save_to(&mut octets).ok()?;
    Some((octets, police.0))
}

/// Recopie un objet dans `copie`, avec les objets qu'il désigne (chacun une fois).
fn recopier(
    document: &Document,
    copie: &mut Document,
    faites: &mut HashMap<ObjectId, ObjectId>,
    objet: &Object,
    profondeur: usize,
) -> Option<Object> {
    if profondeur > PROFONDEUR_MAX {
        return None;
    }
    let dictionnaire = |copie: &mut Document,
                        faites: &mut HashMap<ObjectId, ObjectId>,
                        source: &Dictionary|
     -> Option<Dictionary> {
        let mut recopie = Dictionary::new();
        for (cle, valeur) in source.iter() {
            recopie.set(
                cle.clone(),
                recopier(document, copie, faites, valeur, profondeur + 1)?,
            );
        }
        Some(recopie)
    };
    Some(match objet {
        Object::Reference(id) => {
            if let Some(recopie) = faites.get(id) {
                return Some(Object::Reference(*recopie));
            }
            let nouvel = copie.new_object_id();
            faites.insert(*id, nouvel);
            let cible = document.get_object(*id).unwrap_or(&Object::Null);
            let recopie = recopier(document, copie, faites, cible, profondeur + 1)?;
            copie.objects.insert(nouvel, recopie);
            Object::Reference(nouvel)
        }
        Object::Array(elements) => Object::Array(
            elements
                .iter()
                .map(|e| recopier(document, copie, faites, e, profondeur + 1))
                .collect::<Option<_>>()?,
        ),
        Object::Dictionary(source) => Object::Dictionary(dictionnaire(copie, faites, source)?),
        Object::Stream(flux) => {
            let dict = dictionnaire(copie, faites, &flux.dict)?;
            Object::Stream(Stream::new(dict, flux.content.clone()).with_compression(false))
        }
        autre => autre.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un document avec une seule police, Helvetica non incorporée, dans le codage donné.
    fn document_helvetica(codage: Option<&str>) -> (Document, Object) {
        let mut document = Document::with_version("1.7");
        let mut police = dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        };
        if let Some(codage) = codage {
            police.set("Encoding", Object::Name(codage.as_bytes().to_vec()));
        }
        let id = document.add_object(police);
        (document, Object::Reference(id))
    }

    #[test]
    fn ecrit_dans_une_police_standard_avec_son_codage() {
        let (document, police) = document_helvetica(Some("WinAnsiEncoding"));
        let lue = PoliceOrigine::lire(&document, &police, "Payé").expect("Helvetica se lit");
        assert_eq!(lue.nom, "Arial");
        assert!(lue.lettres().contains('é') && lue.lettres().contains('€'));
        let ecrit = lue.ecrire("Payé 12").unwrap();
        assert_eq!(ecrit.operande(), "[<506179E9203132>]");
        // P 667 + a 556 + y 500 + é 556 + espace 278 + 1 556 + 2 556, à 10 points.
        let etat = EtatTexte {
            taille: 10.0,
            echelle: 1.0,
            espacement: 0.0,
            espacement_mots: 0.0,
            elevation: 0.0,
        };
        assert!((ecrit.largeur(&etat) - 36.69).abs() < 1e-6);
        // Le tracé n'a que les lettres demandées, dans la boîte du texte.
        let dessin = ecrit.contour(&etat);
        assert!(!dessin.is_empty());
        let boite = hayro_font::kurbo::Shape::bounding_box(&dessin);
        assert!(
            boite.x0 >= 0.0 && boite.x1 < 26.0 && boite.y1 < 10.0,
            "{boite:?}"
        );
    }

    #[test]
    fn une_lettre_absente_du_codage_empeche_d_ecrire() {
        // Sans /Encoding, Helvetica a le codage standard d'Adobe : pas de lettres accentuées.
        let (document, police) = document_helvetica(None);
        let lue = PoliceOrigine::lire(&document, &police, "").unwrap();
        assert!(lue.ecrire("Paye").is_some());
        assert!(lue.ecrire("Payé").is_none());
        assert!(!lue.lettres().contains('é'));
    }

    #[test]
    fn remplace_une_espace_absente_par_un_decalage() {
        let (document, police) = document_helvetica(Some("WinAnsiEncoding"));
        let mut lue = PoliceOrigine::lire(&document, &police, "").unwrap();
        lue.lettres.remove(&' ');
        let ecrit = lue.ecrire("1 2").unwrap();
        // La largeur de l'espace dans le PDF (Helvetica : 278 millièmes).
        assert_eq!(ecrit.operande(), "[<31> -278.0 <32>]");
        assert!(lue.ecrire("1\u{a0}2").is_some(), "l'insécable aussi");
    }

    #[test]
    fn refuse_une_police_type3() {
        let mut document = Document::with_version("1.7");
        let id = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type3",
            "FontMatrix" => vec![0.001.into(), 0.into(), 0.into(), 0.001.into(), 0.into(), 0.into()],
        });
        assert!(PoliceOrigine::lire(&document, &Object::Reference(id), "").is_none());
    }
}
