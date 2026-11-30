//! PDF en Excel : les tableaux de PDF dans des classeurs (.xlsx), sans Microsoft Excel. Chaque
//! ligne de texte d'une page donne une ligne de la feuille. Les cases d'une ligne sont trouvées
//! comme pour PDF en Word (grands blancs, débuts de mots alignés) ; les colonnes d'un tableau sont
//! ensuite mises en commun pour toutes ses lignes : chaque colonne du tableau a la sienne dans la
//! feuille, une case vide reste vide. Montants, nombres, pourcentages et dates deviennent de vrais
//! nombres et de vraies dates, que l'on peut additionner ou trier ; le reste reste du texte. Une
//! feuille par page, ou toutes les pages sur une seule ; le texte des pages numérisées est reconnu
//! si on le demande (`ocr`), sans modifier le PDF.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;

use crate::contenu::{self, Images, Page};
use crate::erreur::{Echec, Erreur};
use crate::office::{self, Conversions};
use crate::pdf_en_word::{self, Ligne};
use crate::xlsx::{self, Cellule, Classeur, Feuille, Valeur};
use crate::{fichiers, memoire, ocr, volume};

/// En dessous de ce nombre de caractères (hors espaces), une page compte comme sans texte.
const TEXTE_MIN: usize = 3;
/// Écart entre deux lignes (d'une ligne de base à l'autre), en tailles de police, au-delà duquel
/// un tableau s'arrête.
const ECART_TABLEAU: f64 = 3.0;
/// Écart entre deux lignes, en tailles de police, qui laisse une ligne vide dans la feuille.
const ECART_PARAGRAPHE: f64 = 2.0;
/// Écart entre deux lignes, en tailles de police, d'un libellé écrit sur plusieurs lignes.
const ECART_LIBELLE: f64 = 1.6;
/// Lignes d'une seule case au plus, entre deux lignes d'un tableau (libellé sur plusieurs lignes,
/// intertitre).
const LIGNES_SEULES_MAX: usize = 3;
/// Blanc, en tailles de police, d'une simple espace (celle d'une police à chasse fixe comprise) :
/// entre les milliers d'un montant.
const ESPACE: f64 = 0.6;
/// Chiffres qu'Excel garde : un numéro plus long (IBAN, carte) reste du texte.
const CHIFFRES_MAX: usize = 15;
/// Devises reconnues devant un montant (« € 12 », « CHF 1'250.00 »), et derrière lui.
const DEVISES_AVANT: [&str; 14] = [
    "EUR", "USD", "GBP", "CHF", "CAD", "XAF", "XOF", "MAD", "TND", "DZD", "€", "$", "£", "¥",
];
const DEVISES_APRES: [&str; 18] = [
    "F CFA", "FCFA", "EUR", "USD", "GBP", "CHF", "CAD", "XAF", "XOF", "MAD", "TND", "DZD", "DH",
    "DA", "€", "$", "£", "¥",
];
const MOINS: [char; 3] = ['-', '\u{2212}', '\u{2013}'];

/// Réglages de PDF en Excel.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsExcel {
    /// Toutes les pages sur une seule feuille, plutôt qu'une feuille par page.
    pub une_feuille: bool,
    /// Le texte des pages numérisées est reconnu par le moteur du système.
    pub reconnaitre: bool,
}

/// Les tableaux de chaque PDF dans « nom.xlsx », dans `dossier`, sans écraser un fichier existant.
/// `avancement(fichiers faits, fichiers, pages lues du fichier en cours, ses pages à lire)` : les
/// pages sont celles que lit le moteur de reconnaissance.
pub fn pdf_en_excel(
    fichiers: &[String],
    dossier: &str,
    options: OptionsExcel,
    avancement: impl Fn(usize, usize, usize, usize) + Sync,
) -> Result<Conversions, Erreur> {
    volume::autorise("PDF en Excel", fichiers.len())?;
    std::fs::create_dir_all(dossier).map_err(|erreur| {
        Erreur::simple(format!("Impossible d'écrire dans « {dossier} » : {erreur}"))
    })?;
    let sources: Vec<PathBuf> = fichiers.iter().map(PathBuf::from).collect();
    let cibles = office::cibles(&sources, Path::new(dossier), "xlsx");
    let mut resultat = Conversions::default();
    for (rang, (source, cible)) in fichiers.iter().zip(cibles).enumerate() {
        avancement(rang, fichiers.len(), 0, 0);
        let nom = crate::operations::nom_de(source);
        let fait = memoire::pdf(source).and_then(|octets| {
            let classeur = classeur_du_pdf(octets, &nom, options, &|lues, pages| {
                avancement(rang, fichiers.len(), lues, pages)
            })?;
            let cible = cible.to_string_lossy().into_owned();
            fichiers::enregistrer(&cible, &classeur)?;
            Ok(cible)
        });
        match fait {
            Ok(cible) => resultat.crees.push(cible),
            Err(erreur) => resultat.echecs.push(Echec {
                rang,
                message: erreur.message,
            }),
        }
    }
    avancement(fichiers.len(), fichiers.len(), 0, 0);
    Ok(resultat)
}

/// Les caractères visibles d'une page (hors espaces).
fn lisibles(page: &Page) -> usize {
    page.caracteres
        .iter()
        .filter(|caractere| !caractere.texte.trim().is_empty())
        .count()
}

