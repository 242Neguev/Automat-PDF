//! Surimpressions sur les pages : en-tête et pied de page (numéros de page, date, nom du fichier,
//! numéros Bates), tampon ou filigrane (texte ou image), image (signature ou cachet). Elles
//! s'ajoutent à l'endroit tel que la page s'affiche (même tournée), par-dessus le contenu d'origine,
//! ou dessous pour un filigrane ; le reste du document (liens, signets, formulaires) n'est pas touché.

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use serde::Deserialize;

use crate::erreur::Erreur;
use crate::geometrie::{Cadre, Matrice, resoudre};
use crate::images::ImagePdf;
use crate::police;

const POINTS_PAR_MM: f64 = 72.0 / 25.4;
/// Hauteur des capitales d'Helvetica, en fraction de la taille.
const CAPITALES: f64 = 0.72;
/// Distance d'un tampon ou d'un filigrane aux bords de la page, en points.
const MARGE_TAMPON: f64 = 36.0;
/// Taille du texte d'un filigrane, au plus, pour une taille réglée à 100 % (un mot court ne
/// devient pas immense) ; et celle du texte d'un tampon à 100 %.
const TAILLE_FILIGRANE_MAX: f64 = 240.0;
const TAILLE_TAMPON_MAX: f64 = 32.0;
/// Nombre de chiffres d'un numéro Bates, au plus.
const CHIFFRES_BATES_MAX: usize = 12;

/// Zone de l'en-tête ou du pied de page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    HautGauche,
    HautCentre,
    HautDroite,
    BasGauche,
    BasCentre,
    BasDroite,
}

/// Emplacement d'un tampon ou d'un filigrane : le centre de la page, ou l'un de ses bords.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Emplacement {
    HautGauche,
    HautCentre,
    HautDroite,
    MilieuGauche,
    Centre,
    MilieuDroite,
    BasGauche,
    BasCentre,
    BasDroite,
}

impl Emplacement {
    /// Colonne et rangée : -1 (gauche, bas), 0 (centre), 1 (droite, haut).
    fn axes(self) -> (i8, i8) {
        match self {
            Emplacement::HautGauche => (-1, 1),
            Emplacement::HautCentre => (0, 1),
            Emplacement::HautDroite => (1, 1),
            Emplacement::MilieuGauche => (-1, 0),
            Emplacement::Centre => (0, 0),
            Emplacement::MilieuDroite => (1, 0),
            Emplacement::BasGauche => (-1, -1),
            Emplacement::BasCentre => (0, -1),
            Emplacement::BasDroite => (1, -1),
        }
    }
}

/// Le texte d'une zone de l'en-tête ou du pied de page, avec ses champs ({{Page}}…).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoneTexte {
    pub position: Position,
    pub texte: String,
}

