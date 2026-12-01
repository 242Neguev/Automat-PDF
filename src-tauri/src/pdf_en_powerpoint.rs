//! PDF en présentation PowerPoint modifiable, sans PowerPoint : chaque page devient une diapositive
//! au même format. Son texte est repris dans des zones de texte modifiables, là où il était
//! (police, taille, gras, italique, couleur, alignement) ; les lignes d'un même paragraphe vont
//! dans une seule zone, qui passe à la ligne aux mêmes mots. Ses images sont posées à leur place,
//! rognées comme sur la page ; ses tracés (formes, fonds, traits, graphiques), rendus en image,
//! forment le fond de la diapositive. Quand une forme est dessinée par-dessus une image (un voile
//! sur une photo), toute la page sans son texte devient le fond : ce qui était devant le reste. Une
//! page dont le texte ne se lit pas (caractères sans équivalent Unicode) est reprise en image.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::contenu::{self, Caractere, ImagePlacee, Images, Page};
use crate::docx::{Alignement, Element, Format, Style};
use crate::erreur::{Echec, Erreur};
use crate::office::{self, Conversions};
use crate::pdf_en_word::{self, Destination, Ligne};
use crate::pptx::{self, Diapositive, Forme, ImagePosee, Presentation, ZoneTexte};
use crate::rendu::{self, FormatImage};
use crate::{fichiers, memoire, volume};

/// Résolution des fonds de diapositive : nets en plein écran.
const DPI_FOND: u32 = 150;
/// Place de la ligne de base dans une ligne de hauteur exacte : aux trois quarts de la ligne, quelle
/// que soit la police. Mesuré le 1er décembre 2026 dans PowerPoint pour Mac (Arial, Calibri, Aptos,
/// Times New Roman ; 18 et 36 points ; lignes de 1 à 2 fois la taille), à un demi-point près ;
/// PowerPoint arrondit aussi la hauteur des lignes au point.
const BASE_DANS_LA_LIGNE: f64 = 0.75;
/// Écart, en tailles de police, entre les fins des lignes d'un paragraphe justifié : elles
/// finissent toutes au même endroit.
const ECART_JUSTIFIE: f64 = 0.05;
/// Hauteur d'une ligne seule, en tailles de police.
const INTERLIGNE_SIMPLE: f64 = 1.2;
/// Largeur d'une espace, en tailles de police (Arial : 0,28 ; Calibri : 0,23).
const ESPACE: f64 = 0.25;
/// Place laissée au bout des lignes d'une zone, en tailles de police et en part de sa largeur :
/// une police à peine plus large ne renvoie pas le dernier mot à la ligne. Dans PowerPoint, une
/// ligne finit à un demi-point de sa fin dans le PDF (mesuré le 1er décembre 2026).
const MARGE_FIN: (f64, f64) = (0.1, 0.004);
/// La même, pour un paragraphe justifié : PowerPoint en élargit les lignes jusqu'au bord de la
/// zone ; plus large que la colonne, un mot de plus y tiendrait.
const MARGE_FIN_JUSTIFIE: (f64, f64) = (0.02, 0.003);
/// Écart, en tailles de police, à partir duquel le blanc qui suit une puce est une tabulation.
const ECART_PUCE: f64 = 0.8;
/// Part d'une image qu'une forme dessinée par-dessus doit couvrir pour compter.
const RECOUVREMENT: f64 = 0.02;