/// Le classeur (.xlsx) d'un PDF. Le texte des pages numérisées est reconnu si
/// `options.reconnaitre` ; `avancement(pages lues, pages à lire)`.
pub fn classeur_du_pdf(
    octets: Arc<Vec<u8>>,
    nom: &str,
    options: OptionsExcel,
    avancement: &(dyn Fn(usize, usize) + Sync),
) -> Result<Vec<u8>, Erreur> {
    let mut pages = contenu::relever(octets.clone(), nom, None, Images::Aucune)?;
    let sans_texte: Vec<usize> = (0..pages.len())
        .filter(|&rang| lisibles(&pages[rang]) < TEXTE_MIN)
        .collect();
    let tout_numerise = !pages.is_empty() && sans_texte.len() == pages.len();
    if !sans_texte.is_empty() && options.reconnaitre {
        let copie =
            ocr::avec_texte_reconnu(&octets, nom, &sans_texte, avancement).map_err(|erreur| {
                Erreur::simple(if tout_numerise {
                    format!("Son texte n'a pas pu être reconnu : {}", erreur.message)
                } else {
                    format!(
                        "Le texte de ses pages numérisées n'a pas pu être reconnu : {} Sans « \
                         Reconnaître le texte des pages numérisées », seules les autres pages \
                         sont reprises.",
                        erreur.message
                    )
                })
            })?;
        let relues = contenu::relever(copie, nom, Some(&sans_texte), Images::Aucune)?;
        for (&rang, page) in sans_texte.iter().zip(relues) {
            pages[rang] = page;
        }
    } else if tout_numerise && !options.reconnaitre {
        return Err(Erreur::simple(
            "Ce PDF est numérisé : ses pages n'ont pas de texte. Cochez « Reconnaître le texte des \
             pages numérisées » pour le lire.",
        ));
    }
    let titre = nom.rsplit_once('.').map_or(nom, |(debut, _)| debut);
    let classeur = classeur_de(&pages, titre, options.une_feuille);
    if classeur
        .feuilles
        .iter()
        .all(|feuille| feuille.lignes.is_empty())
    {
        return Err(Erreur::simple(
            "Aucun texte n'a été trouvé dans ce PDF : ses pages n'ont que des images ou des dessins.",
        ));
    }
    xlsx::ecrire(&classeur)
}

/// Les lignes de texte d'une page, de haut en bas, coupées en cases comme pour PDF en Word, dans
/// le sens d'écriture de la plupart de ses caractères (une page tournée se lit aussi).
fn lignes_de(page: &Page) -> Vec<Ligne> {
    let mut par_sens = [0usize; 4];
    for caractere in &page.caracteres {
        if !caractere.texte.trim().is_empty() {
            par_sens[usize::from(caractere.sens % 4)] += 1;
        }
    }
    let sens = (0..4u8)
        .max_by_key(|&sens| (par_sens[usize::from(sens)], sens == 0))
        .unwrap_or(0);
    let mut lignes = pdf_en_word::lignes(
        page.caracteres
            .iter()
            .filter(|caractere| caractere.sens == sens)
            .collect(),
    );
    for ligne in &mut lignes {
        recoller_les_nombres(ligne);
    }
    lignes
}

/// Un montant coupé à l'espace des milliers (« 1 » | « 250,00 », quand « 250,00 » tombe pile sous
/// une colonne de montants alignés à droite) est recollé : dans un classeur, un nombre faux est
/// pire qu'une colonne de moins.
fn recoller_les_nombres(ligne: &mut Ligne) {
    let mut rang = 1;
    while rang < ligne.segments.len() {
        let (avant, apres) = (&ligne.segments[rang - 1], &ligne.segments[rang]);
        if apres.debut - avant.fin <= ESPACE * ligne.taille
            && finit_par_des_milliers(&avant.texte())
            && commence_par_trois_chiffres(&apres.texte())
        {
            let apres = ligne.segments.remove(rang);
            let avant = &mut ligne.segments[rang - 1];
            avant.fin = apres.fin;
            if let Some((texte, _)) = avant.morceaux.last_mut() {
                texte.push(' ');
            }
            avant.morceaux.extend(apres.morceaux);
        } else {
            rang += 1;
        }
    }
}

/// Le texte finit-il par un premier groupe de milliers (« 1 », « -12 », « € 125 ») ?
fn finit_par_des_milliers(texte: &str) -> bool {
    let dernier = texte.split_whitespace().last().unwrap_or_default();
    let chiffres = dernier.trim_start_matches(|c: char| !c.is_ascii_digit());
    (1..=3).contains(&chiffres.len()) && chiffres.chars().all(|c| c.is_ascii_digit())
}

/// Le texte commence-t-il par un groupe de trois chiffres (« 250,00 », « 250 € ») ?
fn commence_par_trois_chiffres(texte: &str) -> bool {
    let premier = texte.split_whitespace().next().unwrap_or_default();
    let chiffres = premier.chars().take_while(char::is_ascii_digit).count();
    chiffres == 3
        && premier[3..]
            .chars()
            .next()
            .is_none_or(|c| matches!(c, ',' | '.' | ')' | '%' | '€' | '$' | '£'))
}

/// Le classeur des pages : une feuille par page qui a du texte (« Page 3 »), ou une seule, les
/// pages séparées par une ligne vide.
fn classeur_de(pages: &[Page], titre: &str, une_feuille: bool) -> Classeur {
    let lignes: Vec<Vec<Ligne>> = pages.iter().map(lignes_de).collect();
    let usages = Usages::du_document(lignes.iter().flatten());
    let par_page: Vec<Vec<Vec<Cellule>>> = lignes
        .iter()
        .map(|lignes| rangees(lignes, &usages))
        .collect();
    let feuilles = if une_feuille {
        let mut toutes: Vec<Vec<Cellule>> = Vec::new();
        for rangees in par_page.into_iter().filter(|rangees| !rangees.is_empty()) {
            if !toutes.is_empty() {
                toutes.push(Vec::new());
            }
            toutes.extend(rangees);
        }
        vec![Feuille {
            nom: titre.to_string(),
            lignes: toutes,
        }]
    } else {
        par_page
            .into_iter()
            .enumerate()
            .filter(|(_, rangees)| !rangees.is_empty())
            .map(|(rang, lignes)| Feuille {
                nom: format!("Page {}", rang + 1),
                lignes,
            })
            .collect()
    };
    Classeur {
        titre: titre.to_string(),
        feuilles,
    }
}