/// Numéros Bates : préfixe, numéro sur un nombre fixe de chiffres, suffixe (« DOSSIER-000123 »).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsBates {
    #[serde(default)]
    pub prefixe: String,
    pub chiffres: usize,
    #[serde(default)]
    pub suffixe: String,
    /// Numéro de la première page numérotée.
    pub premier: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsEnTete {
    pub zones: Vec<ZoneTexte>,
    /// Taille du texte, en points.
    pub taille: f64,
    /// Numéro de la première page numérotée ({{Page}}).
    pub premier: u32,
    /// Distance au bord de la page, en mm.
    pub marge_mm: f64,
    /// Ce que devient {{Date}} (« 28/11/2026 ») : la date de l'ordinateur, écrite par l'interface.
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub bates: Option<OptionsBates>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StyleTampon {
    /// Grand texte, transparent, en diagonale au centre de la page (par défaut).
    Filigrane,
    /// Texte encadré, légèrement incliné, en haut à droite (par défaut).
    Tampon,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Couleur {
    Gris,
    Noir,
    Rouge,
    Bleu,
    Vert,
}

impl Couleur {
    fn rvb(self) -> String {
        match self {
            Couleur::Gris => "0.45 0.45 0.45",
            Couleur::Noir => "0 0 0",
            Couleur::Rouge => "0.80 0.10 0.10",
            Couleur::Bleu => "0.12 0.30 0.70",
            Couleur::Vert => "0.10 0.50 0.25",
        }
        .to_string()
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsTampon {
    pub texte: String,
    /// Image (PNG, JPG) posée à la place du texte : son chemin ; l'image elle-même est lue par
    /// l'appelant et passée à `marquer`.
    #[serde(default)]
    pub image: Option<String>,
    pub style: StyleTampon,
    pub couleur: Couleur,
    /// Opacité, de 0,05 (presque invisible) à 1 (opaque).
    pub opacite: f64,
    /// Emplacement ; absent : celui du style (centre, ou en haut à droite pour un tampon).
    #[serde(default)]
    pub emplacement: Option<Emplacement>,
    /// Inclinaison en degrés, dans le sens inverse des aiguilles d'une montre ; absente : la
    /// diagonale de la page (filigrane, texte ou image), 8° (tampon).
    #[serde(default)]
    pub angle: Option<f64>,
    /// Taille, de 0,05 à 1 : la part de la page traversée dans sa direction (filigrane, image), ou
    /// celle du texte d'un tampon ; absente : celle du style.
    #[serde(default)]
    pub taille: Option<f64>,
    /// Sous le contenu de la page (le texte reste net) plutôt que par-dessus.
    #[serde(default)]
    pub dessous: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsMarques {
    pub en_tete: Option<OptionsEnTete>,
    pub tampon: Option<OptionsTampon>,
    /// Pages concernées (à partir de 0) ; vide : toutes.
    #[serde(default)]
    pub pages: Vec<usize>,
}

/// Emplacement d'une image sur la page affichée, en fractions de sa largeur et de sa hauteur,
/// depuis le coin en haut à gauche.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
}

/// Une ressource à ajouter à une page : catégorie (Font, XObject…), début de son nom, objet.
pub(crate) type Ressource<'a> = (&'a str, &'a str, Object);

/// Ajoute un dessin par-dessus une page. Les ressources reçoivent des noms libres sur cette page ;
/// `dessin` les reçoit, dans l'ordre, et écrit dans le repère de la page affichée (origine en bas
/// à gauche, en points). Le contenu d'origine, encadré par « q … Q », n'est pas modifié.
pub(crate) fn surimprimer(
    document: &mut Document,
    page: ObjectId,
    ressources: &[Ressource],
    dessin: impl FnOnce(&[String]) -> String,
) -> Result<(), Erreur> {
    poser_dessin(document, page, ressources, dessin, false)
}

/// Comme `surimprimer`, par-dessus le contenu d'origine ou, avec `dessous`, avant lui : ce qu'il
/// dessine passe alors sous le texte et les images de la page.
fn poser_dessin(
    document: &mut Document,
    page: ObjectId,
    ressources: &[Ressource],
    dessin: impl FnOnce(&[String]) -> String,
    dessous: bool,
) -> Result<(), Erreur> {
    let dictionnaire = document
        .get_dictionary(page)
        .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
        .clone();
    let cadre = Cadre::de_page(document, &dictionnaire);
    let mut contenus: Vec<Object> = match dictionnaire.get(b"Contents") {
        Ok(Object::Reference(id)) => match document.get_object(*id) {
            Ok(Object::Array(elements)) => elements.clone(),
            _ => vec![Object::Reference(*id)],
        },
        Ok(Object::Array(elements)) => elements.clone(),
        Ok(Object::Stream(flux)) => vec![Object::Reference(document.add_object(flux.clone()))],
        _ => Vec::new(),
    };
    // Ressources propres à la page : celles d'origine peuvent être partagées par d'autres pages.
    let mut propres = dictionnaire
        .get(b"Resources")
        .ok()
        .and_then(|r| resoudre(document, r).as_dict().ok())
        .cloned()
        .unwrap_or_default();
    let mut noms = Vec::new();
    for (categorie, base, objet) in ressources {
        let mut sous = propres
            .get(categorie.as_bytes())
            .ok()
            .and_then(|d| resoudre(document, d).as_dict().ok())
            .cloned()
            .unwrap_or_default();
        let nom = (1..)
            .map(|rang| format!("{base}{rang}"))
            .find(|nom| !sous.has(nom.as_bytes()))
            .unwrap_or_default();
        sous.set(nom.as_bytes(), objet.clone());
        propres.set(categorie.as_bytes(), sous);
        noms.push(nom);
    }
    let pose = format!(
        "q {}\n{}\nQ\n",
        cadre.depuis_vue().operateur(),
        dessin(&noms)
    );
    let (avant, apres) = if dessous {
        (format!("{pose}q\n"), "\nQ\n".to_string())
    } else {
        ("q\n".to_string(), format!("\nQ\n{pose}"))
    };
    let avant = document.add_object(Stream::new(Dictionary::new(), avant.into_bytes()));
    let apres = document.add_object(Stream::new(Dictionary::new(), apres.into_bytes()));
    contenus.insert(0, Object::Reference(avant));
    contenus.push(Object::Reference(apres));
    let page = document
        .get_dictionary_mut(page)
        .map_err(|_| Erreur::simple("Une page n'a pas pu être modifiée."))?;
    page.set("Contents", contenus);
    page.set("Resources", propres);
    Ok(())
}

/// Numéros d'une page marquée : son numéro ({{Page}}), le dernier ({{Total}}) et son numéro Bates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numero {
    pub page: u32,
    pub total: u32,
    pub bates: u32,
}

/// Un numéro Bates : « DOSSIER-000123 » (préfixe, numéro sur le nombre de chiffres voulu, suffixe).
pub fn texte_bates(bates: Option<&OptionsBates>, numero: u32) -> String {
    let (prefixe, chiffres, suffixe) = bates.map_or(("", 6, ""), |b| {
        (b.prefixe.as_str(), b.chiffres, b.suffixe.as_str())
    });
    format!(
        "{prefixe}{numero:0largeur$}{suffixe}",
        largeur = chiffres.clamp(1, CHIFFRES_BATES_MAX)
    )
}

/// Le texte d'une zone, ses champs remplis : {{Page}}, {{Total}}, {{Date}}, {{Fichier}} (le nom du
/// PDF, sans « .pdf ») et {{Bates}}, en majuscules ou en minuscules ; un champ inconnu reste tel quel.
pub fn remplir(modele: &str, numero: Numero, en_tete: &OptionsEnTete, fichier: &str) -> String {
    let mut texte = String::new();
    let mut reste = modele;
    while let Some(debut) = reste.find("{{") {
        texte.push_str(&reste[..debut]);
        let apres = &reste[debut + 2..];
        let Some(fin) = apres.find("}}") else {
            texte.push_str(&reste[debut..]);
            return texte;
        };
        let champ = &reste[debut..debut + fin + 4];
        match apres[..fin].trim().to_lowercase().as_str() {
            "page" => texte.push_str(&numero.page.to_string()),
            "total" => texte.push_str(&numero.total.to_string()),
            "date" => texte.push_str(&en_tete.date),
            "fichier" => texte.push_str(fichier),
            "bates" => texte.push_str(&texte_bates(en_tete.bates.as_ref(), numero.bates)),
            _ => texte.push_str(champ),
        }
        reste = &apres[fin + 2..];
    }
    texte.push_str(reste);
    texte
}

/// Les textes de l'en-tête et du pied de page, à leur place (police normale, gris foncé).
fn dessin_zones(
    en_tete: &OptionsEnTete,
    numero: Numero,
    fichier: &str,
    police: &str,
    (largeur, hauteur): (f64, f64),
) -> String {
    let taille = en_tete.taille.clamp(5.0, 72.0);
    let marge = en_tete.marge_mm.clamp(0.0, 50.0) * POINTS_PAR_MM;
    let mut dessin = String::new();
    for zone in &en_tete.zones {
        let texte = remplir(&zone.texte, numero, en_tete, fichier);
        if texte.trim().is_empty() {
            continue;
        }
        let longueur = police::largeur(&texte, false, taille);
        let x = match zone.position {
            Position::HautGauche | Position::BasGauche => marge,
            Position::HautCentre | Position::BasCentre => (largeur - longueur) / 2.0,
            Position::HautDroite | Position::BasDroite => largeur - marge - longueur,
        };
        let y = match zone.position {
            Position::BasGauche | Position::BasCentre | Position::BasDroite => marge,
            _ => hauteur - marge - CAPITALES * taille,
        };
        dessin.push_str(&format!(
            "BT /{police} {taille:.2} Tf 0.25 g 1 0 0 1 {x:.2} {y:.2} Tm {} Tj ET\n",
            police::chaine(&texte)
        ));
    }
    dessin
}

/// Longueur de la page traversée par son centre dans la direction `angle` (degrés).
fn traversee(angle: f64, (largeur, hauteur): (f64, f64)) -> f64 {
    let (sinus, cosinus) = angle.to_radians().sin_cos();
    let par = |cote: f64, composante: f64| {
        if composante.abs() > 1e-9 {
            cote / composante.abs()
        } else {
            f64::INFINITY
        }
    };
    par(largeur, cosinus).min(par(hauteur, sinus))
}

/// Centre d'un objet de taille `(l, h)` tourné de `angle` degrés et posé à `emplacement`, à
/// `marge` des bords qu'il longe ; et l'échelle (1 au plus) qui le fait tenir dans la page.
fn poser(
    emplacement: Emplacement,
    (l, h): (f64, f64),
    angle: f64,
    (largeur, hauteur): (f64, f64),
    marge: f64,
) -> ((f64, f64), f64) {
    let (sinus, cosinus) = angle.to_radians().sin_cos();
    let (boite_l, boite_h) = (
        l * cosinus.abs() + h * sinus.abs(),
        l * sinus.abs() + h * cosinus.abs(),
    );
    let (colonne, rangee) = emplacement.axes();
    let marge_l = if colonne == 0 { 0.0 } else { marge };
    let marge_h = if rangee == 0 { 0.0 } else { marge };
    let echelle = ((largeur - 2.0 * marge_l) / boite_l.max(1e-6))
        .min((hauteur - 2.0 * marge_h) / boite_h.max(1e-6))
        .clamp(0.01, 1.0);
    let (boite_l, boite_h) = (boite_l * echelle, boite_h * echelle);
    let x = match colonne {
        -1 => marge + boite_l / 2.0,
        0 => largeur / 2.0,
        _ => largeur - marge - boite_l / 2.0,
    };
    let y = match rangee {
        -1 => marge + boite_h / 2.0,
        0 => hauteur / 2.0,
        _ => hauteur - marge - boite_h / 2.0,
    };
    ((x, y), echelle)
}

/// Le tampon ou le filigrane de texte.
fn dessin_tampon(
    options: &OptionsTampon,
    police: &str,
    transparence: &str,
    page: (f64, f64),
) -> String {
    let (largeur, hauteur) = page;
    let couleur = options.couleur.rvb();
    let chaine = police::chaine(&options.texte);
    let unite = police::largeur(&options.texte, true, 1.0).max(0.1);
    match options.style {
        StyleTampon::Filigrane => {
            // D'office en diagonale, de coin à coin, sur les trois quarts de la traversée.
            let angle = options
                .angle
                .unwrap_or_else(|| hauteur.atan2(largeur).to_degrees());
            let part = options.taille.unwrap_or(0.75).clamp(0.05, 1.0);
            let taille = (part * traversee(angle, page) / unite).min(part * TAILLE_FILIGRANE_MAX);
            let emplacement = options.emplacement.unwrap_or(Emplacement::Centre);
            let ((cx, cy), echelle) = poser(
                emplacement,
                (unite * taille, CAPITALES * taille),
                angle,
                page,
                MARGE_TAMPON,
            );
            let taille = taille * echelle;
            let (demi_l, demi_h) = (unite * taille / 2.0, CAPITALES * taille / 2.0);
            let (sinus, cosinus) = angle.to_radians().sin_cos();
            let x = cx - demi_l * cosinus + demi_h * sinus;
            let y = cy - demi_l * sinus - demi_h * cosinus;
            format!(
                "q /{transparence} gs {couleur} rg BT /{police} {taille:.2} Tf {cosinus:.5} {sinus:.5} {:.5} {cosinus:.5} {x:.2} {y:.2} Tm {chaine} Tj ET Q\n",
                -sinus
            )
        }
        StyleTampon::Tampon => {
            // Encadré, d'office en haut à droite et légèrement incliné ; réduit s'il est trop long.
            let interieur = 8.0;
            let voulue = options
                .taille
                .map_or(24.0, |part| part.clamp(0.05, 1.0) * TAILLE_TAMPON_MAX);
            let taille = voulue
                .min((largeur - 2.0 * MARGE_TAMPON - 2.0 * interieur) / unite)
                .max(6.0);
            let (cadre_l, cadre_h) = (
                unite * taille + 2.0 * interieur,
                CAPITALES * taille + 2.0 * interieur,
            );
            let angle = options.angle.unwrap_or(8.0);
            let emplacement = options.emplacement.unwrap_or(Emplacement::HautDroite);
            let ((cx, cy), echelle) =
                poser(emplacement, (cadre_l, cadre_h), angle, page, MARGE_TAMPON);
            let pose = Matrice::translation(-cx, -cy)
                .puis(Matrice::echelle(echelle, echelle))
                .puis(Matrice::rotation(angle))
                .puis(Matrice::translation(cx, cy));
            let (x, y) = (cx - cadre_l / 2.0, cy - cadre_h / 2.0);
            format!(
                "q /{transparence} gs {} {couleur} RG {couleur} rg 2.5 w {x:.2} {y:.2} {cadre_l:.2} {cadre_h:.2} re S BT /{police} {taille:.2} Tf 1 0 0 1 {:.2} {:.2} Tm {chaine} Tj ET Q\n",
                pose.operateur(),
                x + interieur,
                y + interieur
            )
        }
    }
}

/// Une image déjà ajoutée au document : son objet et sa taille, en pixels.
pub type ImagePosee = (ObjectId, (f64, f64));

/// Le filigrane d'image : d'office au centre, en diagonale, sur la moitié de la traversée.
fn dessin_filigrane_image(
    options: &OptionsTampon,
    image: &str,
    transparence: &str,
    (image_l, image_h): (f64, f64),
    page: (f64, f64),
) -> String {
    let angle = options
        .angle
        .unwrap_or_else(|| page.1.atan2(page.0).to_degrees());
    let part = options.taille.unwrap_or(0.5).clamp(0.05, 1.0);
    let l = part * traversee(angle, page);
    let h = l * image_h / image_l.max(1.0);
    let emplacement = options.emplacement.unwrap_or(Emplacement::Centre);
    let ((cx, cy), echelle) = poser(emplacement, (l, h), angle, page, MARGE_TAMPON);
    let (l, h) = (l * echelle, h * echelle);
    let pose = Matrice::echelle(l, h)
        .puis(Matrice::translation(-l / 2.0, -h / 2.0))
        .puis(Matrice::rotation(angle))
        .puis(Matrice::translation(cx, cy));
    format!("q /{transparence} gs {} /{image} Do Q\n", pose.operateur())
}

/// En-tête, pied de page, tampon et filigrane sur une page ; `fichier` remplace {{Fichier}},
/// `image` est celle du filigrane, déjà ajoutée au document.
pub fn marquer_page(
    document: &mut Document,
    page: ObjectId,
    options: &OptionsMarques,
    numero: Numero,
    fichier: &str,
    image: Option<ImagePosee>,
) -> Result<(), Erreur> {
    let dictionnaire = document
        .get_dictionary(page)
        .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
        .clone();
    let taille_vue = Cadre::de_page(document, &dictionnaire).taille_vue();
    if let Some(tampon) = options.tampon.as_ref() {
        let opacite = tampon.opacite.clamp(0.05, 1.0);
        let transparence = Object::Dictionary(
            dictionary! { "Type" => "ExtGState", "ca" => opacite as f32, "CA" => opacite as f32 },
        );
        if let Some((objet, taille)) = image.filter(|_| tampon.image.is_some()) {
            poser_dessin(
                document,
                page,
                &[
                    ("XObject", "AutomatFiligrane", Object::Reference(objet)),
                    ("ExtGState", "AutomatTransparence", transparence),
                ],
                |noms| dessin_filigrane_image(tampon, &noms[0], &noms[1], taille, taille_vue),
                tampon.dessous,
            )?;
        } else if !tampon.texte.trim().is_empty() {
            poser_dessin(
                document,
                page,
                &[
                    (
                        "Font",
                        "AutomatGras",
                        Object::Dictionary(police::police(true)),
                    ),
                    ("ExtGState", "AutomatTransparence", transparence),
                ],
                |noms| dessin_tampon(tampon, &noms[0], &noms[1], taille_vue),
                tampon.dessous,
            )?;
        }
    }
    if let Some(en_tete) = options.en_tete.as_ref()
        && en_tete
            .zones
            .iter()
            .any(|zone| !zone.texte.trim().is_empty())
    {
        surimprimer(
            document,
            page,
            &[(
                "Font",
                "AutomatNormale",
                Object::Dictionary(police::police(false)),
            )],
            |noms| dessin_zones(en_tete, numero, fichier, &noms[0], taille_vue),
        )?;
    }
    Ok(())
}

/// Pages choisies (à partir de 0, dans l'ordre du document) : toutes si la liste est vide.
fn pages_choisies(choix: &[usize], nombre: usize) -> Vec<usize> {
    if choix.is_empty() {
        return (0..nombre).collect();
    }
    let mut pages: Vec<usize> = choix
        .iter()
        .copied()
        .filter(|&page| page < nombre)
        .collect();
    pages.sort_unstable();
    pages.dedup();
    pages
}

/// Numéros de chaque page choisie : le premier numéro, puis la suite ; le total est le dernier
/// numéro ; les numéros Bates suivent de même, à partir du leur.
pub fn numeros(options: &OptionsMarques, nombre: usize) -> Vec<(usize, Numero)> {
    let pages = pages_choisies(&options.pages, nombre);
    let en_tete = options.en_tete.as_ref();
    let premier = en_tete.map_or(1, |e| e.premier);
    let premier_bates = en_tete
        .and_then(|e| e.bates.as_ref())
        .map_or(1, |b| b.premier);
    let suivants = pages.len().saturating_sub(1) as u32;
    let total = premier.saturating_add(suivants);
    pages
        .into_iter()
        .enumerate()
        .map(|(rang, page)| {
            let rang = rang as u32;
            (
                page,
                Numero {
                    page: premier.saturating_add(rang),
                    total,
                    bates: premier_bates.saturating_add(rang),
                },
            )
        })
        .collect()
}

/// En-tête, pied de page, tampon et filigrane sur les pages choisies du document ; `fichier`
/// remplace {{Fichier}}, `image` est celle du filigrane (lue par l'appelant).
pub fn marquer(
    document: &mut Document,
    options: &OptionsMarques,
    fichier: &str,
    image: Option<ImagePdf>,
) -> Result<(), Erreur> {
    let image = image.map(|image| ajouter_image(document, image));
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    for (index, numero) in numeros(options, pages.len()) {
        marquer_page(document, pages[index], options, numero, fichier, image)?;
    }
    Ok(())
}

/// Une image ajoutée au document, avec sa transparence : son objet et sa taille, en pixels.
pub(crate) fn ajouter_image(document: &mut Document, image: ImagePdf) -> (ObjectId, (f64, f64)) {
    let taille = (
        f64::from(image.largeur.max(1)),
        f64::from(image.hauteur.max(1)),
    );
    let mut flux = image.flux;
    if let Some(transparence) = image.transparence {
        flux.dict.set("SMask", document.add_object(transparence));
    }
    (document.add_object(flux), taille)
}

/// Où dessiner une image de cette taille (en pixels) dans l'emplacement donné d'une page affichée
/// de taille `(largeur, hauteur)` : centrée, sans être déformée. [gauche, bas, droite, haut], axe
/// vertical vers le haut.
pub(crate) fn cadre_image(
    (image_l, image_h): (f64, f64),
    placement: Placement,
    (largeur, hauteur): (f64, f64),
) -> [f64; 4] {
    let (bx, bl, bh) = (
        placement.x * largeur,
        placement.largeur * largeur,
        placement.hauteur * hauteur,
    );
    let by = hauteur - (placement.y + placement.hauteur) * hauteur;
    let echelle = (bl / image_l).min(bh / image_h);
    let (dessin_l, dessin_h) = (image_l * echelle, image_h * echelle);
    let (x, y) = (bx + (bl - dessin_l) / 2.0, by + (bh - dessin_h) / 2.0);
    [x, y, x + dessin_l, y + dessin_h]
}

/// L'image de nom `nom` (dans les ressources) dessinée dans ce cadre.
pub(crate) fn dessin_image(nom: &str, [x, y, droite, haut]: [f64; 4]) -> String {
    format!(
        "q {:.3} 0 0 {:.3} {x:.3} {y:.3} cm /{nom} Do Q\n",
        droite - x,
        haut - y
    )
}

/// Image (signature, cachet) posée sur les pages choisies, contenue dans l'emplacement donné.
pub fn apposer(
    document: &mut Document,
    image: ImagePdf,
    placement: Placement,
    pages: &[usize],
) -> Result<(), Erreur> {
    let (image, taille) = ajouter_image(document, image);
    let toutes: Vec<ObjectId> = document.get_pages().into_values().collect();
    for index in pages_choisies(pages, toutes.len()) {
        let page = toutes[index];
        let dictionnaire = document
            .get_dictionary(page)
            .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?
            .clone();
        let cadre = cadre_image(
            taille,
            placement,
            Cadre::de_page(document, &dictionnaire).taille_vue(),
        );
        surimprimer(
            document,
            page,
            &[("XObject", "AutomatImage", Object::Reference(image))],
            |noms| dessin_image(&noms[0], cadre),
        )?;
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
    use crate::pdf::{charger, ecrire};
    use crate::rendu;

    fn en_tete(zones: &[(Position, &str)], taille: f64, premier: u32) -> OptionsEnTete {
        OptionsEnTete {
            zones: zones
                .iter()
                .map(|&(position, texte)| ZoneTexte {
                    position,
                    texte: texte.into(),
                })
                .collect(),
            taille,
            premier,
            marge_mm: 10.0,
            date: "28/11/2026".into(),
            bates: None,
        }
    }

    fn tampon(texte: &str, style: StyleTampon, couleur: Couleur, opacite: f64) -> OptionsTampon {
        OptionsTampon {
            texte: texte.into(),
            image: None,
            style,
            couleur,
            opacite,
            emplacement: None,
            angle: None,
            taille: None,
            dessous: false,
        }
    }

    fn textes(pdf: &[u8]) -> Vec<String> {
        let document = Document::load_mem(pdf).unwrap();
        document
            .get_pages()
            .keys()
            .map(|numero| document.extract_text(&[*numero]).unwrap_or_default())
            .collect()
    }

    /// Première page rendue (page affichée, rotation comprise), `largeur` pixels de large.
    fn rendu_rvb(pdf: Vec<u8>, largeur: u32) -> image::RgbImage {
        let jpeg = rendu::image_page(Arc::new(pdf), "t.pdf", 0, largeur, 95).unwrap();
        image::load_from_memory(&jpeg).unwrap().to_rgb8()
    }

    fn pixels(
        image: &image::RgbImage,
        (x0, y0, x1, y1): (u32, u32, u32, u32),
        garder: impl Fn([u8; 3]) -> bool,
    ) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| garder(image.get_pixel(x, y).0))
            .count()
    }

    fn png_uni(couleur: [u8; 3]) -> Vec<u8> {
        let image = image::RgbImage::from_pixel(40, 20, image::Rgb(couleur));
        let mut octets = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut octets), image::ImageFormat::Png)
            .unwrap();
        octets
    }

    #[test]
    fn numerote_les_pages_choisies_a_partir_du_numero_voulu() {
        let mut document = charger(&pdf_herite(3, "Texte"), "t.pdf").unwrap();
        let options = OptionsMarques {
            en_tete: Some(en_tete(
                &[(Position::BasCentre, "Page {{Page}} sur {{Total}}")],
                10.0,
                5,
            )),
            tampon: None,
            pages: vec![2, 1],
        };
        marquer(&mut document, &options, "t", None).unwrap();
        let textes = textes(&ecrire(document).unwrap());
        assert!(!textes[0].contains("sur"), "{textes:?}");
        assert!(textes[1].contains("Page 5 sur 6"), "{textes:?}");
        assert!(
            textes[2].contains("Page 6 sur 6") && textes[2].contains("Texte 3"),
            "{textes:?}"
        );
    }

    #[test]
    fn remplit_les_champs_de_l_en_tete() {
        let mut options = en_tete(&[], 10.0, 1);
        options.bates = Some(OptionsBates {
            prefixe: "DOS-".into(),
            chiffres: 6,
            suffixe: "-A".into(),
            premier: 1,
        });
        let numero = Numero {
            page: 3,
            total: 12,
            bates: 41,
        };
        assert_eq!(
            remplir(
                "{{page}}/{{TOTAL}} {{ Date }} {{Fichier}} {{Bates}} {{Autre}} {{fin",
                numero,
                &options,
                "Contrat"
            ),
            "3/12 28/11/2026 Contrat DOS-000041-A {{Autre}} {{fin"
        );
        assert_eq!(texte_bates(None, 7), "000007");
        // Un numéro plus long que ses chiffres reste entier.
        assert_eq!(
            texte_bates(options.bates.as_ref(), 1_234_567),
            "DOS-1234567-A"
        );
    }

    #[test]
    fn ecrit_l_en_tete_le_pied_de_page_et_les_numeros_bates() {
        let mut document = charger(&pdf_herite(3, "Texte"), "t.pdf").unwrap();
        let mut reglages = en_tete(
            &[
                (Position::HautGauche, "{{Fichier}} - {{Date}}"),
                (Position::BasDroite, "{{Bates}}"),
                (Position::BasGauche, "   "),
            ],
            9.0,
            1,
        );
        reglages.bates = Some(OptionsBates {
            prefixe: "DOSSIER-".into(),
            chiffres: 6,
            suffixe: String::new(),
            premier: 41,
        });
        let options = OptionsMarques {
            en_tete: Some(reglages),
            tampon: None,
            pages: Vec::new(),
        };
        marquer(&mut document, &options, "Contrat de location", None).unwrap();
        let textes = textes(&ecrire(document).unwrap());
        for (page, bates) in ["DOSSIER-000041", "DOSSIER-000042", "DOSSIER-000043"]
            .iter()
            .enumerate()
        {
            assert!(textes[page].contains(bates), "{textes:?}");
            assert!(
                textes[page].contains("Contrat de location - 28/11/2026"),
                "{textes:?}"
            );
        }
    }

    #[test]
    fn ecrit_a_l_endroit_sur_une_page_tournee() {
        let mut document = charger(&pdf_herite(1, "T"), "t.pdf").unwrap();
        let page = document.get_pages()[&1];
        document.get_dictionary_mut(page).unwrap().set("Rotate", 90);
        let options = OptionsMarques {
            en_tete: Some(en_tete(&[(Position::BasCentre, "{{Page}}")], 40.0, 7)),
            tampon: None,
            pages: Vec::new(),
        };
        marquer(&mut document, &options, "t", None).unwrap();
        // Page affichée en paysage (842 × 595 points, un pixel par point) : « 7 » en bas au centre.
        let image = rendu_rvb(ecrire(document).unwrap(), 842);
        assert_eq!((image.width(), image.height()), (842, 595));
        let sombre = |p: [u8; 3]| p[0] < 120;
        assert!(pixels(&image, (405, 535, 440, 570), sombre) > 30);
        assert_eq!(pixels(&image, (405, 20, 440, 60), sombre), 0);
    }

    #[test]
    fn pose_un_filigrane_transparent_et_garde_le_texte() {
        let mut document = charger(&pdf_herite(1, "Original"), "t.pdf").unwrap();
        let options = OptionsMarques {
            en_tete: None,
            tampon: Some(tampon(
                "CONFIDENTIEL",
                StyleTampon::Filigrane,
                Couleur::Rouge,
                0.3,
            )),
            pages: Vec::new(),
        };
        marquer(&mut document, &options, "t", None).unwrap();
        let pdf = ecrire(document).unwrap();
        assert!(textes(&pdf)[0].contains("Original"));
        // Au centre : du rouge pâle (transparent), ni blanc ni rouge vif.
        let image = rendu_rvb(pdf, 595);
        let rose = |p: [u8; 3]| p[0] > 200 && p[1] > 140 && p[1] < 235;
        assert!(pixels(&image, (230, 360, 370, 480), rose) > 200);
        assert_eq!(
            pixels(&image, (230, 360, 370, 480), |p| p[0] > 150 && p[1] < 60),
            0
        );
    }

    #[test]
    fn pose_un_filigrane_droit_en_haut_de_la_page() {
        let mut document = charger(&pdf_herite(1, "T"), "t.pdf").unwrap();
        let mut reglages = tampon("COPIE CONFORME", StyleTampon::Filigrane, Couleur::Noir, 1.0);
        reglages.angle = Some(0.0);
        reglages.emplacement = Some(Emplacement::HautCentre);
        reglages.taille = Some(0.5);
        let options = OptionsMarques {
            en_tete: None,
            tampon: Some(reglages),
            pages: Vec::new(),
        };
        marquer(&mut document, &options, "t", None).unwrap();
        let image = rendu_rvb(ecrire(document).unwrap(), 595);
        let noir = |p: [u8; 3]| p[0] < 80 && p[1] < 80 && p[2] < 80;
        // Une bande en haut (la moitié de la largeur, centrée), rien au centre de la page.
        assert!(pixels(&image, (160, 36, 435, 80), noir) > 300);
        assert_eq!(pixels(&image, (100, 380, 495, 460), noir), 0);
        assert_eq!(pixels(&image, (0, 36, 140, 80), noir), 0);
    }

    #[test]
    fn pose_un_filigrane_d_image_transparent_et_le_met_dessous() {
        let mut document = charger(&pdf_herite(1, "Original"), "t.pdf").unwrap();
        let mut reglages = tampon("", StyleTampon::Filigrane, Couleur::Gris, 0.4);
        reglages.image = Some("logo.png".into());
        reglages.angle = Some(0.0);
        reglages.taille = Some(0.5);
        reglages.dessous = true;
        let options = OptionsMarques {
            en_tete: None,
            tampon: Some(reglages),
            pages: Vec::new(),
        };
        let rouge = image_decodee(&png_uni([220, 0, 0]), "logo.png").unwrap();
        marquer(&mut document, &options, "t", Some(rouge)).unwrap();
        let pdf = ecrire(document).unwrap();
        assert!(textes(&pdf)[0].contains("Original"));
        // Dessous : le premier contenu de la page dessine l'image, avant celui d'origine.
        let relu = Document::load_mem(&pdf).unwrap();
        let page = relu.get_dictionary(relu.get_pages()[&1]).unwrap();
        let contenus = page.get(b"Contents").unwrap().as_array().unwrap();
        let premier = relu
            .get_object(contenus[0].as_reference().unwrap())
            .unwrap()
            .as_stream()
            .unwrap()
            .decompressed_content()
            .unwrap();
        let premier = String::from_utf8_lossy(&premier);
        assert!(premier.contains("/AutomatFiligrane1 Do"), "{premier}");
        // Au centre : l'image, rose (transparente) ; la moitié de la largeur (297 points), donc
        // rien près des bords gauche et droit.
        let image = rendu_rvb(pdf, 595);
        let rose = |p: [u8; 3]| p[0] > 200 && p[1] > 120 && p[1] < 200;
        assert!(pixels(&image, (200, 380, 395, 460), rose) > 1000);
        assert_eq!(pixels(&image, (20, 380, 120, 460), rose), 0);
    }

    #[test]
    fn pose_un_tampon_encadre_en_haut_a_droite() {
        let mut document = charger(&pdf_herite(1, "T"), "t.pdf").unwrap();
        let options = OptionsMarques {
            en_tete: None,
            tampon: Some(tampon("PAYÉ", StyleTampon::Tampon, Couleur::Rouge, 1.0)),
            pages: Vec::new(),
        };
        marquer(&mut document, &options, "t", None).unwrap();
        let image = rendu_rvb(ecrire(document).unwrap(), 595);
        let rouge = |p: [u8; 3]| p[0] > 150 && p[1] < 80 && p[2] < 80;
        assert!(pixels(&image, (440, 20, 570, 110), rouge) > 50);
        assert_eq!(pixels(&image, (20, 700, 200, 820), rouge), 0);
    }

    #[test]
    fn pose_un_tampon_en_bas_a_gauche_sans_inclinaison() {
        let mut document = charger(&pdf_herite(1, "T"), "t.pdf").unwrap();
        let mut reglages = tampon("REÇU", StyleTampon::Tampon, Couleur::Bleu, 1.0);
        reglages.emplacement = Some(Emplacement::BasGauche);
        reglages.angle = Some(0.0);
        let options = OptionsMarques {
            en_tete: None,
            tampon: Some(reglages),
            pages: Vec::new(),
        };
        marquer(&mut document, &options, "t", None).unwrap();
        let image = rendu_rvb(ecrire(document).unwrap(), 595);
        let bleu = |p: [u8; 3]| p[2] > 120 && p[0] < 100;
        assert!(pixels(&image, (36, 740, 200, 806), bleu) > 50);
        assert_eq!(pixels(&image, (395, 20, 570, 110), bleu), 0);
    }

    #[test]
    fn appose_deux_images_sans_que_la_seconde_remplace_la_premiere() {
        let mut document = charger(&pdf_herite(1, "T"), "t.pdf").unwrap();
        let noir = image_decodee(&png_uni([0, 0, 0]), "noir.png").unwrap();
        let rouge = image_decodee(&png_uni([220, 0, 0]), "rouge.png").unwrap();
        let placement = |x, y| Placement {
            x,
            y,
            largeur: 0.2,
            hauteur: 0.1,
        };
        apposer(&mut document, noir, placement(0.1, 0.1), &[]).unwrap();
        let pdf = ecrire(document).unwrap();
        let mut document = Document::load_mem(&pdf).unwrap();
        apposer(&mut document, rouge, placement(0.6, 0.6), &[]).unwrap();
        let image = rendu_rvb(ecrire(document).unwrap(), 595);
        // Image de 40 × 20 contenue dans un cadre de 119 × 84 points : centrée, 119 × 59,5.
        let centre_noir = image
            .get_pixel((0.2 * 595.0) as u32, (0.15 * 842.0) as u32)
            .0;
        let centre_rouge = image
            .get_pixel((0.7 * 595.0) as u32, (0.65 * 842.0) as u32)
            .0;
        assert!(centre_noir.iter().all(|&c| c < 60), "{centre_noir:?}");
        assert!(
            centre_rouge[0] > 180 && centre_rouge[1] < 60,
            "{centre_rouge:?}"
        );
    }
}
