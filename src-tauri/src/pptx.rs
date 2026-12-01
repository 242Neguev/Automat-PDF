//! Écriture d'une présentation PowerPoint (.pptx) : des diapositives faites d'un fond (une image
//! étirée sur toute la diapositive), d'images posées à leur place et de zones de texte modifiables.
//! Le fichier est une archive ZIP de fichiers XML (Office Open XML), lue par PowerPoint comme par
//! Keynote, LibreOffice et Google Slides.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::sync::Arc;

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::docx::{Alignement, Element, Format, Style, echapper};
use crate::erreur::Erreur;

/// Plus petit et plus grand côté d'une diapositive acceptés par PowerPoint, en points (1 et 56
/// pouces).
pub const COTE_MIN: f64 = 72.0;
pub const COTE_MAX: f64 = 4032.0;

/// Une zone de texte ; positions et longueurs en points, depuis le coin haut gauche de la
/// diapositive (zone non tournée : la rotation se fait autour de son centre).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ZoneTexte {
    pub gauche: f64,
    pub haut: f64,
    pub largeur: f64,
    pub hauteur: f64,
    /// Rotation, en quarts de tour dans le sens des aiguilles d'une montre.
    pub quarts: u8,
    /// Le texte passe à la ligne au bord droit de la zone ; sinon, il tient sur une seule ligne.
    pub a_la_ligne: bool,
    pub alignement: Alignement,
    /// Retrait des lignes, depuis le bord gauche de la zone.
    pub retrait: f64,
    /// Décalage de la première ligne par rapport au retrait (négatif : vers la gauche).
    pub premiere_ligne: f64,
    /// Hauteur exacte de chaque ligne.
    pub interligne: f64,
    pub elements: Vec<Element>,
}

/// Une image posée ; `rognage` : la part cachée de chacun de ses bords (gauche, haut, droite,
/// bas), en fractions de l'image. Sa place est celle de l'image non tournée : la rotation se fait
/// autour de son centre, après le retournement.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ImagePosee {
    /// Rang de l'image dans `Presentation::images`.
    pub image: usize,
    pub gauche: f64,
    pub haut: f64,
    pub largeur: f64,
    pub hauteur: f64,
    pub rognage: [f64; 4],
    /// Rotation, en degrés dans le sens des aiguilles d'une montre.
    pub rotation: f64,
    /// Retournée de gauche à droite.
    pub miroir: bool,
}