/// Chaque PDF dans « nom.pptx », dans `dossier`, sans écraser un fichier existant.
/// `avancement(fichiers faits, fichiers, pages faites du fichier en cours, ses pages)`.
pub fn pdf_en_powerpoint(
    fichiers: &[String],
    dossier: &str,
    avancement: impl Fn(usize, usize, usize, usize) + Sync,
) -> Result<Conversions, Erreur> {
    volume::autorise("PDF en PowerPoint", fichiers.len())?;
    std::fs::create_dir_all(dossier).map_err(|erreur| {
        Erreur::simple(format!("Impossible d'écrire dans « {dossier} » : {erreur}"))
    })?;
    let sources: Vec<PathBuf> = fichiers.iter().map(PathBuf::from).collect();
    let cibles = office::cibles(&sources, Path::new(dossier), "pptx");
    let mut resultat = Conversions::default();
    for (rang, (source, cible)) in fichiers.iter().zip(cibles).enumerate() {
        avancement(rang, fichiers.len(), 0, 0);
        let nom = crate::operations::nom_de(source);
        let fait = memoire::pdf(source).and_then(|octets| {
            let presentation = presentation_du_pdf(octets, &nom, &|faites, pages| {
                avancement(rang, fichiers.len(), faites, pages)
            })?;
            let cible = cible.to_string_lossy().into_owned();
            fichiers::enregistrer(&cible, &presentation)?;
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

/// La présentation (.pptx) d'un PDF ; `avancement(pages faites, pages)`.
pub fn presentation_du_pdf(
    octets: Arc<Vec<u8>>,
    nom: &str,
    avancement: &(dyn Fn(usize, usize) + Sync),
) -> Result<Vec<u8>, Erreur> {
    let pages = rendu::ouvrir(octets.clone(), nom)?.pages().len();
    let titre = nom
        .rsplit_once('.')
        .map_or(nom, |(debut, _)| debut)
        .to_string();
    let fonds = Fonds::nouveaux(octets.clone(), nom);
    let mut presentation = Presentation {
        titre,
        ..Presentation::default()
    };
    let mut registre = Registre::default();
    contenu::relever_une_a_une(octets, nom, None, Images::Affichees, |numero, page| {
        if presentation.diapositives.is_empty() {
            (presentation.largeur, presentation.hauteur) =
                format_de_diapositive(page.largeur, page.hauteur);
        }
        let cadrage = Cadrage::de(&page, presentation.largeur, presentation.hauteur);
        let diapositive = diapositive_de(&page, numero, &cadrage, &fonds, &mut registre);
        presentation.diapositives.push(diapositive);
        avancement(presentation.diapositives.len(), pages);
        Ok(())
    })?;
    if presentation.diapositives.is_empty() {
        return Err(Erreur::simple("Ce PDF n'a aucune page."));
    }
    presentation.images = registre.images;
    pptx::ecrire(&presentation)
}

/// Le format des diapositives, d'après la première page, dans les limites de PowerPoint.
fn format_de_diapositive(largeur: f64, hauteur: f64) -> (f64, f64) {
    let (largeur, hauteur) = (largeur.max(1.0), hauteur.max(1.0));
    let mut echelle = 1.0_f64;
    if largeur.max(hauteur) > pptx::COTE_MAX {
        echelle = pptx::COTE_MAX / largeur.max(hauteur);
    }
    if largeur.min(hauteur) * echelle < pptx::COTE_MIN {
        echelle = pptx::COTE_MIN / largeur.min(hauteur);
    }
    let cote = |longueur: f64| (longueur * echelle).clamp(pptx::COTE_MIN, pptx::COTE_MAX);
    (cote(largeur), cote(hauteur))
}

/// Place d'une page sur la diapositive : agrandie ou réduite pour y tenir entière, centrée.
#[derive(Debug, Clone, Copy)]
struct Cadrage {
    echelle: f64,
    dx: f64,
    dy: f64,
}

impl Cadrage {
    fn de(page: &Page, largeur: f64, hauteur: f64) -> Self {
        let echelle = (largeur / page.largeur.max(1.0)).min(hauteur / page.hauteur.max(1.0));
        Cadrage {
            echelle,
            dx: (largeur - page.largeur * echelle) / 2.0,
            dy: (hauteur - page.hauteur * echelle) / 2.0,
        }
    }

    /// La page couvre toute la diapositive : son fond peut être celui de la diapositive.
    fn plein(&self) -> bool {
        self.dx.abs() < 0.5 && self.dy.abs() < 0.5
    }

    fn x(&self, x: f64) -> f64 {
        self.dx + x * self.echelle
    }

    fn y(&self, y: f64) -> f64 {
        self.dy + y * self.echelle
    }
}

/// Les images de la présentation, chacune une seule fois.
#[derive(Default)]
struct Registre {
    rangs: HashMap<u128, usize>,
    images: Vec<(Arc<Vec<u8>>, Format)>,
}

impl Registre {
    /// Le rang d'une image de la page ; un JPEG perd ses métadonnées Exif.
    fn rang(&mut self, cle: u128, octets: &Arc<Vec<u8>>, format: Format) -> usize {
        *self.rangs.entry(cle).or_insert_with(|| {
            let octets = match format {
                Format::Jpeg => jpeg_sans_exif(octets).map_or_else(|| octets.clone(), Arc::new),
                Format::Png => octets.clone(),
            };
            self.images.push((octets, format));
            self.images.len() - 1
        })
    }

    fn nouvelle(&mut self, octets: Vec<u8>, format: Format) -> usize {
        self.images.push((Arc::new(octets), format));
        self.images.len() - 1
    }
}

/// Le PDF sans son texte et les pages où il reste quelque chose (`pdf_en_word::sans_le_texte`).
type SansTexte = Option<(Arc<Vec<u8>>, HashSet<usize>)>;

/// Les fonds des diapositives. Le PDF sans son texte (avec ou sans ses images) n'est préparé qu'à
/// la première page qui en a besoin.
struct Fonds {
    octets: Arc<Vec<u8>>,
    nom: String,
    traces: OnceCell<SansTexte>,
    sans_texte: OnceCell<SansTexte>,
}

impl Fonds {
    fn nouveaux(octets: Arc<Vec<u8>>, nom: &str) -> Self {
        Fonds {
            octets,
            nom: nom.to_string(),
            traces: OnceCell::new(),
            sans_texte: OnceCell::new(),
        }
    }

    /// Les seuls tracés de la page, sur blanc (PNG), s'il y en a.
    fn traces(&self, rang: usize) -> Option<Vec<u8>> {
        let (allege, avec_traces) = self
            .traces
            .get_or_init(|| pdf_en_word::sans_le_texte(&self.octets, &self.nom, false))
            .as_ref()?;
        if !avec_traces.contains(&rang) {
            return None;
        }
        rendu::rendre_sur_blanc_si_dessine(allege.clone(), &self.nom, rang, DPI_FOND)
            .ok()
            .flatten()
    }

    /// La page sans son texte : ses tracés et ses images (JPEG).
    fn sans_texte(&self, rang: usize) -> Option<Vec<u8>> {
        let (allege, _) = self
            .sans_texte
            .get_or_init(|| pdf_en_word::sans_le_texte(&self.octets, &self.nom, true))
            .as_ref()?;
        rendu::exporter_page(allege.clone(), &self.nom, rang, DPI_FOND, FormatImage::Jpeg).ok()
    }

    /// La page entière, texte compris (JPEG).
    fn page(&self, rang: usize) -> Option<Vec<u8>> {
        rendu::exporter_page(
            self.octets.clone(),
            &self.nom,
            rang,
            DPI_FOND,
            FormatImage::Jpeg,
        )
        .ok()
    }
}

/// Le fond de la diapositive : celui de la diapositive si la page la couvre entière, sinon une
/// image à la place de la page, derrière tout le reste.
fn poser_fond(diapositive: &mut Diapositive, image: usize, page: &Page, cadrage: &Cadrage) {
    if cadrage.plein() {
        diapositive.fond = Some(image);
    } else {
        diapositive.formes.insert(
            0,
            Forme::Image(ImagePosee {
                image,
                gauche: cadrage.x(0.0),
                haut: cadrage.y(0.0),
                largeur: page.largeur * cadrage.echelle,
                hauteur: page.hauteur * cadrage.echelle,
                ..ImagePosee::default()
            }),
        );
    }
}

/// La diapositive d'une page.
fn diapositive_de(
    page: &Page,
    numero: usize,
    cadrage: &Cadrage,
    fonds: &Fonds,
    registre: &mut Registre,
) -> Diapositive {
    let mut diapositive = Diapositive::default();
    let lisibles: Vec<&Caractere> = page
        .caracteres
        .iter()
        .filter(|caractere| !caractere.texte.trim().is_empty())
        .collect();
    let invisibles = lisibles
        .iter()
        .filter(|caractere| caractere.invisible)
        .count();
    let scan_reconnu = !lisibles.is_empty() && 2 * invisibles > lisibles.len();
    // Une page dont le texte ne se lit pas : en image, telle quelle.
    if page.illisibles > 0 && page.illisibles >= lisibles.len() - invisibles && !scan_reconnu {
        if let Some(image) = fonds.page(numero) {
            let image = registre.nouvelle(image, Format::Jpeg);
            poser_fond(&mut diapositive, image, page, cadrage);
        }
        return diapositive;
    }
    // L'image d'un scan reconnu est remplacée par son texte ; le texte invisible d'une autre page
    // le reste.
    let surface = (page.largeur * page.hauteur).max(1.0);
    let images: Vec<&ImagePlacee> = page
        .images
        .iter()
        .filter(|image| {
            let [gauche, haut, droite, bas] = image.boite_visible();
            let couverture = image.largeur * image.hauteur / surface;
            droite - gauche >= 1.0 && bas - haut >= 1.0 && !(scan_reconnu && couverture > 0.5)
        })
        .collect();
    let texte: Vec<&Caractere> = page
        .caracteres
        .iter()
        .filter(|caractere| scan_reconnu || !caractere.invisible)
        .collect();
    // Une forme dessinée par-dessus une image : toute la page sans son texte sera le fond.
    let mut fond = None;
    let fond_entier = !scan_reconnu && recouvertes(page, &images) && {
        fond = fonds
            .sans_texte(numero)
            .map(|octets| (octets, Format::Jpeg));
        fond.is_some()
    };
    if !fond_entier {
        fond = fonds.traces(numero).map(|octets| (octets, Format::Png));
    }
    if let Some((octets, format)) = fond {
        let image = registre.nouvelle(octets, format);
        poser_fond(&mut diapositive, image, page, cadrage);
    }
    if !fond_entier {
        for image in images {
            let rang = registre.rang(image.cle, &image.octets, image.format);
            diapositive
                .formes
                .push(Forme::Image(image_posee(image, rang, cadrage)));
        }
    }
    for zone in zones_de_texte(texte, page.largeur) {
        diapositive.formes.push(Forme::Texte(cadrer(zone, cadrage)));
    }
    diapositive
}

/// Une forme est-elle dessinée par-dessus l'une des images (un voile sur une photo, une étiquette
/// sur un plan) ? Posée à part, l'image la cacherait.
fn recouvertes(page: &Page, images: &[&ImagePlacee]) -> bool {
    if images.is_empty() {
        return false;
    }
    if page.trop_d_aplats {
        return true;
    }
    images.iter().any(|image| {
        let [gauche, haut, droite, bas] = image.boite_visible();
        let aire = (droite - gauche) * (bas - haut);
        page.aplats.iter().any(|aplat| {
            let commune = (aplat.droite.min(droite) - aplat.gauche.max(gauche)).max(0.0)
                * (aplat.bas.min(bas) - aplat.haut.max(haut)).max(0.0);
            aplat.ordre > image.ordre && commune > RECOUVREMENT * aire && commune > 4.0
        })
    })
}

/// Une image de la page, posée sur la diapositive dans sa partie visible, tournée et retournée
/// comme sur la page (une photo redressée d'après son orientation).
fn image_posee(image: &ImagePlacee, rang: usize, cadrage: &Cadrage) -> ImagePosee {
    let [a, b, c, d, e, f] = image.matrice;
    let (largeur_px, hauteur_px) = (
        f64::from(image.pixels.0.max(1)),
        f64::from(image.pixels.1.max(1)),
    );
    let determinant = a * d - b * c;
    let [gauche, haut, droite, bas] = image.boite_visible();
    if !determinant.is_finite() || determinant.abs() < 1e-12 {
        // Matrice inutilisable : l'image droite, dans sa boîte.
        return ImagePosee {
            image: rang,
            gauche: cadrage.x(gauche),
            haut: cadrage.y(haut),
            largeur: (droite - gauche) * cadrage.echelle,
            hauteur: (bas - haut) * cadrage.echelle,
            ..ImagePosee::default()
        };
    }
    // La partie visible, ramenée aux pixels de l'image.
    let vers_pixels = |x: f64, y: f64| {
        let (x, y) = (x - e, y - f);
        ((d * x - c * y) / determinant, (a * y - b * x) / determinant)
    };
    let coins = [
        vers_pixels(gauche, haut),
        vers_pixels(droite, haut),
        vers_pixels(gauche, bas),
        vers_pixels(droite, bas),
    ];
    let borne = |valeurs: [f64; 4], cote: f64| {
        let petite = valeurs.iter().copied().fold(f64::INFINITY, f64::min);
        let grande = valeurs.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (petite.clamp(0.0, cote), grande.clamp(0.0, cote))
    };
    let (x0, x1) = borne(coins.map(|coin| coin.0), largeur_px);
    let (y0, y1) = borne(coins.map(|coin| coin.1), hauteur_px);
    // Retournée si la matrice change le sens des axes ; la rotation est celle du bord haut.
    let miroir = determinant < 0.0;
    let (ax, ay) = if miroir { (-a, -b) } else { (a, b) };
    let mut rotation = ay.atan2(ax).to_degrees();
    if rotation.abs() < 0.01 {
        rotation = 0.0;
    }
    let largeur = a.hypot(b) * (x1 - x0) * cadrage.echelle;
    let hauteur = c.hypot(d) * (y1 - y0) * cadrage.echelle;
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let (centre_x, centre_y) = (
        cadrage.x(a * mx + c * my + e),
        cadrage.y(b * mx + d * my + f),
    );
    ImagePosee {
        image: rang,
        gauche: centre_x - largeur / 2.0,
        haut: centre_y - hauteur / 2.0,
        largeur,
        hauteur,
        rognage: [
            x0 / largeur_px,
            y0 / hauteur_px,
            1.0 - x1 / largeur_px,
            1.0 - y1 / hauteur_px,
        ]
        .map(|part| part.clamp(0.0, 1.0)),
        rotation,
        miroir,
    }
}

/// Un JPEG sans ses métadonnées Exif (orientation, appareil, lieu de la prise de vue) : l'image se
/// montre telle que la page la dessine, et ces informations ne quittent pas le PDF. `None` s'il
/// n'en a pas, ou si ce n'est pas un JPEG lisible.
fn jpeg_sans_exif(octets: &[u8]) -> Option<Vec<u8>> {
    if !octets.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut sortie = vec![0xFF, 0xD8];
    let mut position = 2;
    let mut retire = false;
    while position + 4 <= octets.len() {
        if octets[position] != 0xFF {
            return None;
        }
        let marqueur = octets[position + 1];
        // Les données de l'image commencent : la suite est recopiée telle quelle.
        if marqueur == 0xDA || marqueur == 0xD9 {
            break;
        }
        let longueur = usize::from(u16::from_be_bytes([
            octets[position + 2],
            octets[position + 3],
        ]));
        let fin = position + 2 + longueur;
        if longueur < 2 || fin > octets.len() {
            return None;
        }
        if marqueur == 0xE1 && octets[position + 4..fin].starts_with(b"Exif\0\0") {
            retire = true;
        } else {
            sortie.extend_from_slice(&octets[position..fin]);
        }
        position = fin;
    }
    if !retire {
        return None;
    }
    sortie.extend_from_slice(&octets[position..]);
    Some(sortie)
}

/// Une zone de texte de la page, placée sur la diapositive.
fn cadrer(mut zone: ZoneTexte, cadrage: &Cadrage) -> ZoneTexte {
    let echelle = cadrage.echelle;
    zone.gauche = cadrage.x(zone.gauche);
    zone.haut = cadrage.y(zone.haut);
    zone.largeur *= echelle;
    zone.hauteur *= echelle;
    zone.retrait *= echelle;
    zone.premiere_ligne *= echelle;
    zone.interligne *= echelle;
    for element in &mut zone.elements {
        if let Element::Texte(_, style) = element {
            style.taille *= echelle;
        }
    }
    arrondir_l_interligne(zone)
}

/// La hauteur des lignes arrondie au point, comme PowerPoint la dessine. Les lignes suivent alors
/// cet écart : la zone se décale pour que l'écart qui reste se partage entre le haut et le bas du
/// paragraphe (sa ligne du milieu tombe juste).
fn arrondir_l_interligne(mut zone: ZoneTexte) -> ZoneTexte {
    let exacte = zone.interligne;
    if exacte <= 0.0 {
        return zone;
    }
    let lignes = (zone.hauteur / exacte).round().max(1.0);
    let arrondie = exacte.round().max(1.0);
    let ecart = arrondie - exacte;
    zone.haut -= BASE_DANS_LA_LIGNE * ecart + ecart * (lignes - 1.0) / 2.0;
    zone.interligne = arrondie;
    zone.hauteur = lignes * arrondie;
    zone
}

/// Un morceau de ligne d'un seul tenant (une ligne, ou une colonne d'une ligne coupée par de grands
/// blancs), dans le repère de son sens d'écriture.
#[derive(Debug, Clone)]
struct Piece {
    base: f64,
    taille: f64,
    debut: f64,
    fin: f64,
    elements: Vec<Element>,
    /// Largeur de son premier mot.
    premier_mot: f64,
    /// Une puce ou un numéro de liste l'ouvre : elle commence un paragraphe.
    puce: bool,
    /// Début du texte qui suit une puce, quand un grand blanc les sépare (une tabulation).
    apres_puce: Option<f64>,
}

/// Le premier mot est-il une puce, même d'une police de symboles (Wingdings) ?
fn est_une_puce(texte: &str, morceaux: &[(String, Style)]) -> bool {
    let premier = texte.split_whitespace().next().unwrap_or_default();
    let symboles = morceaux.first().is_some_and(|(_, style)| {
        let famille = style.famille.to_lowercase();
        ["wingdings", "symbol", "webdings"]
            .iter()
            .any(|nom| famille.contains(nom))
    });
    pdf_en_word::commence_par_une_puce(texte)
        || (premier.chars().count() == 1
            && (symboles || premier.chars().all(|c| !c.is_alphanumeric())))
}

/// Les éléments d'un morceau de ligne ; une tabulation remplace la première espace si `tabulation`.
fn elements_de(morceaux: Vec<(String, Style)>, mut tabulation: bool) -> Vec<Element> {
    let mut elements = Vec::new();
    for (texte, style) in morceaux {
        if tabulation && let Some(position) = texte.find(' ') {
            let (avant, apres) = (&texte[..position], &texte[position + 1..]);
            if !avant.is_empty() {
                elements.push(Element::Texte(avant.to_string(), style.clone()));
            }
            elements.push(Element::Tabulation);
            if !apres.is_empty() {
                elements.push(Element::Texte(apres.to_string(), style));
            }
            tabulation = false;
        } else {
            elements.push(Element::Texte(texte, style));
        }
    }
    elements
}

/// Les morceaux des lignes.
fn pieces_de(lignes: Vec<Ligne>) -> Vec<Piece> {
    let mut pieces = Vec::new();
    for ligne in lignes {
        for segment in ligne.segments {
            let taille = segment
                .morceaux
                .iter()
                .map(|(_, style)| style.taille)
                .fold(0.0, f64::max)
                .max(1.0);
            let texte = segment.texte();
            let puce = est_une_puce(&texte, &segment.morceaux);
            let fin_premier_mot = segment.fin_premier_mot.unwrap_or(segment.fin);
            let apres_puce = segment
                .debut_second_mot
                .filter(|second| puce && second - fin_premier_mot > ECART_PUCE * taille);
            pieces.push(Piece {
                base: ligne.base,
                taille,
                debut: segment.debut,
                fin: segment.fin,
                elements: elements_de(segment.morceaux, apres_puce.is_some()),
                premier_mot: fin_premier_mot - segment.debut,
                puce,
                apres_puce,
            });
        }
    }
    pieces
}

/// Les morceaux d'une ligne justifiée, coupée à ses grands blancs comme les colonnes d'un tableau,
/// recollés : un blanc que le texte d'une ligne voisine recouvre presque entier est celui d'une
/// ligne justifiée ; entre deux colonnes, ou deux cases d'un tableau, le blanc se prolonge d'une
/// ligne à l'autre.
fn recoller_les_lignes_justifiees(mut pieces: Vec<Piece>) -> Vec<Piece> {
    pieces.sort_by(|a, b| a.base.total_cmp(&b.base).then(a.debut.total_cmp(&b.debut)));
    // Les rangées : les morceaux d'une même ligne de base, de gauche à droite.
    let mut rangees: Vec<Vec<Piece>> = Vec::new();
    for piece in pieces {
        match rangees.last_mut() {
            Some(rangee)
                if (piece.base - rangee[0].base).abs()
                    <= 0.4 * piece.taille.min(rangee[0].taille) =>
            {
                rangee.push(piece);
            }
            _ => rangees.push(vec![piece]),
        }
    }
    for rangee in &mut rangees {
        rangee.sort_by(|a, b| a.debut.total_cmp(&b.debut));
    }
    let recouvert = |rangees: &[Vec<Piece>], rang: usize, debut: f64, fin: f64, taille: f64| {
        let base = rangees[rang][0].base;
        rangees.iter().enumerate().any(|(autre, voisine)| {
            let ecart = (voisine[0].base - base).abs();
            autre != rang
                && ecart <= 2.5 * taille
                && (voisine[0].taille - taille).abs() <= 1.5
                && voisine
                    .iter()
                    .map(|piece| (piece.fin.min(fin) - piece.debut.max(debut)).max(0.0))
                    .sum::<f64>()
                    >= 0.6 * (fin - debut)
        })
    };
    let mut recollees = Vec::new();
    for rang in 0..rangees.len() {
        let mut ligne: Vec<Piece> = Vec::new();
        for piece in rangees[rang].clone() {
            if let Some(avant) = ligne.last_mut() {
                let taille = avant.taille.max(piece.taille);
                let blanc = piece.debut - avant.fin;
                if blanc > 0.0
                    && blanc <= 4.0 * taille
                    && recouvert(&rangees, rang, avant.fin, piece.debut, taille)
                {
                    if let Some(Element::Texte(_, style)) = avant.elements.last() {
                        let espace = Element::Texte(" ".into(), style.clone());
                        ajouter(&mut avant.elements, espace);
                    }
                    for element in piece.elements {
                        ajouter(&mut avant.elements, element);
                    }
                    avant.fin = piece.fin;
                    avant.taille = taille;
                    continue;
                }
            }
            ligne.push(piece);
        }
        recollees.extend(ligne);
    }
    recollees
}

fn plus_grande_taille(lignes: &[&Piece]) -> f64 {
    lignes.iter().map(|ligne| ligne.taille).fold(0.0, f64::max)
}

/// Place laissée au bout des lignes d'une zone.
fn marge_fin(taille: f64, largeur: f64) -> f64 {
    MARGE_FIN.0 * taille + MARGE_FIN.1 * largeur
}

/// L'alignement commun des lignes d'un paragraphe : bords gauches (la première ligne peut être en
/// retrait, ou en saillie avec sa puce), centres, ou bords droits ; `None` s'ils n'en ont pas.
fn alignement_de(lignes: &[&Piece]) -> Option<Alignement> {
    let tolerance = 0.6 * plus_grande_taille(lignes);
    let alignes = |valeur: fn(&Piece) -> f64, depuis: usize| {
        lignes[depuis..]
            .iter()
            .all(|ligne| (valeur(ligne) - valeur(lignes[depuis])).abs() <= tolerance)
    };
    if alignes(|ligne| ligne.debut, 0) {
        Some(Alignement::Gauche)
    } else if alignes(|ligne| (ligne.debut + ligne.fin) / 2.0, 0) {
        Some(Alignement::Centre)
    } else if alignes(|ligne| ligne.fin, 0) {
        Some(Alignement::Droite)
    } else if lignes.len() >= 2
        && alignes(|ligne| ligne.debut, 1)
        && (lignes[0].debut - lignes[1].debut).abs() <= 6.0 * plus_grande_taille(lignes)
    {
        Some(Alignement::Gauche)
    } else {
        None
    }
}

/// PowerPoint, avec les mêmes polices, coupera-t-il les lignes de la zone aux mêmes mots ? Le
/// premier mot de chaque ligne ne doit pas tenir au bout de la précédente, avec de la marge.
fn memes_retours_a_la_ligne(lignes: &[&Piece], alignement: Alignement) -> bool {
    let taille = plus_grande_taille(lignes);
    let gauche = lignes
        .iter()
        .map(|ligne| ligne.debut)
        .fold(f64::INFINITY, f64::min);
    let droite = lignes
        .iter()
        .map(|ligne| ligne.fin)
        .fold(f64::NEG_INFINITY, f64::max);
    let marge = marge_fin(taille, droite - gauche);
    lignes.windows(2).all(|paire| {
        let (avant, apres) = (paire[0], paire[1]);
        let place = match alignement {
            Alignement::Centre | Alignement::Droite => {
                droite - gauche + marge - (avant.fin - avant.debut)
            }
            Alignement::Gauche | Alignement::Justifie => droite + marge - avant.fin,
        };
        place + 0.1 * taille < ESPACE * apres.taille + apres.premier_mot
    })
}

/// Un seul mot : une case de tableau, une étiquette. Une ligne pleine d'un paragraphe en a
/// plusieurs.
fn un_seul_mot(piece: &Piece) -> bool {
    !piece.elements.iter().any(|element| match element {
        Element::Texte(texte, _) => texte.trim().contains(char::is_whitespace),
        Element::Tabulation => true,
    })
}

/// La pièce continue-t-elle le paragraphe ? Même taille, écart régulier entre les lignes, dans la
/// même colonne, un alignement commun, pas de puce, et PowerPoint couperait les lignes aux mêmes
/// mots.
fn continue_le_paragraphe(bloc: &[Piece], piece: &Piece) -> bool {
    let derniere = &bloc[bloc.len() - 1];
    if piece.puce || (derniere.taille - piece.taille).abs() > 1.0 || un_seul_mot(derniere) {
        return false;
    }
    let taille = derniere.taille.max(piece.taille);
    let ecart = piece.base - derniere.base;
    if !(0.9 * taille..=1.75 * taille).contains(&ecart) {
        return false;
    }
    if bloc.len() >= 2 && (ecart - (bloc[1].base - bloc[0].base)).abs() > 0.2 * taille {
        return false;
    }
    if piece.debut >= derniere.fin || piece.fin <= derniere.debut {
        return false;
    }
    let lignes: Vec<&Piece> = bloc.iter().chain(std::iter::once(piece)).collect();
    alignement_de(&lignes).is_some_and(|alignement| memes_retours_a_la_ligne(&lignes, alignement))
}

/// Les pièces groupées en paragraphes, de haut en bas : chacune rejoint le paragraphe dont elle
/// continue la dernière ligne, dans sa colonne, sinon elle en ouvre un.
fn paragraphes(mut pieces: Vec<Piece>) -> Vec<Vec<Piece>> {
    pieces.sort_by(|a, b| a.base.total_cmp(&b.base).then(a.debut.total_cmp(&b.debut)));
    let mut blocs: Vec<Vec<Piece>> = Vec::new();
    let mut ouverts: Vec<usize> = Vec::new();
    for piece in pieces {
        ouverts.retain(|&rang| {
            let derniere = &blocs[rang][blocs[rang].len() - 1];
            piece.base - derniere.base <= 2.0 * derniere.taille.max(piece.taille)
        });
        match ouverts
            .iter()
            .copied()
            .find(|&rang| continue_le_paragraphe(&blocs[rang], &piece))
        {
            Some(rang) => blocs[rang].push(piece),
            None => {
                ouverts.push(blocs.len());
                blocs.push(vec![piece]);
            }
        }
    }
    blocs
}

fn ajouter(elements: &mut Vec<Element>, element: Element) {
    match (elements.last_mut(), element) {
        (Some(Element::Texte(avant, son_style)), Element::Texte(texte, style))
            if *son_style == style =>
        {
            avant.push_str(&texte);
        }
        (_, element) => elements.push(element),
    }
}

/// La zone de texte d'un paragraphe, sur la page affichée ; `sens` : son sens d'écriture, en
/// quarts de tour.
fn zone_de(bloc: &[Piece], sens: u8, largeur_page: f64) -> ZoneTexte {
    let lignes: Vec<&Piece> = bloc.iter().collect();
    let taille = plus_grande_taille(&lignes);
    let gauche = bloc
        .iter()
        .map(|ligne| ligne.debut)
        .fold(f64::INFINITY, f64::min);
    let droite = bloc
        .iter()
        .map(|ligne| ligne.fin)
        .fold(f64::NEG_INFINITY, f64::max);
    let nombre = bloc.len();
    let interligne = if nombre >= 2 {
        pdf_en_word::mediane(
            bloc.windows(2)
                .map(|deux| deux[1].base - deux[0].base)
                .collect(),
        )
    } else {
        INTERLIGNE_SIMPLE * taille
    };
    let mut alignement = if nombre >= 2 {
        alignement_de(&lignes).unwrap_or(Alignement::Gauche)
    } else {
        // Une ligne seule, au milieu de la page : un titre centré.
        let centre = (gauche + droite) / 2.0;
        let tolerance = taille.max(0.02 * largeur_page);
        if sens == 0 && (centre - largeur_page / 2.0).abs() <= tolerance && gauche > 2.0 * taille {
            Alignement::Centre
        } else {
            Alignement::Gauche
        }
    };
    if alignement == Alignement::Gauche
        && nombre >= 3
        && bloc[..nombre - 1]
            .iter()
            .all(|ligne| droite - ligne.fin <= ECART_JUSTIFIE * taille)
    {
        alignement = Alignement::Justifie;
    }
    let marge = if alignement == Alignement::Justifie {
        MARGE_FIN_JUSTIFIE.0 * taille + MARGE_FIN_JUSTIFIE.1 * (droite - gauche)
    } else {
        marge_fin(taille, droite - gauche)
    };
    let largeur = droite - gauche + marge;
    let gauche_zone = match alignement {
        Alignement::Centre => gauche - marge / 2.0,
        Alignement::Droite => gauche - marge,
        Alignement::Gauche | Alignement::Justifie => gauche,
    };
    let (mut retrait, mut premiere_ligne) = (0.0, 0.0);
    if matches!(alignement, Alignement::Gauche | Alignement::Justifie) {
        if nombre >= 2 {
            retrait = bloc[1..]
                .iter()
                .map(|ligne| ligne.debut)
                .fold(f64::INFINITY, f64::min)
                - gauche;
            premiere_ligne = bloc[0].debut - gauche - retrait;
        } else if let Some(texte) = bloc[0].apres_puce {
            retrait = texte - gauche;
            premiere_ligne = -retrait;
        }
    }
    let mut elements = Vec::new();
    for (rang, ligne) in bloc.iter().enumerate() {
        // Les lignes jointes par une espace, sauf après un trait d'union.
        if rang > 0
            && let Some(Element::Texte(avant, style)) = elements.last()
            && !avant.ends_with('-')
        {
            let espace = Element::Texte(" ".into(), style.clone());
            ajouter(&mut elements, espace);
        }
        for element in &ligne.elements {
            ajouter(&mut elements, element.clone());
        }
    }
    let hauteur = nombre as f64 * interligne;
    let haut = bloc[0].base - BASE_DANS_LA_LIGNE * interligne;
    // Le centre de la zone, du repère de son sens d'écriture à la page affichée.
    let (u, v) = (gauche_zone + largeur / 2.0, haut + hauteur / 2.0);
    let (x, y) = match sens % 4 {
        0 => (u, v),
        1 => (-v, u),
        2 => (-u, -v),
        _ => (v, -u),
    };
    ZoneTexte {
        gauche: x - largeur / 2.0,
        haut: y - hauteur / 2.0,
        largeur,
        hauteur,
        quarts: sens % 4,
        a_la_ligne: nombre >= 2,
        alignement,
        retrait,
        premiere_ligne,
        interligne,
        elements,
    }
}

/// Les zones de texte d'une page, sens d'écriture après sens d'écriture.
fn zones_de_texte(caracteres: Vec<&Caractere>, largeur_page: f64) -> Vec<ZoneTexte> {
    let mut zones = Vec::new();
    for sens in 0..4 {
        let du_sens: Vec<&Caractere> = caracteres
            .iter()
            .copied()
            .filter(|caractere| caractere.sens == sens)
            .collect();
        if du_sens.is_empty() {
            continue;
        }
        let pieces = recoller_les_lignes_justifiees(pieces_de(pdf_en_word::lignes_pour(
            du_sens,
            Destination::Diapositive,
        )));
        for bloc in paragraphes(pieces) {
            zones.push(zone_de(&bloc, sens, largeur_page));
        }
    }
    zones
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contenu::{Aplat, Police};
    use crate::pptx::tests::{bien_forme, lire};

    fn police(famille: &str) -> Arc<Police> {
        Arc::new(Police {
            famille: famille.into(),
            gras: false,
            italique: false,
        })
    }

    /// Les caractères d'un texte écrit à partir de `x` sur la ligne `base`, chacun large d'une
    /// demi-taille (espaces comprises), dans le sens `sens`.
    fn ecrire(texte: &str, x: f64, base: f64, taille: f64, sens: u8) -> Vec<Caractere> {
        let arial = police("Arial");
        texte
            .chars()
            .enumerate()
            .map(|(rang, c)| {
                let debut = x + rang as f64 * taille / 2.0;
                Caractere {
                    texte: c.to_string(),
                    sens,
                    debut,
                    fin: debut + taille / 2.0,
                    ligne: base,
                    taille,
                    police: arial.clone(),
                    couleur: [255, 255, 255],
                    invisible: false,
                }
            })
            .collect()
    }

    fn zones(caracteres: &[Caractere]) -> Vec<ZoneTexte> {
        zones_de_texte(caracteres.iter().collect(), 960.0)
    }

    fn texte(zone: &ZoneTexte) -> String {
        zone.elements
            .iter()
            .map(|element| match element {
                Element::Texte(texte, _) => texte.as_str(),
                Element::Tabulation => "\t",
            })
            .collect()
    }

    #[test]
    fn met_chaque_colonne_en_paragraphes_qui_passent_a_la_ligne_aux_memes_mots() {
        // Deux colonnes de deux lignes (taille 20, chaque caractère large de 10) ; la première
        // ligne de chacune est pleine : « suite » (50) ne tient pas au bout.
        let mut caracteres = Vec::new();
        caracteres.extend(ecrire("Les ventes montent", 60.0, 200.0, 20.0, 0));
        caracteres.extend(ecrire("suite", 60.0, 224.0, 20.0, 0));
        caracteres.extend(ecrire("Les achats baissent", 500.0, 200.0, 20.0, 0));
        caracteres.extend(ecrire("encore", 500.0, 224.0, 20.0, 0));
        let zones = zones(&caracteres);
        assert_eq!(zones.len(), 2, "{zones:?}");
        assert_eq!(texte(&zones[0]), "Les ventes montent suite");
        assert_eq!(texte(&zones[1]), "Les achats baissent encore");
        let zone = &zones[0];
        assert!(zone.a_la_ligne);
        assert_eq!(zone.alignement, Alignement::Gauche);
        assert_eq!(zone.interligne, 24.0);
        assert!((zone.gauche - 60.0).abs() < 1e-9, "{}", zone.gauche);
        // Ligne de base aux trois quarts de la ligne : 200 - 0,75 × 24.
        assert!((zone.haut - 182.0).abs() < 1e-9, "{}", zone.haut);
        assert_eq!(zone.hauteur, 48.0);
        // La ligne la plus longue (180), plus une marge de 0,1 taille et 0,4 %.
        assert!(
            (zone.largeur - (180.0 + 2.0 + 0.72)).abs() < 1e-9,
            "{}",
            zone.largeur
        );
        // Blanc sur la diapositive comme sur la page : le fond est gardé.
        assert!(
            matches!(&zone.elements[0], Element::Texte(_, style) if style.couleur == [255, 255, 255])
        );
    }

    #[test]
    fn arrondit_la_hauteur_des_lignes_au_point_comme_powerpoint() {
        let zone = ZoneTexte {
            haut: 100.0,
            hauteur: 6.0 * 25.5,
            interligne: 25.5,
            ..ZoneTexte::default()
        };
        let arrondie = arrondir_l_interligne(zone);
        assert_eq!((arrondie.interligne, arrondie.hauteur), (26.0, 156.0));
        // Lignes de base attendues à 100 + 0,75 × 25,5 + k × 25,5 ; dessinées à haut + 0,75 × 26
        // + k × 26 : la troisième et la quatrième encadrent l'écart nul.
        let ecarts: Vec<f64> = (0..6)
            .map(|k| {
                let k = f64::from(k);
                arrondie.haut + 0.75 * 26.0 + k * 26.0 - (100.0 + 0.75 * 25.5 + k * 25.5)
            })
            .collect();
        assert!(
            (ecarts[0] + 1.25).abs() < 1e-9 && (ecarts[5] - 1.25).abs() < 1e-9,
            "{ecarts:?}"
        );
        // Une hauteur entière ne change rien.
        let entiere = arrondir_l_interligne(ZoneTexte {
            haut: 10.0,
            hauteur: 48.0,
            interligne: 24.0,
            ..ZoneTexte::default()
        });
        assert_eq!(
            (entiere.haut, entiere.interligne, entiere.hauteur),
            (10.0, 24.0, 48.0)
        );
    }

    #[test]
    fn laisse_a_part_des_lignes_courtes_qu_un_mot_rejoindrait() {
        // « Le » (20) tiendrait au bout de « Bonjour, » : ce sont deux paragraphes.
        let mut caracteres = ecrire("Bonjour,", 60.0, 200.0, 20.0, 0);
        caracteres.extend(ecrire("Le service RH", 60.0, 224.0, 20.0, 0));
        let zones = zones(&caracteres);
        assert_eq!(zones.len(), 2);
        assert!(!zones[0].a_la_ligne);
        assert_eq!(texte(&zones[1]), "Le service RH");
    }

    #[test]
    fn centre_un_titre_et_garde_la_tabulation_d_une_puce() {
        // Titre de deux lignes centrées sur 480 ; la seconde, plus courte.
        let mut caracteres = ecrire("Rapport annuel des ventes", 355.0, 100.0, 20.0, 0);
        caracteres.extend(ecrire("de 2026", 445.0, 124.0, 20.0, 0));
        // Puce suivie d'un grand blanc : le texte commence à 100.
        caracteres.extend(ecrire("•", 72.0, 300.0, 20.0, 0));
        caracteres.extend(ecrire("Clients fidèles", 100.0, 300.0, 20.0, 0));
        let zones = zones(&caracteres);
        assert_eq!(zones.len(), 2, "{zones:?}");
        assert_eq!(texte(&zones[0]), "Rapport annuel des ventes de 2026");
        assert_eq!(zones[0].alignement, Alignement::Centre);
        let centre = zones[0].gauche + zones[0].largeur / 2.0;
        assert!((centre - 480.0).abs() < 1e-9, "{centre}");
        let puce = &zones[1];
        assert_eq!(texte(puce), "•\tClients fidèles");
        assert!((puce.gauche - 72.0).abs() < 1e-9 && (puce.retrait - 28.0).abs() < 1e-9);
        assert!((puce.premiere_ligne + 28.0).abs() < 1e-9, "{puce:?}");
        assert!(!puce.a_la_ligne);
    }

    #[test]
    fn tourne_le_texte_ecrit_dans_un_autre_sens() {
        // Écrit de bas en haut (trois quarts de tour) : dans son repère, x = -y de la page et
        // y = x ; « Note » (40 de long) sur la ligne de base 30 commence à y = 500 sur la page.
        let caracteres = ecrire("Note", -500.0, 30.0, 20.0, 3);
        let zones = zones(&caracteres);
        let zone = &zones[0];
        assert_eq!(zone.quarts, 3);
        // Zone de 42,16 × 24 dans son repère ; son centre, de (-478,92 ; 24) dans le repère du
        // texte, va en (24 ; 478,92) sur la page : la zone couvre x de 12 à 36.
        let (cx, cy) = (
            zone.gauche + zone.largeur / 2.0,
            zone.haut + zone.hauteur / 2.0,
        );
        assert!(
            (cx - 24.0).abs() < 1e-6 && (cy - 478.92).abs() < 1e-6,
            "{cx} {cy}"
        );
    }

    /// Des mots écrits chacun à sa place sur la ligne `base`, chacun suivi d'une espace écrite
    /// (large d'une demi-taille), sauf le dernier et ceux marqués `false`.
    fn mots(mots: &[(&str, f64, bool)], base: f64, taille: f64) -> Vec<Caractere> {
        let mut caracteres = Vec::new();
        for (mot, x, espace) in mots {
            let mut ecrit = ecrire(mot, *x, base, taille, 0);
            if *espace {
                let fin = ecrit.last().unwrap().fin;
                ecrit.extend(ecrire(" ", fin, base, taille, 0));
            }
            caracteres.extend(ecrit);
        }
        caracteres
    }

    #[test]
    fn recolle_une_ligne_justifiee_mais_pas_les_colonnes_d_un_tableau() {
        // Deux colonnes : à gauche, une ligne pleine puis une ligne justifiée aux grands blancs
        // (2,5 tailles) ; à droite, à partir de 400, une autre colonne.
        let mut caracteres = ecrire("Les chiffres de cette année", 60.0, 176.0, 20.0, 0);
        caracteres.extend(ecrire("sont bons", 400.0, 176.0, 20.0, 0));
        caracteres.extend(mots(
            &[
                ("Les", 60.0, true),
                ("ventes", 140.0, true),
                ("montent", 240.0, false),
                ("vite", 400.0, false),
            ],
            200.0,
            20.0,
        ));
        // Plus bas, une rangée de tableau sous son en-tête : les blancs se prolongent ; chaque case
        // reste à part.
        caracteres.extend(mots(
            &[("Mois", 60.0, true), ("Total", 300.0, false)],
            400.0,
            20.0,
        ));
        caracteres.extend(mots(
            &[("Mai", 60.0, true), ("120", 300.0, false)],
            424.0,
            20.0,
        ));
        let textes: Vec<String> = zones(&caracteres).iter().map(texte).collect();
        assert_eq!(
            textes,
            [
                "Les chiffres de cette année Les ventes montent",
                "sont bons vite",
                "Mois",
                "Total",
                "Mai",
                "120"
            ]
        );
        // PDF en Word, lui, garde les colonnes d'un tableau à ces grands blancs.
        let lignes = pdf_en_word::lignes(caracteres.iter().collect());
        assert_eq!(lignes[1].segments.len(), 4);
    }

    /// Où PowerPoint dessine le point (u, v) de l'image posée (0 à 1 depuis son coin haut gauche,
    /// partie rognée exclue) : retournée dans son cadre, puis tournée autour de son centre.
    fn dessine(posee: &ImagePosee, u: f64, v: f64) -> (f64, f64) {
        let u = if posee.miroir { 1.0 - u } else { u };
        let (cx, cy) = (
            posee.gauche + posee.largeur / 2.0,
            posee.haut + posee.hauteur / 2.0,
        );
        let (dx, dy) = (
            posee.gauche + u * posee.largeur - cx,
            posee.haut + v * posee.hauteur - cy,
        );
        let angle = posee.rotation.to_radians();
        (
            cx + dx * angle.cos() - dy * angle.sin(),
            cy + dx * angle.sin() + dy * angle.cos(),
        )
    }

    #[test]
    fn tourne_et_retourne_une_image_comme_sur_la_page() {
        // Une image de 40 × 20 pixels dessinée de quatre façons : tournée d'un quart de tour (une
        // photo redressée d'après son orientation), de trois quarts, retournée, retournée et tournée ;
        // la dernière, rognée par une découpe.
        let matrices = [
            [0.0, 5.0, -5.0, 0.0, 300.0, 100.0],
            [0.0, -5.0, 5.0, 0.0, 200.0, 300.0],
            [-5.0, 0.0, 0.0, 5.0, 400.0, 100.0],
            [0.0, 5.0, 5.0, 0.0, 200.0, 100.0],
        ];
        let page = Page {
            largeur: 960.0,
            hauteur: 540.0,
            ..Page::default()
        };
        let cadrage = Cadrage::de(&page, 960.0, 540.0);
        for (rang, matrice) in matrices.into_iter().enumerate() {
            let [a, b, c, d, e, f] = matrice;
            let vers_page = |x: f64, y: f64| (a * x + c * y + e, b * x + d * y + f);
            let coins =
                [(0.0, 0.0), (40.0, 0.0), (0.0, 20.0), (40.0, 20.0)].map(|(x, y)| vers_page(x, y));
            let gauche = coins.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
            let haut = coins.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
            let droite = coins.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max);
            let bas = coins.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max);
            let mut image = ImagePlacee {
                gauche,
                haut,
                largeur: droite - gauche,
                hauteur: bas - haut,
                pixels: (40, 20),
                matrice,
                ..image(1)
            };
            if rang == 3 {
                // La découpe garde la moitié haute de la page dessinée.
                image.visible = Some([gauche, haut, droite, (haut + bas) / 2.0]);
            }
            let posee = image_posee(&image, 0, &cadrage);
            let [l, t, r, bas_rogne] = posee.rognage;
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.3, 0.6)] {
                let pixel = (
                    40.0 * (l + u * (1.0 - l - r)),
                    20.0 * (t + v * (1.0 - t - bas_rogne)),
                );
                let attendu = vers_page(pixel.0, pixel.1);
                let dessine = dessine(&posee, u, v);
                assert!(
                    (attendu.0 - dessine.0).abs() < 1e-6 && (attendu.1 - dessine.1).abs() < 1e-6,
                    "matrice {rang}, ({u}, {v}) : {attendu:?} attendu, {dessine:?} dessiné ({posee:?})"
                );
            }
        }
    }

    #[test]
    fn retire_les_metadonnees_exif_d_un_jpeg() {
        let segment = |marqueur: u8, contenu: &[u8]| {
            let longueur = (contenu.len() + 2) as u16;
            let mut octets = vec![0xFF, marqueur];
            octets.extend(longueur.to_be_bytes());
            octets.extend(contenu);
            octets
        };
        let jfif = segment(0xE0, b"JFIF\0\x01\x01");
        let exif = segment(0xE1, b"Exif\0\0MM\0*orientation");
        let image = [0xFF, 0xDA, 0x00, 0x02, 1, 2, 3, 0xFF, 0xD9];
        let avec: Vec<u8> = [&[0xFF, 0xD8][..], &jfif, &exif, &image].concat();
        let sans: Vec<u8> = [&[0xFF, 0xD8][..], &jfif, &image].concat();
        assert_eq!(jpeg_sans_exif(&avec), Some(sans.clone()));
        assert_eq!(jpeg_sans_exif(&sans), None);
        assert_eq!(jpeg_sans_exif(b"PNG"), None);
    }

    fn image(ordre: usize) -> ImagePlacee {
        ImagePlacee {
            gauche: 100.0,
            haut: 100.0,
            largeur: 200.0,
            hauteur: 100.0,
            octets: Arc::new(vec![1]),
            format: Format::Png,
            cle: 1,
            pixels: (20, 10),
            ordre,
            matrice: [10.0, 0.0, 0.0, 10.0, 100.0, 100.0],
            visible: None,
        }
    }

    fn aplat(ordre: usize, gauche: f64, haut: f64, droite: f64, bas: f64) -> Aplat {
        Aplat {
            ordre,
            gauche,
            haut,
            droite,
            bas,
        }
    }

    #[test]
    fn voit_une_forme_dessinee_par_dessus_une_image() {
        let photo = image(5);
        let mut page = Page {
            largeur: 960.0,
            hauteur: 540.0,
            // Le fond de la page, dessiné avant ; un filet qui touche à peine la photo, après.
            aplats: vec![
                aplat(1, 0.0, 0.0, 960.0, 540.0),
                aplat(6, 0.0, 199.0, 960.0, 200.5),
            ],
            ..Page::default()
        };
        assert!(!recouvertes(&page, &[&photo]));
        // Un voile sur la moitié de la photo, dessiné après elle.
        page.aplats.push(aplat(7, 100.0, 150.0, 300.0, 200.0));
        assert!(recouvertes(&page, &[&photo]));
        assert!(!recouvertes(&page, &[]));
    }

    #[test]
    fn rogne_une_image_decoupee_et_la_cadre_sur_la_diapositive() {
        let mut photo = image(1);
        photo.visible = Some([150.0, 100.0, 250.0, 175.0]);
        let page = Page {
            largeur: 480.0,
            hauteur: 270.0,
            ..Page::default()
        };
        // Page deux fois plus petite que la diapositive.
        let cadrage = Cadrage::de(&page, 960.0, 540.0);
        let posee = image_posee(&photo, 0, &cadrage);
        assert_eq!(
            (posee.gauche, posee.haut, posee.largeur, posee.hauteur),
            (300.0, 200.0, 200.0, 150.0)
        );
        assert_eq!(posee.rognage, [0.25, 0.0, 0.25, 0.25]);
        // Une page A4 sur une diapositive en largeur : réduite et centrée.
        let a4 = Page {
            largeur: 595.0,
            hauteur: 842.0,
            ..Page::default()
        };
        let cadrage = Cadrage::de(&a4, 960.0, 540.0);
        assert!(!cadrage.plein());
        assert!((cadrage.x(595.0) + cadrage.dx - 960.0).abs() < 1e-9);
        assert_eq!(format_de_diapositive(10_000.0, 100.0), (4032.0, 72.0));
    }

    /// Une diapositive de 960 × 540 points comme en exporte un logiciel de présentation : un
    /// bandeau bleu, un titre blanc, deux puces, une photo ; puis la même photo sous un voile noir,
    /// avec une légende blanche.
    fn pdf_diapositives() -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut document = Document::with_version("1.5");
        let arbre = document.new_object_id();
        let police = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let pixels: Vec<u8> = (0..16).flat_map(|n| [n * 16, 128, 255 - n * 16]).collect();
        let photo = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 4,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            },
            pixels,
        ));
        let contenus = [
            "0.2 0.3 0.6 rg 0 440 960 100 re f BT /F1 36 Tf 1 1 1 rg 60 470 Td (Bilan 2026) Tj ET \
             BT /F1 24 Tf 0 0 0 rg 60 380 Td (\\225 Ventes en hausse) Tj 0 -30 Td (\\225 Clients fid\\350les) Tj ET \
             q 300 0 0 200 600 100 cm /Im1 Do Q",
            "q 300 0 0 200 600 100 cm /Im1 Do Q 0 0 0 rg 600 100 300 80 re f \
             BT /F1 24 Tf 1 1 1 rg 620 130 Td (Photo) Tj ET",
        ];
        let mut pages = Vec::new();
        for contenu in contenus {
            let flux =
                document.add_object(Stream::new(dictionary! {}, contenu.as_bytes().to_vec()));
            pages.push(Object::Reference(document.add_object(
                dictionary! { "Type" => "Page", "Parent" => arbre, "Contents" => flux },
            )));
        }
        document.objects.insert(
            arbre,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => pages, "Count" => 2,
                "MediaBox" => vec![0.into(), 0.into(), 960.into(), 540.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F1" => police },
                    "XObject" => dictionary! { "Im1" => photo },
                },
            }),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    #[test]
    fn convertit_des_diapositives_en_presentation_modifiable() {
        let pages = std::sync::Mutex::new(Vec::new());
        let archive = presentation_du_pdf(
            Arc::new(pdf_diapositives()),
            "Bilan.pdf",
            &|faites, total| pages.lock().unwrap().push((faites, total)),
        )
        .unwrap();
        assert_eq!(*pages.lock().unwrap(), [(1, 2), (2, 2)]);
        assert!(
            lire(&archive, "ppt/presentation.xml")
                .contains(r#"<p:sldSz cx="12192000" cy="6858000"/>"#)
        );
        assert!(lire(&archive, "docProps/core.xml").contains("<dc:title>Bilan</dc:title>"));
        let premiere = lire(&archive, "ppt/slides/slide1.xml");
        bien_forme(&premiere);
        // Le bandeau en fond ; la photo posée à part, à sa place (600 ; 240), 300 × 200.
        assert!(premiere.contains("<p:bg>"));
        assert!(
            premiere
                .contains(r#"<a:off x="7620000" y="3048000"/><a:ext cx="3810000" cy="2540000"/>"#)
        );
        // Le titre blanc et les deux puces, modifiables.
        assert!(premiere.contains("<a:t>Bilan 2026</a:t>"));
        assert!(premiere.contains(r#"sz="3600" dirty="0"><a:solidFill><a:srgbClr val="FFFFFF"/>"#));
        assert!(premiere.contains("<a:t>• Ventes en hausse</a:t>"));
        assert!(premiere.contains("<a:t>• Clients fidèles</a:t>"));
        let relations = lire(&archive, "ppt/slides/_rels/slide1.xml.rels");
        assert!(relations.contains(".png\""));
        // Le fond est opaque, sur blanc : une image en couleurs sans transparence (type 2).
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive.as_slice())).unwrap();
        let mut fond = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name("ppt/media/image1.png").unwrap(), &mut fond)
            .unwrap();
        assert_eq!(fond[25], 2);
        // Sous le voile, la photo fait partie du fond (la page sans son texte) ; la légende reste
        // du texte.
        let seconde = lire(&archive, "ppt/slides/slide2.xml");
        bien_forme(&seconde);
        assert!(seconde.contains("<p:bg>"));
        assert!(!seconde.contains("<p:pic>"));
        assert!(seconde.contains("<a:t>Photo</a:t>"));
        assert!(lire(&archive, "ppt/slides/_rels/slide2.xml.rels").contains(".jpeg\""));
    }

    #[test]
    fn enregistre_chaque_pdf_a_cote_sans_ecraser() {
        let dossier = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("pdf-en-powerpoint");
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        let chemin = |nom: &str| dossier.join(nom).to_string_lossy().into_owned();
        std::fs::write(chemin("Bilan.pdf"), pdf_diapositives()).unwrap();
        std::fs::write(chemin("Bilan.pptx"), b"deja la").unwrap();
        std::fs::write(chemin("Abime.pdf"), b"pas un pdf").unwrap();
        let resultat = pdf_en_powerpoint(
            &[chemin("Bilan.pdf"), chemin("Abime.pdf")],
            &chemin(""),
            |_, _, _, _| {},
        )
        .unwrap();
        assert_eq!(resultat.crees.len(), 1);
        assert!(
            resultat.crees[0].ends_with("Bilan (2).pptx"),
            "{:?}",
            resultat.crees
        );
        assert_eq!(resultat.echecs.len(), 1);
        assert_eq!(resultat.echecs[0].rang, 1);
        assert_eq!(
            std::fs::read(dossier.join("Bilan.pptx")).unwrap(),
            b"deja la"
        );
        let _ = std::fs::remove_dir_all(&dossier);
    }
}