/// Les lignes de la feuille pour une page. Un tableau a ses colonnes, communes à toutes ses
/// lignes ; une ligne de texte va dans la première colonne. Un grand écart entre deux blocs laisse
/// une ligne vide.
fn rangees(lignes: &[Ligne], usages: &Usages) -> Vec<Vec<Cellule>> {
    let mut rangees: Vec<Vec<Cellule>> = Vec::new();
    for bloc in blocs(lignes) {
        if bloc.start > 0 {
            let (avant, premiere) = (&lignes[bloc.start - 1], &lignes[bloc.start]);
            if premiere.base - avant.base > ECART_PARAGRAPHE * avant.taille.max(premiere.taille) {
                rangees.push(Vec::new());
            }
        }
        let coupures = coupures(&lignes[bloc.clone()]);
        for ligne in &lignes[bloc] {
            // Chaque case dans la colonne où elle commence ; deux cases dans la même : une cellule.
            let mut cases: Vec<(usize, String, bool)> = Vec::new();
            for segment in &ligne.segments {
                let colonne = coupures.partition_point(|&coupure| coupure <= segment.debut);
                let texte = segment.texte();
                let gras = segment.morceaux.iter().all(|(_, style)| style.gras);
                match cases.last_mut() {
                    Some(case) if case.0 == colonne => {
                        case.1.push(' ');
                        case.1.push_str(&texte);
                        case.2 &= gras;
                    }
                    _ => cases.push((colonne, texte, gras)),
                }
            }
            rangees.push(
                cases
                    .into_iter()
                    .map(|(colonne, texte, gras)| Cellule {
                        colonne,
                        valeur: usages.valeur(&texte),
                        gras,
                    })
                    .collect(),
            );
        }
    }
    rangees
}

/// Les blocs de la page, dans l'ordre : un tableau, c'est-à-dire des lignes de plusieurs cases qui
/// se suivent de près, avec les lignes d'une seule case prises entre elles (libellé sur plusieurs
/// lignes, intertitre) et la suite d'un libellé sous sa dernière ligne ; ou une ligne de texte.
fn blocs(lignes: &[Ligne]) -> Vec<Range<usize>> {
    let ecart = |rang: usize| {
        let (avant, ligne) = (&lignes[rang - 1], &lignes[rang]);
        (ligne.base - avant.base) / avant.taille.max(ligne.taille).max(1.0)
    };
    let mut blocs = Vec::new();
    let mut debut = 0;
    while debut < lignes.len() {
        let mut fin = debut + 1;
        if lignes[debut].segments.len() >= 2 {
            let mut rang = fin;
            while rang < lignes.len()
                && rang - fin <= LIGNES_SEULES_MAX
                && ecart(rang) <= ECART_TABLEAU
            {
                rang += 1;
                if lignes[rang - 1].segments.len() >= 2 {
                    fin = rang;
                }
            }
            // La suite du libellé d'une autre colonne que la première, en lignes serrées, commence
            // sous le début de cette colonne.
            let colonnes: Vec<f64> = lignes[debut..fin]
                .iter()
                .flat_map(|ligne| ligne.segments.iter().skip(1).map(|segment| segment.debut))
                .collect();
            let derniere = fin;
            while fin < lignes.len()
                && fin - derniere < LIGNES_SEULES_MAX
                && lignes[fin].segments.len() == 1
                && ecart(fin) <= ECART_LIBELLE
                && colonnes.iter().any(|&colonne| {
                    (lignes[fin].segments[0].debut - colonne).abs() <= 0.5 * lignes[fin].taille
                })
            {
                fin += 1;
            }
        }
        blocs.push(debut..fin);
        debut = fin;
    }
    blocs
}

/// Les coupures entre les colonnes d'un tableau, de gauche à droite. Le blanc entre deux cases
/// d'une ligne en contient une ; une même coupure sert aux blancs de plusieurs lignes qui se
/// recouvrent : il y en a le moins possible, chacune au milieu de la partie commune des blancs
/// qu'elle sépare. Une case va dans la colonne où elle commence.
fn coupures(lignes: &[Ligne]) -> Vec<f64> {
    let mut blancs: Vec<(f64, f64)> = lignes
        .iter()
        .flat_map(|ligne| {
            ligne
                .segments
                .windows(2)
                .map(|deux| (deux[0].fin.min(deux[1].debut), deux[1].debut))
        })
        .collect();
    // Les blancs qui finissent les premiers d'abord : chaque coupure est placée au plus tard, puis
    // ramenée au milieu de ce que ses blancs ont en commun.
    blancs.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut coupures = Vec::new();
    let mut commun: Option<(f64, f64)> = None;
    for (gauche, droite) in blancs {
        match commun {
            Some((debut, fin)) if gauche <= fin => commun = Some((debut.max(gauche), fin)),
            _ => {
                if let Some((debut, fin)) = commun {
                    coupures.push((debut + fin) / 2.0);
                }
                commun = Some((gauche, droite));
            }
        }
    }
    if let Some((debut, fin)) = commun {
        coupures.push((debut + fin) / 2.0);
    }
    coupures
}

/// Comment le document écrit ses nombres et ses dates : virgule ou point décimal, jour ou mois
/// d'abord. Décidé d'après les cas sans ambiguïté (« 12,50 », « 1.234,56 », « 25/12/2026 ») ; à
/// défaut, à la française.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Usages {
    virgule: bool,
    jour_d_abord: bool,
}

