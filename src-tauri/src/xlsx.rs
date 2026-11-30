//! Écriture d'un classeur Excel (.xlsx) : des feuilles de cellules (texte, nombre ou date avec son
//! format d'affichage), en gras ou non, chaque colonne à la largeur de ce qu'elle montre. Le fichier
//! est une archive ZIP de fichiers XML (Office Open XML), lue par Excel comme par LibreOffice Calc
//! et Numbers.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

use zip::CompressionMethod;
use zip::write::{SimpleFileOptions, ZipWriter};

use crate::docx::echapper;
use crate::erreur::Erreur;

/// Ce que contient une cellule.
#[derive(Debug, Clone, PartialEq)]
pub enum Valeur {
    Texte(String),
    /// Un nombre (une date : jours depuis le 30 décembre 1899) et son format d'affichage, en code
    /// d'Excel (« #,##0.00 », « 0% », « dd/mm/yyyy ») ; `None` : le format standard.
    Nombre(f64, Option<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cellule {
    /// Rang de la colonne, à partir de 0 (colonne A).
    pub colonne: usize,
    pub valeur: Valeur,
    pub gras: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Feuille {
    /// Son nom sur l'onglet ; rendu valable pour Excel à l'écriture.
    pub nom: String,
    /// Les lignes, de haut en bas ; chacune ses cellules, de gauche à droite (ligne vide : aucune).
    pub lignes: Vec<Vec<Cellule>>,
}

#[derive(Debug, Clone, Default)]
pub struct Classeur {
    pub titre: String,
    pub feuilles: Vec<Feuille>,
}

const PRINCIPAL: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const TYPE_RELATION: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE_TABLEUR: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
const EN_TETE: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
/// Longueur maximale du texte d'une cellule, et nombre de colonnes d'une feuille, pour Excel.
const TEXTE_MAX: usize = 32_767;
const COLONNES_MAX: usize = 16_384;
/// Longueur d'un nom de feuille, pour Excel.
const NOM_MAX: usize = 31;
/// Largeurs de colonne, en caractères.
const LARGEUR_MIN: f64 = 5.0;
const LARGEUR_MAX: f64 = 60.0;
/// Un texte qui finit sa ligne déborde sur les cellules vides à sa droite : il ne compte pour la
/// largeur de sa colonne que jusqu'à ce nombre de caractères.
const DEBORDE_APRES: usize = 10;

/// « A », « B »… « Z », « AA »… : le nom d'une colonne d'après son rang (à partir de 0).
fn lettres(mut colonne: usize) -> String {
    let mut lettres = Vec::new();
    loop {
        lettres.push(char::from(b'A' + (colonne % 26) as u8));
        if colonne < 26 {
            break;
        }
        colonne = colonne / 26 - 1;
    }
    lettres.iter().rev().collect()
}

/// Les noms des onglets, valables pour Excel : sans `[ ] : * ? / \`, ni apostrophe au début ou à
/// la fin, de 31 caractères au plus, tous différents (sans tenir compte des majuscules) ; un nom
/// vide devient « Feuille 1 ».
fn noms_des_feuilles(feuilles: &[Feuille]) -> Vec<String> {
    let mut pris: Vec<String> = Vec::new();
    let mut noms = Vec::new();
    for (rang, feuille) in feuilles.iter().enumerate() {
        let propre: String = feuille
            .nom
            .chars()
            .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') && !c.is_control())
            .collect();
        let propre = propre.trim().trim_matches('\'').trim();
        let mut base = propre
            .chars()
            .take(NOM_MAX)
            .collect::<String>()
            .trim_end()
            .to_string();
        // « Historique » est réservé par Excel, sous son nom anglais.
        if base.is_empty() || base.eq_ignore_ascii_case("History") {
            base = format!("Feuille {}", rang + 1);
        }
        let mut nom = base.clone();
        let mut numero = 2;
        while pris.contains(&nom.to_lowercase()) {
            let suffixe = format!(" ({numero})");
            let garde = NOM_MAX - suffixe.chars().count();
            nom = format!("{}{suffixe}", base.chars().take(garde).collect::<String>());
            numero += 1;
        }
        pris.push(nom.to_lowercase());
        noms.push(nom);
    }
    noms
}

/// Les styles de cellule du classeur : un par format d'affichage et graisse ; le premier (0) est
/// le style ordinaire.
struct Styles {
    /// Les formats propres au classeur, numérotés à partir de 164 (les précédents sont ceux d'Excel).
    formats: Vec<String>,
    /// Pour chaque style : le rang de son format (None : standard), et s'il est gras.
    styles: Vec<(Option<usize>, bool)>,
    rangs: HashMap<(Option<String>, bool), usize>,
}

impl Styles {
    fn nouveaux() -> Self {
        Styles {
            formats: Vec::new(),
            styles: vec![(None, false)],
            rangs: HashMap::from([((None, false), 0)]),
        }
    }

    fn rang(&mut self, format: Option<&str>, gras: bool) -> usize {
        let cle = (format.map(str::to_string), gras);
        if let Some(&rang) = self.rangs.get(&cle) {
            return rang;
        }
        let format = format.map(|code| {
            self.formats
                .iter()
                .position(|connu| connu == code)
                .unwrap_or_else(|| {
                    self.formats.push(code.to_string());
                    self.formats.len() - 1
                })
        });
        self.styles.push((format, gras));
        self.rangs.insert(cle, self.styles.len() - 1);
        self.styles.len() - 1
    }

    fn xml(&self) -> String {
        let mut xml = format!(r#"{EN_TETE}<styleSheet xmlns="{PRINCIPAL}">"#);
        if !self.formats.is_empty() {
            let _ = write!(xml, r#"<numFmts count="{}">"#, self.formats.len());
            for (rang, code) in self.formats.iter().enumerate() {
                let _ = write!(
                    xml,
                    r#"<numFmt numFmtId="{}" formatCode="{}"/>"#,
                    164 + rang,
                    echapper(code)
                );
            }
            xml.push_str("</numFmts>");
        }
        xml.push_str(r#"<fonts count="2"><font><sz val="11"/><name val="Calibri"/><family val="2"/></font><font><b/><sz val="11"/><name val="Calibri"/><family val="2"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#);
        let _ = write!(xml, r#"<cellXfs count="{}">"#, self.styles.len());
        for &(format, gras) in &self.styles {
            let format = format.map_or(0, |rang| 164 + rang);
            let _ = write!(
                xml,
                r#"<xf numFmtId="{format}" fontId="{}" fillId="0" borderId="0" xfId="0"{}{}/>"#,
                usize::from(gras),
                if format > 0 {
                    r#" applyNumberFormat="1""#
                } else {
                    ""
                },
                if gras { r#" applyFont="1""# } else { "" },
            );
        }
        xml.push_str(r#"</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#);
        xml
    }
}

/// Un nombre comme Excel le lit : en notation décimale, avec un point.
fn nombre_xml(nombre: f64) -> String {
    if nombre == 0.0 {
        "0".into()
    } else {
        nombre.to_string()
    }
}

/// Le nombre de caractères que montre une cellule, à peu près, d'après son format.
fn longueur(valeur: &Valeur) -> usize {
    let (nombre, format) = match valeur {
        Valeur::Texte(texte) => return texte.chars().count(),
        Valeur::Nombre(nombre, format) => (*nombre, format.as_deref().unwrap_or("")),
    };
    let section = format.split(';').next().unwrap_or_default();
    if section.contains("yy") {
        return section.chars().filter(|c| *c != '\\').count();
    }
    if section.is_empty() {
        return nombre_xml(nombre).chars().count().min(11);
    }
    let pourcent = section.contains('%');
    let entiers = (nombre.abs() * if pourcent { 100.0 } else { 1.0 }).trunc();
    let chiffres = if entiers < 1.0 {
        1
    } else {
        entiers.log10().floor() as usize + 1
    };
    let milliers = if section.contains(",#") || section.contains("#,") {
        (chiffres - 1) / 3
    } else {
        0
    };
    let decimales = section.split_once('.').map_or(0, |(_, apres)| {
        apres.chars().take_while(|c| *c == '0').count()
    });
    // Le texte entre guillemets (devise), les espaces et le signe pour cent.
    let mut litteraux = 0;
    let mut dans_un_texte = false;
    for c in section.chars() {
        match c {
            '"' => dans_un_texte = !dans_un_texte,
            _ if dans_un_texte => litteraux += 1,
            ' ' | '%' => litteraux += 1,
            _ => {}
        }
    }
    let signe = usize::from(nombre < 0.0) * if format.contains(";(") { 2 } else { 1 };
    chiffres + milliers + decimales + usize::from(decimales > 0) + litteraux + signe
}

/// La largeur de chaque colonne de la feuille (en caractères), d'après ses cellules ; un texte qui
/// finit sa ligne déborde à droite, il compte moins.
fn largeurs(feuille: &Feuille) -> Vec<f64> {
    let mut largeurs: Vec<f64> = Vec::new();
    for ligne in &feuille.lignes {
        for (rang, cellule) in ligne.iter().enumerate() {
            let mut caracteres = longueur(&cellule.valeur);
            if rang + 1 == ligne.len() && matches!(cellule.valeur, Valeur::Texte(_)) {
                caracteres = caracteres.min(DEBORDE_APRES);
            }
            let largeur = (caracteres as f64 * if cellule.gras { 1.2 } else { 1.1 } + 1.5)
                .clamp(LARGEUR_MIN, LARGEUR_MAX);
            if largeurs.len() <= cellule.colonne {
                largeurs.resize(cellule.colonne + 1, 0.0);
            }
            largeurs[cellule.colonne] = largeurs[cellule.colonne].max(largeur);
        }
    }
    largeurs
}

fn feuille_xml(feuille: &Feuille, styles: &mut Styles, premiere: bool) -> String {
    let cellules = || feuille.lignes.iter().flatten();
    let derniere_colonne = cellules()
        .map(|cellule| cellule.colonne)
        .filter(|&colonne| colonne < COLONNES_MAX)
        .max();
    let derniere_ligne = feuille
        .lignes
        .iter()
        .rposition(|ligne| !ligne.is_empty())
        .map(|rang| rang + 1);
    let etendue = match (derniere_colonne, derniere_ligne) {
        (Some(colonne), Some(ligne)) => format!("A1:{}{ligne}", lettres(colonne)),
        _ => "A1".into(),
    };
    let mut xml = format!(
        r#"{EN_TETE}<worksheet xmlns="{PRINCIPAL}" xmlns:r="{TYPE_RELATION}"><dimension ref="{etendue}"/><sheetViews><sheetView workbookViewId="0"{}/></sheetViews><sheetFormatPr defaultRowHeight="15"/>"#,
        if premiere { r#" tabSelected="1""# } else { "" }
    );
    let largeurs = largeurs(feuille);
    if largeurs.iter().any(|&largeur| largeur > 0.0) {
        xml.push_str("<cols>");
        for (colonne, largeur) in largeurs.iter().enumerate().take(COLONNES_MAX) {
            if *largeur > 0.0 {
                let _ = write!(
                    xml,
                    r#"<col min="{n}" max="{n}" width="{largeur:.1}" customWidth="1"/>"#,
                    n = colonne + 1
                );
            }
        }
        xml.push_str("</cols>");
    }
    xml.push_str("<sheetData>");
    for (rang, ligne) in feuille.lignes.iter().enumerate() {
        if ligne.is_empty() {
            continue;
        }
        let numero = rang + 1;
        let _ = write!(xml, r#"<row r="{numero}">"#);
        let mut cellules: Vec<&Cellule> = ligne
            .iter()
            .filter(|cellule| cellule.colonne < COLONNES_MAX)
            .collect();
        cellules.sort_by_key(|cellule| cellule.colonne);
        cellules.dedup_by_key(|cellule| cellule.colonne);
        for cellule in cellules {
            let reference = format!("{}{numero}", lettres(cellule.colonne));
            let style = match &cellule.valeur {
                Valeur::Nombre(nombre, format) if nombre.is_finite() => {
                    styles.rang(format.as_deref(), cellule.gras)
                }
                _ => styles.rang(None, cellule.gras),
            };
            let style = if style > 0 {
                format!(r#" s="{style}""#)
            } else {
                String::new()
            };
            match &cellule.valeur {
                Valeur::Nombre(nombre, _) if nombre.is_finite() => {
                    let _ = write!(
                        xml,
                        r#"<c r="{reference}"{style}><v>{}</v></c>"#,
                        nombre_xml(*nombre)
                    );
                }
                valeur => {
                    let texte = match valeur {
                        Valeur::Texte(texte) => texte.chars().take(TEXTE_MAX).collect(),
                        Valeur::Nombre(nombre, _) => nombre.to_string(),
                    };
                    let _ = write!(
                        xml,
                        r#"<c r="{reference}" t="inlineStr"{style}><is><t xml:space="preserve">{}</t></is></c>"#,
                        echapper(&texte)
                    );
                }
            }
        }
        xml.push_str("</row>");
    }
    xml.push_str("</sheetData></worksheet>");
    xml
}

fn classeur_xml(noms: &[String]) -> String {
    let mut xml = format!(
        r#"{EN_TETE}<workbook xmlns="{PRINCIPAL}" xmlns:r="{TYPE_RELATION}"><bookViews><workbookView activeTab="0"/></bookViews><sheets>"#
    );
    for (rang, nom) in noms.iter().enumerate() {
        let _ = write!(
            xml,
            r#"<sheet name="{}" sheetId="{n}" r:id="rId{n}"/>"#,
            echapper(nom),
            n = rang + 1
        );
    }
    xml.push_str("</sheets></workbook>");
    xml
}

fn relations_classeur(feuilles: usize) -> String {
    let mut xml = format!(r#"{EN_TETE}<Relationships xmlns="{RELATIONS}">"#);
    for numero in 1..=feuilles {
        let _ = write!(
            xml,
            r#"<Relationship Id="rId{numero}" Type="{TYPE_RELATION}/worksheet" Target="worksheets/sheet{numero}.xml"/>"#
        );
    }
    let _ = write!(
        xml,
        r#"<Relationship Id="rId{}" Type="{TYPE_RELATION}/styles" Target="styles.xml"/></Relationships>"#,
        feuilles + 1
    );
    xml
}

fn types_xml(feuilles: usize) -> String {
    let mut xml = format!(
        r#"{EN_TETE}<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="{TYPE_TABLEUR}.sheet.main+xml"/>"#
    );
    for numero in 1..=feuilles {
        let _ = write!(
            xml,
            r#"<Override PartName="/xl/worksheets/sheet{numero}.xml" ContentType="{TYPE_TABLEUR}.worksheet+xml"/>"#
        );
    }
    let _ = write!(
        xml,
        r#"<Override PartName="/xl/styles.xml" ContentType="{TYPE_TABLEUR}.styles+xml"/><Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/><Override PartName="/docProps/app.xml" ContentType="application/vnd.openxmlformats-officedocument.extended-properties+xml"/></Types>"#
    );
    xml
}

fn relations_paquet() -> String {
    format!(
        r#"{EN_TETE}<Relationships xmlns="{RELATIONS}"><Relationship Id="rId1" Type="{TYPE_RELATION}/officeDocument" Target="xl/workbook.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/><Relationship Id="rId3" Type="{TYPE_RELATION}/extended-properties" Target="docProps/app.xml"/></Relationships>"#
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

/// Le classeur, prêt à être enregistré. Sans feuille, il en a une, vide.
pub fn ecrire(classeur: &Classeur) -> Result<Vec<u8>, Erreur> {
    let echec = |erreur: zip::result::ZipError| {
        Erreur::simple(format!(
            "Le classeur Excel n'a pas pu être écrit : {erreur}"
        ))
    };
    let vide = [Feuille::default()];
    let feuilles = if classeur.feuilles.is_empty() {
        &vide[..]
    } else {
        &classeur.feuilles[..]
    };
    let noms = noms_des_feuilles(feuilles);
    // Les feuilles d'abord : leurs cellules font les styles du classeur.
    let mut styles = Styles::nouveaux();
    let feuilles_xml: Vec<String> = feuilles
        .iter()
        .enumerate()
        .map(|(rang, feuille)| feuille_xml(feuille, &mut styles, rang == 0))
        .collect();
    // [Content_Types].xml en tête de l'archive, comme Excel l'écrit.
    let mut parties: Vec<(String, String)> = vec![
        ("[Content_Types].xml".into(), types_xml(feuilles.len())),
        ("_rels/.rels".into(), relations_paquet()),
        ("docProps/core.xml".into(), proprietes_xml(&classeur.titre)),
        ("docProps/app.xml".into(), application_xml()),
        ("xl/workbook.xml".into(), classeur_xml(&noms)),
        (
            "xl/_rels/workbook.xml.rels".into(),
            relations_classeur(feuilles.len()),
        ),
        ("xl/styles.xml".into(), styles.xml()),
    ];
    parties.extend(
        feuilles_xml
            .into_iter()
            .enumerate()
            .map(|(rang, xml)| (format!("xl/worksheets/sheet{}.xml", rang + 1), xml)),
    );
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let compresse = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (nom, contenu) in parties {
        archive.start_file(nom, compresse).map_err(echec)?;
        archive
            .write_all(contenu.as_bytes())
            .map_err(|erreur| echec(erreur.into()))?;
    }
    Ok(archive.finish().map_err(echec)?.into_inner())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn texte(colonne: usize, texte: &str, gras: bool) -> Cellule {
        Cellule {
            colonne,
            valeur: Valeur::Texte(texte.into()),
            gras,
        }
    }

    fn nombre(colonne: usize, nombre: f64, format: Option<&str>) -> Cellule {
        Cellule {
            colonne,
            valeur: Valeur::Nombre(nombre, format.map(str::to_string)),
            gras: false,
        }
    }

    fn lire(archive: &mut zip::ZipArchive<Cursor<Vec<u8>>>, nom: &str) -> String {
        let mut texte = String::new();
        archive
            .by_name(nom)
            .unwrap()
            .read_to_string(&mut texte)
            .unwrap();
        texte
    }

    #[test]
    fn nomme_les_colonnes_comme_excel() {
        assert_eq!(lettres(0), "A");
        assert_eq!(lettres(25), "Z");
        assert_eq!(lettres(26), "AA");
        assert_eq!(lettres(27), "AB");
        assert_eq!(lettres(701), "ZZ");
        assert_eq!(lettres(702), "AAA");
        assert_eq!(lettres(16_383), "XFD");
    }

    #[test]
    fn donne_aux_feuilles_des_noms_valables_et_differents() {
        let feuille = |nom: &str| Feuille {
            nom: nom.into(),
            ..Feuille::default()
        };
        let noms = noms_des_feuilles(&[
            feuille("Relevé : octobre/novembre [2026]"),
            feuille("Page 1"),
            feuille("PAGE 1"),
            feuille("'?*'"),
            feuille("Un nom beaucoup trop long pour un onglet d'Excel"),
            feuille("Un nom beaucoup trop long pour un onglet d'Excel"),
        ]);
        assert_eq!(
            noms,
            [
                "Relevé  octobrenovembre 2026",
                "Page 1",
                "PAGE 1 (2)",
                "Feuille 4",
                "Un nom beaucoup trop long pour",
                "Un nom beaucoup trop long p (2)",
            ]
        );
        assert!(noms.iter().all(|nom| nom.chars().count() <= NOM_MAX));
    }

    #[test]
    fn estime_ce_que_montre_une_cellule() {
        let valeur = |nombre: f64, format: &str| Valeur::Nombre(nombre, Some(format.into()));
        // « 1 250,00 € » : 4 chiffres, une espace des milliers, 3 pour les décimales, « € » et son espace.
        assert_eq!(longueur(&valeur(1250.0, r#"#,##0.00\ "€""#)), 10);
        assert_eq!(longueur(&valeur(0.125, "0.0%")), 5);
        assert_eq!(longueur(&valeur(-45.5, "#,##0.00;(#,##0.00)")), 7);
        assert_eq!(longueur(&valeur(46_000.0, "dd/mm/yyyy")), 10);
        assert_eq!(longueur(&Valeur::Nombre(2026.0, None)), 4);
        assert_eq!(longueur(&Valeur::Texte("Désignation".into())), 11);
    }

    #[test]
    fn ecrit_un_classeur_qu_excel_ouvre() {
        let classeur = Classeur {
            titre: "Facture & avoir".into(),
            feuilles: vec![
                Feuille {
                    nom: "Page 1".into(),
                    lignes: vec![
                        vec![texte(0, "Désignation", true), texte(2, "Montant", true)],
                        vec![
                            texte(0, "Clavier <sans fil>", false),
                            nombre(1, 2.0, None),
                            nombre(2, 90.0, Some(r#"#,##0.00\ "€""#)),
                        ],
                        Vec::new(),
                        vec![
                            texte(0, "Payé le", false),
                            nombre(1, 46_296.0, Some("dd/mm/yyyy")),
                            nombre(2, -0.0, None),
                        ],
                    ],
                },
                Feuille {
                    nom: "Page 2".into(),
                    lignes: vec![vec![nombre(27, 0.2, Some("0%"))]],
                },
            ],
        };
        let octets = ecrire(&classeur).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(octets)).unwrap();
        assert_eq!(
            archive.by_index(0).unwrap().name().unwrap(),
            "[Content_Types].xml"
        );
        let types = lire(&mut archive, "[Content_Types].xml");
        assert!(types.contains(r#"<Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#));
        let classeur_xml = lire(&mut archive, "xl/workbook.xml");
        assert!(classeur_xml.contains(r#"<sheet name="Page 1" sheetId="1" r:id="rId1"/><sheet name="Page 2" sheetId="2" r:id="rId2"/>"#));
        assert!(
            lire(&mut archive, "xl/_rels/workbook.xml.rels")
                .contains(r#"Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml""#)
        );
        let feuille = lire(&mut archive, "xl/worksheets/sheet1.xml");
        assert!(feuille.contains(r#"<dimension ref="A1:C4"/>"#), "{feuille}");
        assert!(feuille.contains(r#"tabSelected="1""#));
        // En-tête en gras (style 1), texte échappé, nombre sans format (style 0), montant en euros.
        assert!(feuille.contains(r#"<row r="1"><c r="A1" t="inlineStr" s="1"><is><t xml:space="preserve">Désignation</t></is></c><c r="C1" t="inlineStr" s="1">"#), "{feuille}");
        assert!(feuille.contains(r#"<c r="A2" t="inlineStr"><is><t xml:space="preserve">Clavier &lt;sans fil&gt;</t></is></c><c r="B2"><v>2</v></c><c r="C2" s="2"><v>90</v></c>"#), "{feuille}");
        // La ligne vide n'est pas écrite ; la date est un nombre au format de date ; pas de « -0 ».
        assert!(!feuille.contains(r#"<row r="3">"#));
        assert!(
            feuille.contains(r#"<c r="B4" s="3"><v>46296</v></c><c r="C4"><v>0</v></c>"#),
            "{feuille}"
        );
        // Largeur de la colonne A : sa plus longue désignation (18 caractères).
        assert!(
            feuille.contains(r#"<col min="1" max="1" width="21.3" customWidth="1"/>"#),
            "{feuille}"
        );
        let seconde = lire(&mut archive, "xl/worksheets/sheet2.xml");
        assert!(seconde.contains(r#"<dimension ref="A1:AB1"/>"#));
        assert!(!seconde.contains("tabSelected"));
        let styles = lire(&mut archive, "xl/styles.xml");
        assert!(styles.contains(r##"<numFmts count="3"><numFmt numFmtId="164" formatCode="#,##0.00\ &quot;€&quot;"/><numFmt numFmtId="165" formatCode="dd/mm/yyyy"/><numFmt numFmtId="166" formatCode="0%"/></numFmts>"##), "{styles}");
        assert!(styles.contains(r#"<cellXfs count="5"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/>"#), "{styles}");
        assert!(
            lire(&mut archive, "docProps/core.xml")
                .contains("<dc:title>Facture &amp; avoir</dc:title>")
        );
    }

    #[test]
    fn un_classeur_sans_feuille_en_a_une_vide() {
        let octets = ecrire(&Classeur::default()).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(octets)).unwrap();
        assert!(lire(&mut archive, "xl/workbook.xml").contains(r#"<sheet name="Feuille 1""#));
        assert!(
            lire(&mut archive, "xl/worksheets/sheet1.xml")
                .contains(r#"<dimension ref="A1"/><sheetViews>"#)
        );
    }
}