/// Ce qui est posé sur une diapositive.
#[derive(Debug, Clone, PartialEq)]
pub enum Forme {
    Image(ImagePosee),
    Texte(ZoneTexte),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Diapositive {
    /// Image de fond, étirée sur toute la diapositive (rang dans `Presentation::images`).
    pub fond: Option<usize>,
    /// Ses formes, de l'arrière vers l'avant.
    pub formes: Vec<Forme>,
}

/// Une présentation ; ses diapositives ont toutes le même format (points).
#[derive(Debug, Clone, Default)]
pub struct Presentation {
    pub titre: String,
    pub largeur: f64,
    pub hauteur: f64,
    pub diapositives: Vec<Diapositive>,
    /// Images de la présentation, référencées par leur rang.
    pub images: Vec<(Arc<Vec<u8>>, Format)>,
}

const ESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPE_RELATION: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const EN_TETE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const TYPE_PRESENTATION: &str = "application/vnd.openxmlformats-officedocument.presentationml";
/// Racine commune des formes d'une diapositive, d'un masque et d'une disposition.
const RACINE: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;

/// Points en EMU (12 700 par point).
fn emu(points: f64) -> i64 {
    (points * 12700.0).round() as i64
}

/// Côté de la diapositive, en EMU, dans les limites de PowerPoint.
fn cote(points: f64) -> i64 {
    emu(points.clamp(COTE_MIN, COTE_MAX))
}

/// Un morceau de texte et sa mise en forme. Une tabulation reste un caractère de tabulation.
fn ecrire_morceau(xml: &mut String, texte: &str, style: &Style) {
    let taille = (style.taille * 100.0).round().clamp(100.0, 400_000.0) as i64;
    let _ = write!(xml, r#"<a:r><a:rPr sz="{taille}""#);
    if style.gras {
        xml.push_str(r#" b="1""#);
    }
    if style.italique {
        xml.push_str(r#" i="1""#);
    }
    let [rouge, vert, bleu] = style.couleur;
    let famille = echapper(&style.famille);
    let texte = if texte == "\t" {
        "\t".to_string()
    } else {
        echapper(texte)
    };
    let _ = write!(
        xml,
        r#" dirty="0"><a:solidFill><a:srgbClr val="{rouge:02X}{vert:02X}{bleu:02X}"/></a:solidFill><a:latin typeface="{famille}"/><a:cs typeface="{famille}"/></a:rPr><a:t>{texte}</a:t></a:r>"#
    );
}

/// Le paragraphe d'une zone : alignement, retraits, hauteur exacte des lignes, sans espace avant
/// ni après, sans puce automatique (une puce du PDF reste un caractère du texte).
fn ecrire_paragraphe(xml: &mut String, zone: &ZoneTexte) {
    let alignement = match zone.alignement {
        Alignement::Gauche => "l",
        Alignement::Centre => "ctr",
        Alignement::Droite => "r",
        Alignement::Justifie => "just",
    };
    let retrait = emu(zone.retrait.max(0.0)).min(51_206_400);
    let premiere = emu(zone.premiere_ligne).clamp(-51_206_400, 51_206_400);
    let interligne = (zone.interligne * 100.0).round().clamp(0.0, 158_400.0) as i64;
    let _ = write!(
        xml,
        r#"<a:p><a:pPr marL="{retrait}" indent="{premiere}" algn="{alignement}"><a:lnSpc><a:spcPts val="{interligne}"/></a:lnSpc><a:spcBef><a:spcPts val="0"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft><a:buNone/>"#
    );
    // Une tabulation après une puce mène au retrait des lignes.
    if retrait > 0 && zone.elements.contains(&Element::Tabulation) {
        let _ = write!(
            xml,
            r#"<a:tabLst><a:tab pos="{retrait}" algn="l"/></a:tabLst>"#
        );
    }
    xml.push_str("</a:pPr>");
    let mut dernier: Option<&Style> = None;
    for element in &zone.elements {
        match element {
            Element::Texte(texte, style) => {
                ecrire_morceau(xml, texte, style);
                dernier = Some(style);
            }
            Element::Tabulation => {
                let style = dernier
                    .or_else(|| {
                        zone.elements.iter().find_map(|element| match element {
                            Element::Texte(_, style) => Some(style),
                            Element::Tabulation => None,
                        })
                    })
                    .cloned()
                    .unwrap_or(Style {
                        famille: "Arial".into(),
                        taille: 18.0,
                        gras: false,
                        italique: false,
                        couleur: [0, 0, 0],
                    });
                ecrire_morceau(xml, "\t", &style);
            }
        }
    }
    let taille = dernier.map_or(1800, |style| {
        (style.taille * 100.0).round().clamp(100.0, 400_000.0) as i64
    });
    let _ = write!(xml, r#"<a:endParaRPr sz="{taille}" dirty="0"/></a:p>"#);
}

/// Une zone de texte, sans marges intérieures : le texte est là où il était.
fn ecrire_zone(xml: &mut String, zone: &ZoneTexte, id: usize) {
    let rotation = match zone.quarts % 4 {
        0 => String::new(),
        quarts => format!(r#" rot="{}""#, i64::from(quarts) * 5_400_000),
    };
    let (x, y) = (emu(zone.gauche), emu(zone.haut));
    let (cx, cy) = (emu(zone.largeur).max(1), emu(zone.hauteur).max(1));
    let retour = if zone.a_la_ligne { "square" } else { "none" };
    let _ = write!(
        xml,
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Zone de texte {id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{rotation}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/></p:spPr><p:txBody><a:bodyPr wrap="{retour}" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:spAutoFit/></a:bodyPr><a:lstStyle/>"#
    );
    ecrire_paragraphe(xml, zone);
    xml.push_str("</p:txBody></p:sp>");
}

/// Une image posée, rognée comme sur la page.
fn ecrire_image(xml: &mut String, image: &ImagePosee, relation: &str, id: usize) {
    let (x, y) = (emu(image.gauche), emu(image.haut));
    let (cx, cy) = (emu(image.largeur).max(1), emu(image.hauteur).max(1));
    let rognage = if image.rognage.iter().any(|part| *part > 0.0005) {
        let [gauche, haut, droite, bas] = image
            .rognage
            .map(|part| (part.clamp(0.0, 1.0) * 100_000.0).round() as i64);
        format!(r#"<a:srcRect l="{gauche}" t="{haut}" r="{droite}" b="{bas}"/>"#)
    } else {
        String::new()
    };
    let mut tourne = String::new();
    let rotation = (image.rotation * 60_000.0).round().rem_euclid(21_600_000.0) as i64;
    if rotation != 0 {
        let _ = write!(tourne, r#" rot="{rotation}""#);
    }
    if image.miroir {
        tourne.push_str(r#" flipH="1""#);
    }
    let _ = write!(
        xml,
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Image {id}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{relation}"/>{rognage}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm{tourne}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    );
}

/// Les images d'une diapositive et leurs relations (« rId2 »…) ; « rId1 » est sa disposition.
fn relations_images(diapositive: &Diapositive) -> Vec<usize> {
    let mut images = Vec::new();
    let mut ajouter = |image: usize| {
        if !images.contains(&image) {
            images.push(image);
        }
    };
    if let Some(fond) = diapositive.fond {
        ajouter(fond);
    }
    for forme in &diapositive.formes {
        if let Forme::Image(image) = forme {
            ajouter(image.image);
        }
    }
    images
}

fn diapositive_xml(diapositive: &Diapositive) -> String {
    let images = relations_images(diapositive);
    let relation = |image: usize| {
        let rang = images.iter().position(|&autre| autre == image).unwrap_or(0);
        format!("rId{}", rang + 2)
    };
    let mut xml = format!(r#"{EN_TETE}<p:sld {ESPACES}><p:cSld>"#);
    if let Some(fond) = diapositive.fond {
        let _ = write!(
            xml,
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="{}"/><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>"#,
            relation(fond)
        );
    }
    let _ = write!(xml, "<p:spTree>{RACINE}");
    for (rang, forme) in diapositive.formes.iter().enumerate() {
        let id = rang + 2;
        match forme {
            Forme::Image(image) => ecrire_image(&mut xml, image, &relation(image.image), id),
            Forme::Texte(zone) => ecrire_zone(&mut xml, zone, id),
        }
    }
    xml.push_str(r#"</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"#);
    xml
}

fn relations_diapositive(diapositive: &Diapositive, presentation: &Presentation) -> String {
    let mut xml = format!(
        r#"{EN_TETE}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{TYPE_RELATION}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>"#
    );
    for (rang, image) in relations_images(diapositive).into_iter().enumerate() {
        let extension = presentation
            .images
            .get(image)
            .map_or("png", |(_, format)| extension(*format));
        let _ = write!(
            xml,
            r#"<Relationship Id="rId{}" Type="{TYPE_RELATION}/image" Target="../media/image{}.{extension}"/>"#,
            rang + 2,
            image + 1
        );
    }
    xml.push_str("</Relationships>");
    xml
}

fn extension(format: Format) -> &'static str {
    match format {
        Format::Png => "png",
        Format::Jpeg => "jpeg",
    }
}

fn presentation_xml(presentation: &Presentation) -> String {
    let mut xml = format!(
        r#"{EN_TETE}<p:presentation {ESPACES} saveSubsetFonts="1"><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>"#
    );
    for rang in 0..presentation.diapositives.len() {
        let _ = write!(
            xml,
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            256 + rang,
            rang + 6
        );
    }
    let _ = write!(
        xml,
        r#"</p:sldIdLst><p:sldSz cx="{}" cy="{}"/><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle><a:defPPr><a:defRPr/></a:defPPr><a:lvl1pPr marL="0" algn="l" rtl="0"><a:defRPr sz="1800" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+mn-lt"/><a:ea typeface="+mn-ea"/><a:cs typeface="+mn-cs"/></a:defRPr></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#,
        cote(presentation.largeur),
        cote(presentation.hauteur)
    );
    xml
}

fn relations_presentation(presentation: &Presentation) -> String {
    let mut xml = format!(
        r#"{EN_TETE}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{TYPE_RELATION}/slideMaster" Target="slideMasters/slideMaster1.xml"/><Relationship Id="rId2" Type="{TYPE_RELATION}/theme" Target="theme/theme1.xml"/><Relationship Id="rId3" Type="{TYPE_RELATION}/presProps" Target="presProps.xml"/><Relationship Id="rId4" Type="{TYPE_RELATION}/viewProps" Target="viewProps.xml"/><Relationship Id="rId5" Type="{TYPE_RELATION}/tableStyles" Target="tableStyles.xml"/>"#
    );
    for rang in 0..presentation.diapositives.len() {
        let _ = write!(
            xml,
            r#"<Relationship Id="rId{}" Type="{TYPE_RELATION}/slide" Target="slides/slide{}.xml"/>"#,
            rang + 6,
            rang + 1
        );
    }
    xml.push_str("</Relationships>");
    xml
}

/// Le masque des diapositives : fond blanc, texte noir, une seule disposition (vide).
fn masque_xml() -> String {
    let style = |taille: u32, police: &str| {
        format!(
            r#"<a:lvl1pPr marL="0" indent="0" algn="l"><a:buNone/><a:defRPr sz="{taille}" kern="1200"><a:solidFill><a:schemeClr val="tx1"/></a:solidFill><a:latin typeface="+{police}-lt"/><a:ea typeface="+{police}-ea"/><a:cs typeface="+{police}-cs"/></a:defRPr></a:lvl1pPr>"#
        )
    };
    format!(
        r#"{EN_TETE}<p:sldMaster {ESPACES}><p:cSld><p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg><p:spTree>{RACINE}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle><a:defPPr><a:defRPr/></a:defPPr>{}</p:otherStyle></p:txStyles></p:sldMaster>"#,
        style(4400, "mj"),
        style(1800, "mn"),
        style(1800, "mn")
    )
}

fn relations_masque() -> String {
    format!(
        r#"{EN_TETE}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{TYPE_RELATION}/slideLayout" Target="../slideLayouts/slideLayout1.xml"/><Relationship Id="rId2" Type="{TYPE_RELATION}/theme" Target="../theme/theme1.xml"/></Relationships>"#
    )
}

fn disposition_xml() -> String {
    format!(
        r#"{EN_TETE}<p:sldLayout {ESPACES} type="blank" preserve="1"><p:cSld name="Vide"><p:spTree>{RACINE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"#
    )
}

fn relations_disposition() -> String {
    format!(
        r#"{EN_TETE}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{TYPE_RELATION}/slideMaster" Target="../slideMasters/slideMaster1.xml"/></Relationships>"#
    )
}

/// Le thème : les couleurs et les polices (Calibri) d'Office.
fn theme_xml() -> String {
    let couleur =
        |nom: &str, valeur: &str| format!(r#"<a:{nom}><a:srgbClr val="{valeur}"/></a:{nom}>"#);
    let remplissages = r#"<a:solidFill><a:schemeClr val="phClr"/></a:solidFill>"#.repeat(3);
    let traits: String = [6350, 12700, 19050]
        .iter()
        .map(|largeur| {
            format!(
                r#"<a:ln w="{largeur}"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln>"#
            )
        })
        .collect();
    let effets = "<a:effectStyle><a:effectLst/></a:effectStyle>".repeat(3);
    format!(
        r#"{EN_TETE}<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Office"><a:themeElements><a:clrScheme name="Office"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>{}{}{}{}{}{}{}{}{}{}</a:clrScheme><a:fontScheme name="Office"><a:majorFont><a:latin typeface="Calibri Light"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/></a:minorFont></a:fontScheme><a:fmtScheme name="Office"><a:fillStyleLst>{remplissages}</a:fillStyleLst><a:lnStyleLst>{traits}</a:lnStyleLst><a:effectStyleLst>{effets}</a:effectStyleLst><a:bgFillStyleLst>{remplissages}</a:bgFillStyleLst></a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#,
        couleur("dk2", "44546A"),
        couleur("lt2", "E7E6E6"),
        couleur("accent1", "4472C4"),
        couleur("accent2", "ED7D31"),
        couleur("accent3", "A5A5A5"),
        couleur("accent4", "FFC000"),
        couleur("accent5", "5B9BD5"),
        couleur("accent6", "70AD47"),
        couleur("hlink", "0563C1"),
        couleur("folHlink", "954F72"),
    )
}

fn types_xml(presentation: &Presentation) -> String {
    let mut xml = format!(
        r#"{EN_TETE}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Default Extension="jpeg" ContentType="image/jpeg"/><Override PartName="/ppt/presentation.xml" ContentType="{TYPE_PRESENTATION}.presentation.main+xml"/><Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="{TYPE_PRESENTATION}.slideMaster+xml"/><Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="{TYPE_PRESENTATION}.slideLayout+xml"/><Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/><Override PartName="/ppt/presProps.xml" ContentType="{TYPE_PRESENTATION}.presProps+xml"/><Override PartName="/ppt/viewProps.xml" ContentType="{TYPE_PRESENTATION}.viewProps+xml"/><Override PartName="/ppt/tableStyles.xml" ContentType="{TYPE_PRESENTATION}.tableStyles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/>"#
    );
    for rang in 0..presentation.diapositives.len() {
        let _ = write!(
            xml,
            r#"<Override PartName="/ppt/slides/slide{}.xml" ContentType="{TYPE_PRESENTATION}.slide+xml"/>"#,
            rang + 1
        );
    }
    xml.push_str("</Types>");
    xml
}

fn relations_paquet() -> String {
    format!(
        r#"{EN_TETE}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{TYPE_RELATION}/officeDocument" Target="ppt/presentation.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="{TYPE_RELATION}/extended-properties" Target="docProps/app.xml"/></Relationships>"#
    )
}

fn proprietes_xml(titre: &str) -> String {
    format!(
        r#"{EN_TETE}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title></cp:coreProperties>"#,
        echapper(titre)
    )
}

fn application_xml() -> String {
    format!(
        r#"{EN_TETE}<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>Automat-PDF</Application></Properties>"#
    )
}

/// La présentation PowerPoint, prête à être enregistrée.
pub fn ecrire(presentation: &Presentation) -> Result<Vec<u8>, Erreur> {
    let echec = |erreur: zip::result::ZipError| {
        Erreur::simple(format!(
            "La présentation PowerPoint n'a pas pu être écrite : {erreur}"
        ))
    };
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let compresse = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // Les images sont déjà compressées : elles sont rangées telles quelles.
    let telles_quelles = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut parties = vec![
        ("[Content_Types].xml".to_string(), types_xml(presentation)),
        ("_rels/.rels".to_string(), relations_paquet()),
        (
            "docProps/core.xml".to_string(),
            proprietes_xml(&presentation.titre),
        ),
        ("docProps/app.xml".to_string(), application_xml()),
        (
            "ppt/presentation.xml".to_string(),
            presentation_xml(presentation),
        ),
        (
            "ppt/_rels/presentation.xml.rels".to_string(),
            relations_presentation(presentation),
        ),
        (
            "ppt/slideMasters/slideMaster1.xml".to_string(),
            masque_xml(),
        ),
        (
            "ppt/slideMasters/_rels/slideMaster1.xml.rels".to_string(),
            relations_masque(),
        ),
        (
            "ppt/slideLayouts/slideLayout1.xml".to_string(),
            disposition_xml(),
        ),
        (
            "ppt/slideLayouts/_rels/slideLayout1.xml.rels".to_string(),
            relations_disposition(),
        ),
        ("ppt/theme/theme1.xml".to_string(), theme_xml()),
        (
            "ppt/presProps.xml".to_string(),
            format!("{EN_TETE}<p:presentationPr {ESPACES}/>"),
        ),
        (
            "ppt/viewProps.xml".to_string(),
            format!(
                r#"{EN_TETE}<p:viewPr {ESPACES}><p:gridSpacing cx="76200" cy="76200"/></p:viewPr>"#
            ),
        ),
        (
            "ppt/tableStyles.xml".to_string(),
            format!(
                r#"{EN_TETE}<a:tblStyleLst xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" def="{{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}}"/>"#
            ),
        ),
    ];
    for (rang, diapositive) in presentation.diapositives.iter().enumerate() {
        parties.push((
            format!("ppt/slides/slide{}.xml", rang + 1),
            diapositive_xml(diapositive),
        ));
        parties.push((
            format!("ppt/slides/_rels/slide{}.xml.rels", rang + 1),
            relations_diapositive(diapositive, presentation),
        ));
    }
    for (nom, contenu) in parties {
        archive.start_file(nom, compresse).map_err(echec)?;
        archive
            .write_all(contenu.as_bytes())
            .map_err(|erreur| echec(erreur.into()))?;
    }
    // Une image qu'aucune diapositive n'emploie n'est pas rangée.
    let employees: HashSet<usize> = presentation
        .diapositives
        .iter()
        .flat_map(relations_images)
        .collect();
    for (rang, (octets, format)) in presentation.images.iter().enumerate() {
        if !employees.contains(&rang) {
            continue;
        }
        let nom = format!("ppt/media/image{}.{}", rang + 1, extension(*format));
        archive.start_file(nom, telles_quelles).map_err(echec)?;
        archive
            .write_all(octets)
            .map_err(|erreur| echec(erreur.into()))?;
    }
    Ok(archive.finish().map_err(echec)?.into_inner())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Read;

    use super::*;

    pub(crate) fn lire(archive: &[u8], nom: &str) -> String {
        let mut zip = zip::ZipArchive::new(Cursor::new(archive)).unwrap();
        let mut contenu = String::new();
        zip.by_name(nom)
            .unwrap_or_else(|_| panic!("{nom} absent"))
            .read_to_string(&mut contenu)
            .unwrap();
        contenu
    }

    /// Le XML est bien formé : chaque balise ouverte est refermée, dans l'ordre.
    pub(crate) fn bien_forme(xml: &str) {
        let mut ouvertes: Vec<&str> = Vec::new();
        let mut reste = xml;
        while let Some(debut) = reste.find('<') {
            let fin = reste[debut..].find('>').expect("balise non fermée") + debut;
            let balise = &reste[debut + 1..fin];
            reste = &reste[fin + 1..];
            if balise.starts_with('?') || balise.ends_with('/') {
                continue;
            }
            let nom = balise
                .trim_start_matches('/')
                .split_whitespace()
                .next()
                .unwrap();
            if balise.starts_with('/') {
                assert_eq!(ouvertes.pop(), Some(nom), "balise {nom} mal refermée");
            } else {
                ouvertes.push(nom);
            }
        }
        assert!(
            ouvertes.is_empty(),
            "balises restées ouvertes : {ouvertes:?}"
        );
    }

    fn style() -> Style {
        Style {
            famille: "Calibri".into(),
            taille: 24.0,
            gras: true,
            italique: false,
            couleur: [255, 255, 255],
        }
    }

    fn presentation() -> Presentation {
        let titre = ZoneTexte {
            gauche: 72.0,
            haut: 40.0,
            largeur: 300.0,
            hauteur: 28.8,
            interligne: 28.8,
            elements: vec![Element::Texte("Résultats <2026> & suite".into(), style())],
            ..ZoneTexte::default()
        };
        let puce = ZoneTexte {
            gauche: 72.0,
            haut: 100.0,
            largeur: 300.0,
            hauteur: 57.6,
            a_la_ligne: true,
            retrait: 20.0,
            premiere_ligne: -20.0,
            interligne: 28.8,
            elements: vec![
                Element::Texte("•".into(), style()),
                Element::Tabulation,
                Element::Texte("Ventes en hausse".into(), style()),
            ],
            ..ZoneTexte::default()
        };
        let marge = ZoneTexte {
            quarts: 3,
            ..titre.clone()
        };
        Presentation {
            titre: "Bilan".into(),
            largeur: 960.0,
            hauteur: 540.0,
            diapositives: vec![
                Diapositive {
                    fond: Some(0),
                    formes: vec![
                        Forme::Image(ImagePosee {
                            image: 1,
                            gauche: 500.0,
                            haut: 100.0,
                            largeur: 200.0,
                            hauteur: 150.0,
                            rognage: [0.1, 0.0, 0.25, 0.0],
                            ..ImagePosee::default()
                        }),
                        Forme::Texte(titre),
                        Forme::Texte(puce),
                    ],
                },
                Diapositive {
                    fond: None,
                    formes: vec![
                        Forme::Image(ImagePosee {
                            image: 1,
                            largeur: 10.0,
                            hauteur: 10.0,
                            rotation: -90.0,
                            miroir: true,
                            ..ImagePosee::default()
                        }),
                        Forme::Texte(marge),
                    ],
                },
            ],
            images: vec![
                (Arc::new(vec![1, 2, 3]), Format::Png),
                (Arc::new(vec![4, 5, 6]), Format::Jpeg),
                (Arc::new(vec![7]), Format::Png),
            ],
        }
    }

    #[test]
    fn ecrit_une_presentation_complete_et_bien_formee() {
        let archive = ecrire(&presentation()).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(archive.as_slice())).unwrap();
        let noms: Vec<String> = zip
            .file_names()
            .map(|nom| nom.unwrap().into_owned())
            .collect();
        assert_eq!(noms[0], "[Content_Types].xml");
        for nom in &noms {
            if nom.ends_with(".xml") || nom.ends_with(".rels") {
                let mut contenu = String::new();
                zip.by_name(nom)
                    .unwrap()
                    .read_to_string(&mut contenu)
                    .unwrap();
                bien_forme(&contenu);
            }
        }
        // Chaque cible d'une relation existe dans l'archive.
        for nom in noms.iter().filter(|nom| nom.ends_with(".rels")) {
            let dossier = nom
                .trim_end_matches(".rels")
                .rsplit_once("_rels/")
                .map_or("", |(dossier, _)| dossier);
            let relations = lire(&archive, nom);
            for cible in relations.split(r#"Target=""#).skip(1) {
                let cible = &cible[..cible.find('"').unwrap()];
                let mut chemin: Vec<&str> = dossier.split('/').filter(|p| !p.is_empty()).collect();
                for partie in cible.split('/') {
                    if partie == ".." {
                        chemin.pop();
                    } else {
                        chemin.push(partie);
                    }
                }
                let chemin = chemin.join("/");
                assert!(noms.contains(&chemin), "{nom} : {chemin} absent");
            }
        }
        // L'image que personne n'emploie n'est pas rangée ; les autres le sont une fois.
        assert!(noms.contains(&"ppt/media/image1.png".to_string()));
        assert!(noms.contains(&"ppt/media/image2.jpeg".to_string()));
        assert!(!noms.iter().any(|nom| nom.starts_with("ppt/media/image3")));
        let types = lire(&archive, "[Content_Types].xml");
        assert!(types.contains(r#"PartName="/ppt/slides/slide2.xml""#));
        let presentation = lire(&archive, "ppt/presentation.xml");
        assert!(presentation.contains(r#"<p:sldSz cx="12192000" cy="6858000"/>"#));
        assert!(presentation.contains(r#"<p:sldId id="257" r:id="rId7"/>"#));
    }

    #[test]
    fn pose_le_fond_les_images_rognees_et_les_zones_de_texte() {
        let archive = ecrire(&presentation()).unwrap();
        let diapositive = lire(&archive, "ppt/slides/slide1.xml");
        // Le fond, puis l'image, rognée de 10 % à gauche et de 25 % à droite.
        assert!(diapositive.contains(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId2"/>"#
        ));
        assert!(
            diapositive.contains(
                r#"<a:blip r:embed="rId3"/><a:srcRect l="10000" t="0" r="25000" b="0"/>"#
            )
        );
        assert!(
            diapositive
                .contains(r#"<a:off x="6350000" y="1270000"/><a:ext cx="2540000" cy="1905000"/>"#)
        );
        // Le texte, échappé, en Calibri gras blanc de 24 points, sans marges intérieures.
        assert!(diapositive.contains("<a:t>Résultats &lt;2026&gt; &amp; suite</a:t>"));
        assert!(diapositive.contains(r#"<a:rPr sz="2400" b="1" dirty="0"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:latin typeface="Calibri"/>"#));
        assert!(diapositive.contains(r#"wrap="none" lIns="0" tIns="0" rIns="0" bIns="0""#));
        assert!(diapositive.contains(r#"<a:lnSpc><a:spcPts val="2880"/></a:lnSpc>"#));
        // La puce : retrait suspendu, tabulation jusqu'au texte.
        assert!(diapositive.contains(r#"<a:pPr marL="254000" indent="-254000" algn="l">"#));
        assert!(diapositive.contains(r#"<a:tabLst><a:tab pos="254000" algn="l"/></a:tabLst>"#));
        assert!(diapositive.contains("<a:t>\t</a:t>"));
        assert!(diapositive.contains(r#"wrap="square""#));
        let relations = lire(&archive, "ppt/slides/_rels/slide1.xml.rels");
        assert!(relations.contains(r#"Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image1.png""#));
        assert!(relations.contains(r#"Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/image2.jpeg""#));
        // Deuxième diapositive : sans fond, une zone tournée de trois quarts de tour.
        let deuxieme = lire(&archive, "ppt/slides/slide2.xml");
        assert!(!deuxieme.contains("<p:bg>"));
        assert!(deuxieme.contains(r#"<a:xfrm rot="16200000">"#));
        assert!(deuxieme.contains(r#"<a:blip r:embed="rId2"/><a:stretch>"#));
        // Son image, tournée d'un quart de tour vers la gauche et retournée.
        assert!(deuxieme.contains(r#"<a:xfrm rot="16200000" flipH="1"><a:off x="0" y="0"/>"#));
    }

    #[test]
    fn garde_la_diapositive_dans_les_limites_de_powerpoint() {
        let mut immense = presentation();
        immense.largeur = 10_000.0;
        immense.hauteur = 20.0;
        let archive = ecrire(&immense).unwrap();
        assert!(
            lire(&archive, "ppt/presentation.xml")
                .contains(r#"<p:sldSz cx="51206400" cy="914400"/>"#)
        );
    }
}