impl Usages {
    fn du_document<'l>(lignes: impl Iterator<Item = &'l Ligne>) -> Self {
        let (mut virgules, mut points, mut jours, mut mois) = (0, 0, 0, 0);
        for segment in lignes.flat_map(|ligne| &ligne.segments) {
            for mot in segment.texte().split_whitespace() {
                match separateur_decimal(mot) {
                    Some(',') => virgules += 1,
                    Some(_) => points += 1,
                    None => {}
                }
                match jour_d_abord(mot) {
                    Some(true) => jours += 1,
                    Some(false) => mois += 1,
                    None => {}
                }
            }
        }
        Usages {
            virgule: virgules >= points,
            jour_d_abord: jours >= mois,
        }
    }

    /// La valeur d'une cellule : une date, un nombre (montant, pourcentage), ou le texte tel quel.
    fn valeur(&self, texte: &str) -> Valeur {
        if let Some((serie, format)) = self.date(texte.trim()) {
            return Valeur::Nombre(serie, Some(format));
        }
        match self.nombre(texte) {
            Some((nombre, format)) => Valeur::Nombre(nombre, format),
            None => Valeur::Texte(texte.to_string()),
        }
    }

    /// Une date (« 25/12/2026 », « 25.12.26 », « 2026-12-25 ») : son numéro de jour pour Excel, et
    /// le format qui l'écrit de même.
    fn date(&self, texte: &str) -> Option<(f64, String)> {
        let ([a, b, c], longueurs, separateur) = parties_de_date(texte)?;
        let s = match separateur {
            '/' => "/",
            '.' => "\\.",
            _ => "\\-",
        };
        let chiffres = |longueur: usize, lettre: &str| lettre.repeat(longueur.min(2));
        if longueurs[0] == 4 {
            let format = format!("yyyy{s}mm{s}dd");
            return Some((serie(a, b, c)?, format));
        }
        let (annee, an) = match longueurs[2] {
            2 if c < 30 => (2000 + c, "yy"),
            2 => (1900 + c, "yy"),
            _ => (c, "yyyy"),
        };
        let jour_d_abord = if a > 12 {
            true
        } else if b > 12 {
            false
        } else {
            self.jour_d_abord
        };
        let (jour, mois, format) = if jour_d_abord {
            (
                a,
                b,
                format!(
                    "{}{s}{}{s}{an}",
                    chiffres(longueurs[0], "d"),
                    chiffres(longueurs[1], "m")
                ),
            )
        } else {
            (
                b,
                a,
                format!(
                    "{}{s}{}{s}{an}",
                    chiffres(longueurs[0], "m"),
                    chiffres(longueurs[1], "d")
                ),
            )
        };
        Some((serie(annee, mois, jour)?, format))
    }

    /// Un nombre écrit dans le document : montant avec sa devise, pourcentage, nombre entier ou
    /// décimal, négatif avec un signe ou entre parenthèses ; et le format qui l'écrit de même
    /// (décimales, milliers, devise, pour cent ; `None` : le format standard). Un code (« 007 ») et
    /// un numéro trop long pour Excel (IBAN, carte) restent du texte.
    fn nombre(&self, texte: &str) -> Option<(f64, Option<String>)> {
        let mut reste = texte.trim();
        let mut negatif = false;
        let parentheses = match reste.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            Some(dedans) => {
                reste = dedans.trim();
                negatif = true;
                true
            }
            None => false,
        };
        let mut devise: Option<(&str, bool, bool)> = None;
        // Un signe, une devise devant, encore un signe (« € -12 »).
        reste = sans_signe(reste, &mut negatif);
        for code in DEVISES_AVANT {
            if let Some(apres) = reste.strip_prefix(code) {
                let espace = apres.starts_with(char::is_whitespace);
                let apres = apres.trim_start();
                if apres.starts_with(|c: char| c.is_ascii_digit() || MOINS.contains(&c)) {
                    devise = Some((code, true, espace));
                    reste = apres;
                    break;
                }
            }
        }
        reste = sans_signe(reste, &mut negatif);
        // Le pour cent, ou une devise derrière.
        let mut pourcent = false;
        if let Some(avant) = reste.strip_suffix('%') {
            pourcent = true;
            reste = avant.trim_end();
        } else if devise.is_none() {
            for code in DEVISES_APRES {
                if let Some(avant) = reste.strip_suffix(code) {
                    let espace = avant.ends_with(char::is_whitespace);
                    let avant = avant.trim_end();
                    if avant.ends_with(|c: char| c.is_ascii_digit()) {
                        devise = Some((code, false, espace));
                        reste = avant;
                        break;
                    }
                }
            }
        }
        let (decimal, autre) = if self.virgule { (',', '.') } else { ('.', ',') };
        let (entiers, decimales, milliers) =
            chiffres_de(reste, decimal).or_else(|| chiffres_de(reste, autre))?;
        let exposant = if pourcent { "e-2" } else { "" };
        let valeur: f64 = format!("{entiers}.{decimales}0{exposant}").parse().ok()?;
        let mut format = String::from(if milliers { "#,##0" } else { "0" });
        if !decimales.is_empty() {
            format.push('.');
            format.push_str(&"0".repeat(decimales.len()));
        }
        // Sans espace avant le signe : tous les tableurs ne la lisent pas dans un format.
        if pourcent {
            format.push('%');
        }
        if let Some((code, avant, espace)) = devise {
            let espace = if espace { "\\ " } else { "" };
            format = if avant {
                format!("\"{code}\"{espace}{format}")
            } else {
                format!("{format}{espace}\"{code}\"")
            };
        }
        if parentheses {
            format = format!("{format};({format})");
        }
        let valeur = if negatif { -valeur } else { valeur };
        Some((valeur, (format != "0").then_some(format)))
    }
}

/// Le texte sans son signe du début (« - », « − », « + ») ; un moins rend le nombre négatif.
fn sans_signe<'t>(texte: &'t str, negatif: &mut bool) -> &'t str {
    if let Some(apres) = texte.strip_prefix(MOINS) {
        *negatif = true;
        apres.trim_start()
    } else if let Some(apres) = texte.strip_prefix('+') {
        apres.trim_start()
    } else {
        texte
    }
}

/// Les chiffres d'un nombre écrit avec `decimal` pour séparateur décimal, les milliers séparés par
/// l'autre séparateur, une espace ou une apostrophe : ses entiers, ses décimales, et s'il groupe
/// les milliers. `None` si ce n'en est pas un, ou si c'est un code (« 007 ») ou un numéro trop long.
fn chiffres_de(texte: &str, decimal: char) -> Option<(String, String, bool)> {
    let separe_les_milliers = |c: char| {
        c == if decimal == ',' { '.' } else { ',' }
            || matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\'' | '\u{2019}')
    };
    let (entiers, decimales) = texte.split_once(decimal).unwrap_or((texte, ""));
    if texte.contains(decimal)
        && (decimales.is_empty() || !decimales.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let groupes: Vec<&str> = entiers.split(separe_les_milliers).collect();
    if groupes
        .iter()
        .any(|groupe| groupe.is_empty() || !groupe.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let milliers = groupes.len() > 1;
    if milliers && !groupes_valides(&groupes) {
        return None;
    }
    let entiers = groupes.concat();
    if entiers.len() > 1 && entiers.starts_with('0') {
        return None;
    }
    if entiers.trim_start_matches('0').len() + decimales.len() > CHIFFRES_MAX {
        return None;
    }
    Some((entiers, decimales.to_string(), milliers))
}

/// Des chiffres groupés par milliers : un premier groupe de un à trois chiffres, puis des groupes
/// de trois.
fn groupes_valides(groupes: &[&str]) -> bool {
    groupes.len() >= 2
        && (1..=3).contains(&groupes[0].len())
        && groupes[1..].iter().all(|groupe| groupe.len() == 3)
        && groupes
            .iter()
            .all(|groupe| groupe.chars().all(|c| c.is_ascii_digit()))
}

/// Le séparateur décimal d'un nombre écrit sans ambiguïté : « 12,50 » (virgule), « 1,234,567 »
/// (point : la virgule y sépare les milliers), « 1.234,56 » (virgule) ; « 1,234 » ne dit rien.
fn separateur_decimal(mot: &str) -> Option<char> {
    let mot = mot.trim_matches(|c: char| !c.is_ascii_digit());
    if !mot
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }
    let autre = |separateur: char| if separateur == ',' { '.' } else { ',' };
    let dernier = mot.chars().rev().find(|c| !c.is_ascii_digit())?;
    let (entiers, decimales) = mot.rsplit_once(dernier)?;
    if entiers.contains(dernier) {
        // Plusieurs fois le même : il sépare les milliers, si les groupes sont bons.
        let groupes: Vec<&str> = mot.split(dernier).collect();
        return (!entiers.contains(autre(dernier)) && groupes_valides(&groupes))
            .then(|| autre(dernier));
    }
    if entiers.contains(autre(dernier)) {
        // « 1.234,56 » : l'autre sépare les milliers, le dernier est décimal.
        let groupes: Vec<&str> = entiers.split(autre(dernier)).collect();
        return groupes_valides(&groupes).then_some(dernier);
    }
    // Un seul séparateur : décimal, sauf devant trois chiffres (« 1,234 » : mille deux cent
    // trente-quatre, ou un virgule deux cent trente-quatre ?).
    (decimales.len() != 3).then_some(dernier)
}

/// Les trois nombres d'une date « 25/12/2026 », « 25.12.26 » ou « 2026-12-25 » (le même
/// séparateur deux fois), leurs longueurs, et ce séparateur.
fn parties_de_date(texte: &str) -> Option<([u32; 3], [usize; 3], char)> {
    let separateur = texte.chars().find(|c| matches!(c, '/' | '.' | '-'))?;
    let morceaux: Vec<&str> = texte.split(separateur).collect();
    if morceaux.len() != 3
        || morceaux
            .iter()
            .any(|morceau| morceau.is_empty() || !morceau.chars().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    let longueurs = [morceaux[0].len(), morceaux[1].len(), morceaux[2].len()];
    if !matches!(
        longueurs,
        [4, 1..=2, 1..=2] | [1..=2, 1..=2, 2] | [1..=2, 1..=2, 4]
    ) {
        return None;
    }
    Some((
        [
            morceaux[0].parse().ok()?,
            morceaux[1].parse().ok()?,
            morceaux[2].parse().ok()?,
        ],
        longueurs,
        separateur,
    ))
}

/// « 25/12/2026 » dit que le jour vient d'abord, « 12/25/2026 » que c'est le mois.
fn jour_d_abord(mot: &str) -> Option<bool> {
    let ([a, b, _], longueurs, _) = parties_de_date(mot)?;
    if longueurs[0] == 4 {
        return None;
    }
    match (a > 12, b > 12) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

/// Le numéro d'un jour pour Excel (jours depuis le 30 décembre 1899), si la date existe.
fn serie(annee: u32, mois: u32, jour: u32) -> Option<f64> {
    let bissextile =
        (annee.is_multiple_of(4) && !annee.is_multiple_of(100)) || annee.is_multiple_of(400);
    let jours = match mois {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissextile => 29,
        2 => 28,
        _ => return None,
    };
    if !(1901..=9999).contains(&annee) || !(1..=jours).contains(&jour) {
        return None;
    }
    let depuis_1970 =
        crate::cms::jours_depuis_1970(i64::from(annee), i64::from(mois), i64::from(jour));
    Some((depuis_1970 + 25_569) as f64)
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use super::*;
    use crate::contenu::{Caractere, Police};
    use crate::essais::{fichier_temporaire, scan};

    fn usages() -> Usages {
        Usages {
            virgule: true,
            jour_d_abord: true,
        }
    }

    fn nombre(valeur: f64, format: &str) -> Valeur {
        Valeur::Nombre(valeur, (!format.is_empty()).then(|| format.to_string()))
    }

    #[test]
    fn lit_les_montants_les_pourcentages_et_les_nombres() {
        let u = usages();
        assert_eq!(u.valeur("2"), nombre(2.0, ""));
        assert_eq!(u.valeur("45,00"), nombre(45.0, "0.00"));
        assert_eq!(u.valeur("1 250,00"), nombre(1250.0, "#,##0.00"));
        assert_eq!(u.valeur("1\u{202f}250,5"), nombre(1250.5, "#,##0.0"));
        assert_eq!(u.valeur("1.234.567,89"), nombre(1_234_567.89, "#,##0.00"));
        assert_eq!(u.valeur("1 377,50 €"), nombre(1377.5, r#"#,##0.00\ "€""#));
        assert_eq!(u.valeur("-12,5 €"), nombre(-12.5, r#"0.0\ "€""#));
        assert_eq!(u.valeur("€ −12"), nombre(-12.0, r#""€"\ 0"#));
        assert_eq!(u.valeur("$1,250.00"), nombre(1250.0, r##""$"#,##0.00"##));
        assert_eq!(
            u.valeur("(1 234,56)"),
            nombre(-1234.56, "#,##0.00;(#,##0.00)")
        );
        assert_eq!(
            u.valeur("150 000 FCFA"),
            nombre(150_000.0, r#"#,##0\ "FCFA""#)
        );
        assert_eq!(u.valeur("12,5 %"), nombre(0.125, "0.0%"));
        assert_eq!(u.valeur("20%"), nombre(0.2, "0%"));
        assert_eq!(u.valeur("33,33 %"), nombre(0.3333, "0.00%"));
        // Un point décimal dans un document à virgules : sans ambiguïté, il est lu.
        assert_eq!(u.valeur("12.5"), nombre(12.5, "0.0"));
        assert_eq!(u.valeur("1.234"), nombre(1234.0, "#,##0"));
        // Codes, numéros, téléphones, versions, heures : du texte.
        for texte in [
            "007",
            "06 12 34 56 78",
            "FR76 3000 6000 0112 3456 7890 189",
            "12345678901234567",
            "1.2.3",
            "14:30",
            "-",
            "€",
            "N° 42",
            "12 x 3",
            "1 250,00 € HT",
            "DA 12",
        ] {
            assert_eq!(u.valeur(texte), Valeur::Texte(texte.into()), "{texte}");
        }
    }

    #[test]
    fn lit_les_dates() {
        let u = usages();
        // 1er janvier 2026 : 46023 jours depuis le 30 décembre 1899.
        assert_eq!(u.valeur("01/01/2026"), nombre(46_023.0, "dd/mm/yyyy"));
        assert_eq!(u.valeur("1/1/2026"), nombre(46_023.0, "d/m/yyyy"));
        assert_eq!(u.valeur("2026-01-01"), nombre(46_023.0, r"yyyy\-mm\-dd"));
        assert_eq!(u.valeur("31.12.25"), nombre(46_022.0, r"dd\.mm\.yy"));
        // Le mois d'abord quand le jour ne peut pas l'être.
        assert_eq!(u.valeur("12/31/2025"), nombre(46_022.0, "mm/dd/yyyy"));
        let americain = Usages {
            jour_d_abord: false,
            ..usages()
        };
        assert_eq!(
            americain.valeur("01/02/2026"),
            nombre(46_024.0, "mm/dd/yyyy")
        );
        for texte in ["31/02/2026", "13/13/2026", "1/2", "2026/1"] {
            assert_eq!(u.valeur(texte), Valeur::Texte(texte.into()), "{texte}");
        }
    }

    #[test]
    fn devine_le_separateur_decimal_et_l_ordre_des_dates() {
        assert_eq!(separateur_decimal("12,50"), Some(','));
        assert_eq!(separateur_decimal("1.234,56"), Some(','));
        assert_eq!(separateur_decimal("1,234,567"), Some('.'));
        assert_eq!(separateur_decimal("(1,234.56)"), Some('.'));
        assert_eq!(separateur_decimal("1,234"), None);
        assert_eq!(separateur_decimal("01.10.2026"), None);
        assert_eq!(separateur_decimal("2026"), None);
        assert_eq!(jour_d_abord("25/12/2026"), Some(true));
        assert_eq!(jour_d_abord("12/25/2026"), Some(false));
        assert_eq!(jour_d_abord("01/02/2026"), None);
    }

    fn police(gras: bool) -> Arc<Police> {
        Arc::new(Police {
            famille: "Arial".into(),
            gras,
            italique: false,
        })
    }

    /// Les caractères d'un texte écrit à partir de `x` sur la ligne `base`, en taille 10, chacun
    /// large de 5 points (espaces comprises) ; `droite` : aligné à droite sur `x`.
    fn ecrire(texte: &str, x: f64, base: f64, gras: bool, droite: bool) -> Vec<Caractere> {
        let x = if droite {
            x - 5.0 * texte.chars().count() as f64
        } else {
            x
        };
        let police = police(gras);
        texte
            .chars()
            .enumerate()
            .map(|(rang, c)| Caractere {
                texte: c.to_string(),
                sens: 0,
                debut: x + rang as f64 * 5.0,
                fin: x + rang as f64 * 5.0 + 5.0,
                ligne: base,
                taille: 10.0,
                police: police.clone(),
                couleur: [0, 0, 0],
                invisible: false,
            })
            .collect()
    }

    /// Une page faite des textes donnés : (x, ligne de base, texte, gras, aligné à droite).
    fn page(textes: &[(f64, f64, &str, bool, bool)]) -> Page {
        Page {
            largeur: 595.0,
            hauteur: 842.0,
            caracteres: textes
                .iter()
                .flat_map(|&(x, base, texte, gras, droite)| ecrire(texte, x, base, gras, droite))
                .collect(),
            ..Page::default()
        }
    }

    /// Les cellules d'une feuille, en texte : « A1=… ».
    fn cellules(feuille: &Feuille) -> Vec<String> {
        feuille
            .lignes
            .iter()
            .enumerate()
            .flat_map(|(rang, ligne)| {
                ligne.iter().map(move |cellule| {
                    let valeur = match &cellule.valeur {
                        Valeur::Texte(texte) => texte.clone(),
                        Valeur::Nombre(nombre, Some(format)) => format!("{nombre} [{format}]"),
                        Valeur::Nombre(nombre, None) => nombre.to_string(),
                    };
                    let colonne = char::from(b'A' + cellule.colonne as u8);
                    format!(
                        "{colonne}{}={valeur}{}",
                        rang + 1,
                        if cellule.gras { " (gras)" } else { "" }
                    )
                })
            })
            .collect()
    }

    /// Une facture : un titre, puis un tableau (montants alignés à droite, un libellé sur deux
    /// lignes, le total sous la colonne des montants).
    fn facture() -> Page {
        page(&[
            (72.0, 100.0, "FACTURE N° 42", true, false),
            (72.0, 130.0, "Désignation", true, false),
            (300.0, 130.0, "Qté", true, false),
            (360.0, 130.0, "Prix", true, false),
            (450.0, 130.0, "Montant", true, false),
            (72.0, 145.0, "Clavier sans fil", false, false),
            (320.0, 145.0, "2", false, true),
            (400.0, 145.0, "45,00", false, true),
            (500.0, 145.0, "90,00", false, true),
            (72.0, 160.0, "Écran 27 pouces", false, false),
            (320.0, 160.0, "1", false, true),
            (400.0, 160.0, "1 250,00", false, true),
            (500.0, 160.0, "1 250,00", false, true),
            (72.0, 175.0, "avec pied réglable", false, false),
            (72.0, 190.0, "Souris", false, false),
            (320.0, 190.0, "3", false, true),
            (400.0, 190.0, "12,50", false, true),
            (500.0, 190.0, "37,50", false, true),
            (360.0, 205.0, "Total", true, false),
            (500.0, 205.0, "1 377,50 €", true, true),
        ])
    }

    #[test]
    fn met_chaque_colonne_d_un_tableau_dans_la_sienne() {
        let classeur = classeur_de(&[facture()], "Facture", false);
        assert_eq!(classeur.feuilles.len(), 1);
        assert_eq!(classeur.feuilles[0].nom, "Page 1");
        assert_eq!(
            cellules(&classeur.feuilles[0]),
            [
                "A1=FACTURE N° 42 (gras)",
                // Ligne vide : le titre est loin du tableau.
                "A3=Désignation (gras)",
                "B3=Qté (gras)",
                "C3=Prix (gras)",
                "D3=Montant (gras)",
                "A4=Clavier sans fil",
                "B4=2",
                "C4=45 [0.00]",
                "D4=90 [0.00]",
                "A5=Écran 27 pouces",
                "B5=1",
                "C5=1250 [#,##0.00]",
                "D5=1250 [#,##0.00]",
                "A6=avec pied réglable",
                "A7=Souris",
                "B7=3",
                "C7=12.5 [0.00]",
                "D7=37.5 [0.00]",
                "C8=Total (gras)",
                r#"D8=1377.5 [#,##0.00\ "€"] (gras)"#,
            ]
        );
    }

    #[test]
    fn la_suite_d_un_libelle_reste_dans_sa_colonne() {
        let page = page(&[
            (72.0, 100.0, "Réf.", true, false),
            (130.0, 100.0, "Désignation", true, false),
            (400.0, 100.0, "Montant", true, false),
            (72.0, 115.0, "A12", false, false),
            (130.0, 115.0, "Prestation de conseil", false, false),
            (450.0, 115.0, "500,00", false, true),
            (72.0, 130.0, "B7", false, false),
            (130.0, 130.0, "Formation des équipes", false, false),
            (450.0, 130.0, "800,00", false, true),
            (130.0, 145.0, "sur deux jours", false, false),
            (72.0, 175.0, "Merci de votre confiance.", false, false),
        ]);
        let classeur = classeur_de(&[page], "Devis", true);
        assert_eq!(classeur.feuilles[0].nom, "Devis");
        let cellules = cellules(&classeur.feuilles[0]);
        assert!(
            cellules.contains(&"B4=sur deux jours".to_string()),
            "{cellules:?}"
        );
        assert!(
            cellules.contains(&"C2=500 [0.00]".to_string()),
            "{cellules:?}"
        );
        // Le texte qui suit, plus loin, revient à la première colonne, après une ligne vide.
        assert_eq!(cellules.last().unwrap(), "A6=Merci de votre confiance.");
    }

    #[test]
    fn recolle_un_montant_coupe_aux_milliers() {
        // « 250,00 » tombe pile sous les autres montants de six caractères, alignés à droite :
        // la ligne est coupée là, puis recollée.
        let mut lignes = Vec::new();
        for (rang, montant) in ["250,00", "300,00", "1 250,00", "450,00"]
            .iter()
            .enumerate()
        {
            let base = 100.0 + 15.0 * rang as f64;
            lignes.push((72.0, base, "Article", false, false));
            lignes.push((300.0, base, *montant, false, true));
        }
        let page = page(&lignes);
        let lues = lignes_de(&page);
        assert!(
            lues.iter().all(|ligne| ligne.segments.len() == 2),
            "{:?}",
            lues.iter()
                .map(|ligne| ligne.segments.iter().map(|s| s.texte()).collect::<Vec<_>>())
                .collect::<Vec<_>>()
        );
        assert_eq!(lues[2].segments[1].texte(), "1 250,00");
    }

    #[test]
    fn lit_un_document_a_l_anglaise() {
        // Le point décimal et le mois d'abord, d'après les cas sans ambiguïté : « 1,234 » est
        // alors mille deux cent trente-quatre.
        let page = page(&[
            (72.0, 100.0, "12/25/2026", false, false),
            (200.0, 100.0, "1,234", false, true),
            (72.0, 115.0, "Total", false, false),
            (200.0, 115.0, "1,250.50", false, true),
        ]);
        let classeur = classeur_de(&[page], "Invoice", false);
        assert_eq!(
            cellules(&classeur.feuilles[0]),
            [
                "A1=46381 [mm/dd/yyyy]",
                "B1=1234 [#,##0]",
                "A2=Total",
                "B2=1250.5 [#,##0.00]"
            ]
        );
    }

    #[test]
    fn une_feuille_par_page_ou_une_seule() {
        let pages = [
            page(&[(72.0, 100.0, "Relevé d'octobre", false, false)]),
            Page::default(),
            page(&[(72.0, 100.0, "Relevé de novembre", false, false)]),
        ];
        let par_page = classeur_de(&pages, "Relevés", false);
        let noms: Vec<&str> = par_page.feuilles.iter().map(|f| f.nom.as_str()).collect();
        assert_eq!(noms, ["Page 1", "Page 3"]);
        let une = classeur_de(&pages, "Relevés", true);
        assert_eq!(une.feuilles.len(), 1);
        assert_eq!(
            cellules(&une.feuilles[0]),
            ["A1=Relevé d'octobre", "A3=Relevé de novembre"]
        );
    }

    /// Un PDF d'une page A4 en Helvetica 10 : (x, distance depuis le haut, texte, gras, aligné à
    /// droite sur x).
    fn pdf(textes: &[(f64, f64, &str, bool, bool)]) -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut document = Document::with_version("1.7");
        let arbre = document.new_object_id();
        let normale = document.add_object(crate::police::police(false));
        let grasse = document.add_object(crate::police::police(true));
        let mut contenu = String::new();
        for &(x, y, texte, gras, droite) in textes {
            let x = if droite {
                x - crate::police::largeur(texte, gras, 10.0)
            } else {
                x
            };
            contenu.push_str(&format!(
                "BT /{} 10 Tf 1 0 0 1 {x:.2} {:.2} Tm {} Tj ET\n",
                if gras { "F2" } else { "F1" },
                842.0 - y,
                crate::police::chaine(texte)
            ));
        }
        let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
        let page = document
            .add_object(dictionary! { "Type" => "Page", "Parent" => arbre, "Contents" => flux });
        document.objects.insert(
            arbre,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => normale, "F2" => grasse } },
            }),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// Les cellules écrites dans une feuille du classeur : (référence, texte ou nombre).
    fn lire_feuille(classeur: &[u8], numero: usize) -> Vec<(String, String)> {
        let mut archive = zip::ZipArchive::new(Cursor::new(classeur.to_vec())).unwrap();
        let mut xml = String::new();
        archive
            .by_name(&format!("xl/worksheets/sheet{numero}.xml"))
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        xml.split(r#"<c r=""#)
            .skip(1)
            .map(|cellule| {
                let (reference, reste) = cellule.split_once('"').unwrap();
                let entre = |debut: &str, fin: &str| {
                    reste
                        .split_once(debut)
                        .and_then(|(_, apres)| apres.split_once(fin))
                        .map(|(valeur, _)| valeur.to_string())
                };
                let valeur = entre(r#"<t xml:space="preserve">"#, "</t>")
                    .or_else(|| entre("<v>", "</v>"))
                    .unwrap();
                (reference.to_string(), valeur)
            })
            .collect()
    }

    #[test]
    fn convertit_un_vrai_pdf_en_classeur() {
        let octets = pdf(&[
            (72.0, 100.0, "Relevé de compte - octobre 2026", true, false),
            (72.0, 130.0, "Date", true, false),
            (150.0, 130.0, "Libellé", true, false),
            (420.0, 130.0, "Débit", true, false),
            (500.0, 130.0, "Crédit", true, false),
            (72.0, 145.0, "01/10/2026", false, false),
            (150.0, 145.0, "Virement salaire", false, false),
            (530.0, 145.0, "2 450,00", false, true),
            (72.0, 160.0, "03/10/2026", false, false),
            (150.0, 160.0, "Loyer octobre", false, false),
            (450.0, 160.0, "850,00", false, true),
            (72.0, 175.0, "15/10/2026", false, false),
            (150.0, 175.0, "Carte - Supermarché", false, false),
            (450.0, 175.0, "1 124,37", false, true),
        ]);
        let classeur = classeur_du_pdf(
            Arc::new(octets),
            "Relevé.pdf",
            OptionsExcel::default(),
            &|_, _| {},
        )
        .unwrap();
        let cellules = lire_feuille(&classeur, 1);
        let valeur = |reference: &str| {
            cellules
                .iter()
                .find(|(r, _)| r == reference)
                .map(|(_, valeur)| valeur.as_str())
        };
        assert_eq!(
            valeur("A1"),
            Some("Relevé de compte - octobre 2026"),
            "{cellules:?}"
        );
        assert_eq!(valeur("B3"), Some("Libellé"), "{cellules:?}");
        // Les dates sont des jours, les montants des nombres, chacun dans sa colonne.
        assert_eq!(valeur("A4"), Some("46296"), "{cellules:?}");
        assert_eq!(valeur("D4"), Some("2450"), "{cellules:?}");
        assert_eq!(valeur("C4"), None, "{cellules:?}");
        assert_eq!(valeur("C5"), Some("850"), "{cellules:?}");
        assert_eq!(valeur("B6"), Some("Carte - Supermarché"), "{cellules:?}");
        assert_eq!(valeur("C6"), Some("1124.37"), "{cellules:?}");
        assert_eq!(cellules.len(), 4 + 3 * 3 + 1, "{cellules:?}");
    }

    #[test]
    fn enregistre_les_classeurs_sans_ecraser() {
        let octets = pdf(&[(72.0, 100.0, "Bonjour", false, false)]);
        let chemin = fichier_temporaire("pdf-en-excel", "Rapport.pdf", &octets);
        let dossier = Path::new(&chemin).parent().unwrap().join("classeurs");
        let _ = std::fs::remove_dir_all(&dossier);
        let dossier = dossier.to_string_lossy().into_owned();
        let sources = vec![chemin];
        let options = OptionsExcel::default();
        let fait = pdf_en_excel(&sources, &dossier, options, |_, _, _, _| {}).unwrap();
        assert_eq!(fait.crees.len(), 1, "{:?}", fait.echecs);
        assert!(fait.crees[0].ends_with("Rapport.xlsx"));
        let encore = pdf_en_excel(&sources, &dossier, options, |_, _, _, _| {}).unwrap();
        assert!(
            encore.crees[0].ends_with("Rapport (2).xlsx"),
            "{:?}",
            encore.crees
        );
        let _ = std::fs::remove_dir_all(&dossier);
    }

    #[test]
    fn un_scan_demande_la_reconnaissance_du_texte() {
        let erreur = classeur_du_pdf(
            Arc::new(scan("Bulletin")),
            "scan.pdf",
            OptionsExcel::default(),
            &|_, _| {},
        )
        .unwrap_err();
        assert!(erreur.message.contains("numérisé"), "{}", erreur.message);
    }

    /// Vision, pour de vrai : le texte d'un scan est reconnu, puis rangé dans la feuille.
    #[cfg(target_os = "macos")]
    #[test]
    fn reconnait_le_texte_d_un_scan() {
        let options = OptionsExcel {
            reconnaitre: true,
            ..OptionsExcel::default()
        };
        let classeur = classeur_du_pdf(
            Arc::new(scan("Bulletin de paie")),
            "scan.pdf",
            options,
            &|_, _| {},
        )
        .unwrap();
        let cellules = lire_feuille(&classeur, 1);
        assert!(
            cellules
                .iter()
                .any(|(_, valeur)| valeur.contains("Bulletin de paie")),
            "{cellules:?}"
        );
    }
}
