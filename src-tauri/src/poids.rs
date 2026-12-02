//! Ce qui pèse dans un PDF (1.5.0) : la place qu'occupe chaque sorte de contenu dans le fichier
//! (images, polices, texte et dessins des pages, pièces jointes, métadonnées…), mesurée sur les
//! octets mêmes du fichier, et les images et les polices les plus lourdes ; de quoi choisir quoi
//! alléger (Compresser, réglages avancés).
//!
//! La place d'un objet va de son début (table des références) à la fin de son « endobj » ; un
//! objet rangé dans un flux d'objets a sa part du flux, à proportion de sa taille décompressée.
//! Chaque objet est ensuite rattaché à une sorte, d'après ce qu'il est (une image, une pièce
//! jointe…) ou d'après ce qui le désigne (une police, une annotation, une page) ; ce qui reste
//! (tables du fichier, anciennes versions d'objets, objets que plus rien ne désigne) est la
//! structure du fichier.

use std::collections::{HashMap, HashSet};

use lopdf::xref::XrefEntry;
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;

use crate::compression::affichages;
use crate::erreur::Erreur;
use crate::informations_cachees::{chaque_dictionnaire, versions};
use crate::pdf::charger;
use crate::{pdfa, signatures};

/// Images et polices les plus lourdes montrées.
const LOURDES_MAX: usize = 5;

/// Ce que l'on compte à part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Sorte {
    /// Les images (photos, scans, logos), leurs masques de transparence compris.
    Images,
    /// Les polices et ce qui les décrit.
    Polices,
    /// Le texte et les dessins des pages : leurs instructions de dessin, leurs ressources.
    Pages,
    /// Les commentaires, les liens, le formulaire, et leurs apparences.
    Commentaires,
    PiecesJointes,
    /// Les vidéos et les sons, avec leur annotation et leur image d'attente.
    Medias,
    /// Les signatures numériques et leurs données de validation (certificats, révocations).
    Signatures,
    /// Les métadonnées XMP et les propriétés du document.
    Metadonnees,
    /// Les signets, les destinations nommées, la numérotation des pages.
    Signets,
    /// Les balises d'accessibilité : la structure que lisent les lecteurs d'écran.
    Balises,
    /// Les vignettes des pages.
    Vignettes,
    /// Les profils de couleur (ICC), celui d'un PDF/A compris.
    ProfilsCouleur,
    /// Les données privées des logiciels qui ont fait le PDF.
    DonneesPrivees,
    /// La structure du fichier, les anciennes versions gardées par des enregistrements
    /// successifs, et le reste.
    Structure,
}

/// La place d'une sorte de contenu : en octets, et combien il y en a (images, polices
/// incorporées, pages, commentaires, pièces jointes, vignettes ; 0 pour les autres).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub sorte: Sorte,
    pub octets: u64,
    pub nombre: usize,
}

/// Une des images les plus lourdes : sa première page, ses pixels, son poids (son masque de
/// transparence compris), son format, et sa résolution là où elle est la plus grande.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageLourde {
    pub page: Option<usize>,
    pub largeur: u32,
    pub hauteur: u32,
    pub octets: u64,
    /// « jpeg », « jpeg2000 », « jbig2 », « ccitt », « sansPerte » ou « brute ».
    pub format: &'static str,
    /// Points par pouce à son plus grand affichage.
    pub ppp: Option<u32>,
}

/// Une des polices incorporées les plus lourdes, ses exemplaires réunis (une même police
/// incorporée page par page, en sous-ensembles différents) ; `partielle` : seulement les
/// caractères du document (un sous-ensemble), sinon la police entière.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PoliceLourde {
    pub nom: String,
    pub octets: u64,
    pub exemplaires: usize,
    pub partielle: bool,
}

/// Ce qui pèse dans le PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Poids {
    /// La taille du fichier, en octets.
    pub total: u64,
    /// Les sortes de contenu présentes, de la plus lourde à la plus légère ; la structure du
    /// fichier en dernier.
    pub parts: Vec<Part>,
    pub images: Vec<ImageLourde>,
    pub polices: Vec<PoliceLourde>,
    /// Le PDF est signé numériquement : le réécrire rendrait ses signatures invalides.
    pub signe: bool,
    /// Ce qu'il déclare être, s'il se dit PDF/A (« PDF/A-2b »).
    pub pdfa: Option<String>,
    /// Ses enregistrements successifs (1 : enregistré d'un coup).
    pub versions: usize,
}

fn chercher(dans: &[u8], quoi: &[u8]) -> Option<usize> {
    dans.windows(quoi.len()).position(|fenetre| fenetre == quoi)
}

/// La place d'un objet qui commence à `debut` (et finit au plus à `fin_max`) : jusqu'à la fin de
/// son « endobj », son flux (`longueur_flux` octets, qui peuvent contenir ces lettres) sauté.
fn taille_objet(
    octets: &[u8],
    debut: usize,
    fin_max: usize,
    longueur_flux: Option<usize>,
) -> usize {
    let zone = &octets[debut..fin_max];
    let mut depart = 0;
    if let Some(longueur) = longueur_flux
        && let Some(mot) = chercher(zone, b"stream")
    {
        depart = (mot + b"stream".len() + longueur).min(zone.len());
    }
    chercher(&zone[depart..], b"endobj").map_or(zone.len(), |fin| depart + fin + b"endobj".len())
}

/// La taille décompressée de chaque objet d'un flux d'objets, d'après son en-tête (des paires
/// « numéro place »).
fn tailles_rangees(flux: &lopdf::Stream) -> Option<Vec<(u32, usize)>> {
    let contenu = flux.decompressed_content().ok()?;
    let nombre = usize::try_from(flux.dict.get(b"N").ok()?.as_i64().ok()?).ok()?;
    let premier = usize::try_from(flux.dict.get(b"First").ok()?.as_i64().ok()?).ok()?;
    let entete = String::from_utf8_lossy(contenu.get(..premier)?);
    let valeurs: Vec<usize> = entete
        .split_ascii_whitespace()
        .filter_map(|v| v.parse().ok())
        .collect();
    let mut places: Vec<(u32, usize)> = valeurs
        .as_chunks::<2>()
        .0
        .iter()
        .take(nombre)
        .filter_map(|paire| Some((u32::try_from(paire[0]).ok()?, paire[1])))
        .collect();
    places.sort_by_key(|&(_, place)| place);
    let fin = contenu.len().saturating_sub(premier);
    Some(
        places
            .iter()
            .enumerate()
            .map(|(rang, &(numero, place))| {
                let suivante = places.get(rang + 1).map_or(fin, |&(_, p)| p);
                (numero, suivante.saturating_sub(place))
            })
            .collect(),
    )
}

/// La place de chaque objet dans le fichier, en octets.
fn places(document: &Document, octets: &[u8]) -> HashMap<ObjectId, u64> {
    let mut debuts: Vec<(usize, ObjectId)> = document
        .reference_table
        .entries
        .iter()
        .filter_map(|(&numero, entree)| match entree {
            XrefEntry::Normal { offset, generation } => {
                Some((*offset as usize, (numero, *generation)))
            }
            _ => None,
        })
        .filter(|&(debut, _)| debut < octets.len())
        .collect();
    debuts.sort_unstable();
    let mut places = HashMap::new();
    for (rang, &(debut, id)) in debuts.iter().enumerate() {
        let fin_max = debuts
            .get(rang + 1)
            .map_or(octets.len(), |&(suivant, _)| suivant)
            .max(debut);
        let longueur_flux = document
            .objects
            .get(&id)
            .and_then(|objet| objet.as_stream().ok())
            .map(|flux| flux.content.len());
        places.insert(
            id,
            taille_objet(octets, debut, fin_max, longueur_flux) as u64,
        );
    }
    // Les objets rangés dans un flux d'objets se partagent sa place.
    let mut rangees: HashMap<u32, Vec<u32>> = HashMap::new();
    for (&numero, entree) in &document.reference_table.entries {
        if let XrefEntry::Compressed { container, .. } = entree {
            rangees.entry(*container).or_default().push(numero);
        }
    }
    for (conteneur, numeros) in rangees {
        let id = (conteneur, 0);
        let (Some(&place), Some(Ok(flux))) = (
            places.get(&id),
            document.objects.get(&id).map(Object::as_stream),
        ) else {
            continue;
        };
        let Some(tailles) = tailles_rangees(flux) else {
            continue;
        };
        let voulus: HashSet<u32> = numeros.into_iter().collect();
        let tailles: Vec<(u32, usize)> = tailles
            .into_iter()
            .filter(|(numero, _)| voulus.contains(numero))
            .collect();
        let somme: usize = tailles.iter().map(|&(_, taille)| taille).sum();
        if somme == 0 {
            continue;
        }
        // Le flux lui-même ne garde rien : tout va aux objets qu'il range.
        places.insert(id, 0);
        for (numero, taille) in tailles {
            let part = (place as f64 * taille as f64 / somme as f64).round() as u64;
            *places.entry((numero, 0)).or_default() += part;
        }
    }
    places
}

fn nom_de<'a>(dictionnaire: &'a Dictionary, cle: &[u8]) -> Option<&'a [u8]> {
    dictionnaire.get(cle).ok()?.as_name().ok()
}

/// Le dictionnaire d'un objet (celui d'un flux compris).
fn dictionnaire_de(objet: &Object) -> Option<&Dictionary> {
    match objet {
        Object::Dictionary(dictionnaire) => Some(dictionnaire),
        Object::Stream(flux) => Some(&flux.dict),
        _ => None,
    }
}

fn est_page(objet: &Object) -> bool {
    dictionnaire_de(objet).is_some_and(|d| matches!(nom_de(d, b"Type"), Some(b"Page" | b"Pages")))
}

/// Une annotation : un dictionnaire (pas un flux) avec sa zone et sa sorte.
fn est_annotation(objet: &Object) -> bool {
    matches!(objet, Object::Dictionary(d) if d.has(b"Rect") && d.has(b"Subtype"))
}

fn page_ou_annotation(objet: &Object) -> bool {
    est_page(objet) || est_annotation(objet)
}

/// Ce que la structure désigne sans le contenir : pages, annotations, dessins, polices.
fn hors_structure(objet: &Object) -> bool {
    page_ou_annotation(objet)
        || matches!(objet, Object::Stream(flux) if matches!(nom_de(&flux.dict, b"Subtype"), Some(b"Image" | b"Form")))
        || dictionnaire_de(objet).is_some_and(|d| nom_de(d, b"Type") == Some(b"Font"))
}

/// Les annotations d'une page : les entrées de son tableau /Annots.
fn annotations_de(document: &Document, page: ObjectId) -> Vec<&Object> {
    let Ok(liste) = document.get_dictionary(page).and_then(|p| p.get(b"Annots")) else {
        return Vec::new();
    };
    match liste {
        Object::Reference(id) => document
            .get_object(*id)
            .and_then(Object::as_array)
            .map(|entrees| entrees.iter().collect())
            .unwrap_or_default(),
        Object::Array(entrees) => entrees.iter().collect(),
        _ => Vec::new(),
    }
}

/// Le dictionnaire d'une annotation : désignée, ou écrite dans le tableau.
fn dictionnaire_annotation<'a>(
    document: &'a Document,
    entree: &'a Object,
) -> Option<&'a Dictionary> {
    match entree {
        Object::Reference(id) => document.get_dictionary(*id).ok(),
        Object::Dictionary(d) => Some(d),
        _ => None,
    }
}

/// À quelle sorte revient chaque objet.
struct Partage<'a> {
    document: &'a Document,
    sortes: HashMap<ObjectId, Sorte>,
}

impl<'a> Partage<'a> {
    /// Ce que `objet` désigne, de proche en proche, revient à `sorte`, sauf ce qui a déjà sa sorte
    /// et ce que `arret` écarte (une page, une annotation…). Rend les objets pris.
    fn suivre(
        &mut self,
        objet: &'a Object,
        sorte: Sorte,
        arret: fn(&Object) -> bool,
    ) -> Vec<ObjectId> {
        let mut pris = Vec::new();
        let mut a_voir = vec![objet];
        while let Some(objet) = a_voir.pop() {
            match objet {
                Object::Reference(id) => {
                    if self.sortes.contains_key(id) {
                        continue;
                    }
                    let Ok(cible) = self.document.get_object(*id) else {
                        continue;
                    };
                    if arret(cible) {
                        continue;
                    }
                    self.sortes.insert(*id, sorte);
                    pris.push(*id);
                    a_voir.push(cible);
                }
                Object::Array(liste) => a_voir.extend(liste.iter()),
                Object::Dictionary(dictionnaire) => {
                    a_voir.extend(dictionnaire.iter().map(|(_, o)| o))
                }
                Object::Stream(flux) => a_voir.extend(flux.dict.iter().map(|(_, o)| o)),
                _ => {}
            }
        }
        pris
    }

    fn prendre(&mut self, id: ObjectId, sorte: Sorte) {
        self.sortes.entry(id).or_insert(sorte);
    }
}

/// Une police rencontrée dans les ressources : son nom, et les objets qui la font.
struct Police {
    nom: String,
    partielle: bool,
    objets: Vec<ObjectId>,
}

/// Les profils de couleur désignés par un tableau `[/ICCBased profil]`, où qu'il soit.
fn profils_icc(document: &Document) -> Vec<ObjectId> {
    fn visiter(objet: &Object, profils: &mut Vec<ObjectId>) {
        match objet {
            Object::Array(liste) => {
                if let [Object::Name(nom), Object::Reference(id), ..] = liste.as_slice()
                    && nom.as_slice() == b"ICCBased"
                {
                    profils.push(*id);
                }
                liste.iter().for_each(|o| visiter(o, profils));
            }
            Object::Dictionary(dictionnaire) => {
                dictionnaire.iter().for_each(|(_, o)| visiter(o, profils))
            }
            Object::Stream(flux) => flux.dict.iter().for_each(|(_, o)| visiter(o, profils)),
            _ => {}
        }
    }
    let mut profils = Vec::new();
    for objet in document.objects.values() {
        visiter(objet, &mut profils);
    }
    profils
}

/// Le format d'une image, d'après son dernier filtre.
fn format_image(dictionnaire: &Dictionary) -> &'static str {
    let filtre = match dictionnaire.get(b"Filter") {
        Ok(Object::Name(nom)) => Some(nom.as_slice()),
        Ok(Object::Array(liste)) => liste.last().and_then(|o| o.as_name().ok()),
        _ => None,
    };
    match filtre {
        Some(b"DCTDecode" | b"DCT") => "jpeg",
        Some(b"JPXDecode") => "jpeg2000",
        Some(b"JBIG2Decode") => "jbig2",
        Some(b"CCITTFaxDecode" | b"CCF") => "ccitt",
        Some(_) => "sansPerte",
        None => "brute",
    }
}

/// Ce qui pèse dans le PDF.
pub fn peser(octets: &[u8], nom: &str) -> Result<Poids, Erreur> {
    let document = charger(octets, nom)?;
    let places = places(&document, octets);
    let place = |id: &ObjectId| places.get(id).copied().unwrap_or(0);
    let mut partage = Partage {
        document: &document,
        sortes: HashMap::new(),
    };

    // Les vidéos et les sons (leur annotation, leur fichier, leur image d'attente) : avant les
    // pièces jointes et les images, qu'ils contiennent aussi.
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    let mut medias = 0;
    for &page in &pages {
        for entree in annotations_de(&document, page) {
            if dictionnaire_annotation(&document, entree).is_some_and(|d| {
                matches!(
                    nom_de(d, b"Subtype"),
                    Some(b"Screen" | b"RichMedia" | b"Movie" | b"Sound")
                )
            }) {
                medias += 1;
                partage.suivre(entree, Sorte::Medias, est_page);
            }
        }
    }

    // Ce que les objets sont d'eux-mêmes : images, fichiers joints, signatures, métadonnées,
    // tables.
    let mut masques = HashSet::new();
    for (&id, objet) in &document.objects {
        let sorte = match objet {
            Object::Stream(flux) => {
                let dictionnaire = &flux.dict;
                for cle in [b"SMask".as_slice(), b"Mask"] {
                    if let Ok(Object::Reference(masque)) = dictionnaire.get(cle) {
                        masques.insert(*masque);
                    }
                }
                match (
                    nom_de(dictionnaire, b"Type"),
                    nom_de(dictionnaire, b"Subtype"),
                ) {
                    (_, Some(b"Image")) => Some(Sorte::Images),
                    (Some(b"EmbeddedFile"), _) => Some(Sorte::PiecesJointes),
                    (Some(b"Metadata"), _) | (_, Some(b"XML")) => Some(Sorte::Metadonnees),
                    (Some(b"XRef" | b"ObjStm"), _) => Some(Sorte::Structure),
                    _ => None,
                }
            }
            Object::Dictionary(d) if nom_de(d, b"Type") == Some(b"Filespec") && d.has(b"EF") => {
                Some(Sorte::PiecesJointes)
            }
            Object::Dictionary(d)
                if matches!(nom_de(d, b"Type"), Some(b"Sig" | b"DocTimeStamp"))
                    || (d.has(b"ByteRange") && d.has(b"Contents")) =>
            {
                Some(Sorte::Signatures)
            }
            _ => None,
        };
        if let Some(sorte) = sorte {
            partage.prendre(id, sorte);
        }
    }
    if let Ok(Object::Reference(info)) = document.trailer.get(b"Info") {
        partage.prendre(*info, Sorte::Metadonnees);
    }
    for profil in profils_icc(&document) {
        partage.prendre(profil, Sorte::ProfilsCouleur);
    }
    let catalogue = document.catalog().ok();
    if let Some(intentions) = catalogue.and_then(|c| c.get(b"OutputIntents").ok()) {
        partage.suivre(intentions, Sorte::ProfilsCouleur, page_ou_annotation);
    }
    // Les données de validation à long terme des signatures (certificats, réponses OCSP, CRL).
    if let Some(validation) = catalogue.and_then(|c| c.get(b"DSS").ok()) {
        partage.suivre(validation, Sorte::Signatures, page_ou_annotation);
    }

    // Les vignettes des pages.
    let mut vignettes = 0;
    for &page in &pages {
        if let Ok(vignette) = document.get_dictionary(page).and_then(|p| p.get(b"Thumb")) {
            vignettes += 1;
            partage.suivre(vignette, Sorte::Vignettes, page_ou_annotation);
        }
    }

    // Les polices des ressources (des pages, des dessins, des apparences, du formulaire) ; les
    // programmes de police, pour dire lesquelles sont incorporées.
    let mut programmes = HashSet::new();
    let mut ressources_polices: Vec<&Object> = Vec::new();
    let mut donnees_privees: Vec<&Object> = Vec::new();
    chaque_dictionnaire(&document, |dictionnaire| {
        if nom_de(dictionnaire, b"Type") == Some(b"FontDescriptor") {
            for cle in [b"FontFile".as_slice(), b"FontFile2", b"FontFile3"] {
                if let Ok(Object::Reference(programme)) = dictionnaire.get(cle) {
                    programmes.insert(*programme);
                }
            }
        }
        if let Ok(polices) = dictionnaire.get(b"Font") {
            ressources_polices.push(polices);
        }
        if let Ok(donnees) = dictionnaire.get(b"PieceInfo") {
            donnees_privees.push(donnees);
        }
    });
    let mut polices: Vec<Police> = Vec::new();
    for ressource in ressources_polices {
        let liste = match ressource {
            Object::Reference(id) => {
                partage.prendre(*id, Sorte::Polices);
                document.get_dictionary(*id).ok()
            }
            Object::Dictionary(liste) => Some(liste),
            _ => None,
        };
        for (cle, police) in liste.into_iter().flat_map(|l| l.iter()) {
            let objets = partage.suivre(police, Sorte::Polices, page_ou_annotation);
            if objets.is_empty() {
                continue;
            }
            let base = police
                .as_reference()
                .ok()
                .and_then(|id| document.get_dictionary(id).ok())
                .and_then(|d| nom_de(d, b"BaseFont"))
                .map(|nom| String::from_utf8_lossy(nom).into_owned())
                .unwrap_or_else(|| String::from_utf8_lossy(cle).into_owned());
            // « ABCDEF+Arial » : un sous-ensemble de la police.
            let partielle = base.len() > 7
                && base.as_bytes()[6] == b'+'
                && base.as_bytes()[..6].iter().all(u8::is_ascii_uppercase);
            let nom = if partielle {
                base[7..].to_string()
            } else {
                base
            };
            polices.push(Police {
                nom,
                partielle,
                objets,
            });
        }
    }
    for donnees in donnees_privees {
        partage.suivre(donnees, Sorte::DonneesPrivees, page_ou_annotation);
    }

    // La structure (balises), les signets, les noms, les annotations et le formulaire, puis les
    // pages ; le reste du catalogue est la structure du fichier.
    if let Some(catalogue) = catalogue {
        if let Ok(racine) = catalogue.get(b"StructTreeRoot") {
            partage.suivre(racine, Sorte::Balises, hors_structure);
        }
        for cle in [b"Outlines".as_slice(), b"Dests", b"PageLabels"] {
            if let Ok(valeur) = catalogue.get(cle) {
                partage.suivre(valeur, Sorte::Signets, hors_structure);
            }
        }
        let noms = match catalogue.get(b"Names") {
            Ok(Object::Reference(id)) => {
                partage.prendre(*id, Sorte::Structure);
                document.get_dictionary(*id).ok()
            }
            Ok(Object::Dictionary(noms)) => Some(noms),
            _ => None,
        };
        for (cle, arbre) in noms.into_iter().flat_map(|n| n.iter()) {
            let sorte = match cle.as_slice() {
                b"Dests" => Sorte::Signets,
                b"EmbeddedFiles" => Sorte::PiecesJointes,
                _ => Sorte::Structure,
            };
            partage.suivre(arbre, sorte, hors_structure);
        }
    }
    let mut annotations = 0;
    for &page in &pages {
        let Ok(liste) = document.get_dictionary(page).and_then(|p| p.get(b"Annots")) else {
            continue;
        };
        annotations += annotations_de(&document, page)
            .into_iter()
            .filter_map(|entree| dictionnaire_annotation(&document, entree))
            .filter(|d| {
                !matches!(
                    nom_de(d, b"Subtype"),
                    Some(b"Popup" | b"Screen" | b"RichMedia" | b"Movie" | b"Sound")
                )
            })
            .count();
        partage.suivre(liste, Sorte::Commentaires, est_page);
    }
    if let Some(Ok(formulaire)) = catalogue.map(|c| c.get(b"AcroForm")) {
        partage.suivre(formulaire, Sorte::Commentaires, est_page);
    }
    if let Some(Ok(arbre)) = catalogue.map(|c| c.get(b"Pages")) {
        partage.suivre(arbre, Sorte::Pages, |_| false);
    }
    if let Ok(racine) = document.trailer.get(b"Root") {
        partage.suivre(racine, Sorte::Structure, |_| false);
    }

    // Les places, sorte par sorte ; ce qui n'est à aucun objet (tables, anciennes versions) est
    // la structure du fichier.
    let mut par_sorte: HashMap<Sorte, u64> = HashMap::new();
    for (id, &octets_objet) in &places {
        let sorte = partage.sortes.get(id).copied().unwrap_or(Sorte::Structure);
        *par_sorte.entry(sorte).or_default() += octets_objet;
    }
    let total = octets.len() as u64;
    let comptes: u64 = places.values().sum();
    *par_sorte.entry(Sorte::Structure).or_default() += total.saturating_sub(comptes);

    let fichiers_joints = document
        .objects
        .iter()
        .filter(|(id, objet)| {
            partage.sortes.get(id) == Some(&Sorte::PiecesJointes)
                && objet
                    .as_stream()
                    .is_ok_and(|flux| nom_de(&flux.dict, b"Type") == Some(b"EmbeddedFile"))
        })
        .count();

    // Les images (sans les masques, comptés avec elles) et les plus lourdes.
    let affichage = affichages(&document);
    let mut images: Vec<ImageLourde> = document
        .objects
        .iter()
        .filter(|(id, _)| partage.sortes.get(id) == Some(&Sorte::Images) && !masques.contains(id))
        .filter_map(|(id, objet)| {
            let dictionnaire = &objet.as_stream().ok()?.dict;
            if nom_de(dictionnaire, b"Subtype") != Some(b"Image") {
                return None;
            }
            let entier = |cle: &[u8]| {
                dictionnaire
                    .get(cle)
                    .ok()?
                    .as_i64()
                    .ok()
                    .and_then(|v| u32::try_from(v).ok())
            };
            let (largeur, hauteur) = (entier(b"Width")?, entier(b"Height")?);
            let masque = match dictionnaire.get(b"SMask") {
                Ok(Object::Reference(masque)) => place(masque),
                _ => 0,
            };
            let vue = affichage.get(id);
            let ppp = vue.and_then(|vue| {
                let ppp = (f64::from(largeur) * 72.0 / vue.largeur)
                    .max(f64::from(hauteur) * 72.0 / vue.hauteur);
                ppp.is_finite().then(|| ppp.round() as u32)
            });
            Some(ImageLourde {
                page: vue.map(|vue| vue.page),
                largeur,
                hauteur,
                octets: place(id) + masque,
                format: format_image(dictionnaire),
                ppp,
            })
        })
        .collect();
    let nombre_images = images.len();
    images.sort_by_key(|image| std::cmp::Reverse(image.octets));
    images.truncate(LOURDES_MAX);

    let incorporees: Vec<&Police> = polices
        .iter()
        .filter(|police| police.objets.iter().any(|id| programmes.contains(id)))
        .collect();
    let mut lourdes: Vec<PoliceLourde> = Vec::new();
    for police in &incorporees {
        let octets: u64 = police.objets.iter().map(place).sum();
        match lourdes.iter_mut().find(|p| p.nom == police.nom) {
            Some(reunie) => {
                reunie.octets += octets;
                reunie.exemplaires += 1;
                reunie.partielle &= police.partielle;
            }
            None => lourdes.push(PoliceLourde {
                nom: police.nom.clone(),
                octets,
                exemplaires: 1,
                partielle: police.partielle,
            }),
        }
    }
    lourdes.sort_by_key(|police| std::cmp::Reverse(police.octets));
    lourdes.truncate(LOURDES_MAX);

    let nombre = |sorte: Sorte| match sorte {
        Sorte::Images => nombre_images,
        Sorte::Polices => incorporees.len(),
        Sorte::Pages => pages.len(),
        Sorte::Commentaires => annotations,
        Sorte::PiecesJointes => fichiers_joints,
        Sorte::Medias => medias,
        Sorte::Vignettes => vignettes,
        _ => 0,
    };
    let mut parts: Vec<Part> = par_sorte
        .into_iter()
        .filter(|&(sorte, octets)| octets > 0 || sorte == Sorte::Pages)
        .map(|(sorte, octets)| Part {
            sorte,
            octets,
            nombre: nombre(sorte),
        })
        .collect();
    parts.sort_by(|a, b| {
        (a.sorte == Sorte::Structure)
            .cmp(&(b.sorte == Sorte::Structure))
            .then(b.octets.cmp(&a.octets))
    });

    Ok(Poids {
        total,
        parts,
        images,
        polices: lourdes,
        signe: signatures::a_des_signatures(&document, octets),
        pdfa: pdfa::declaration(&document),
        versions: versions(octets),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use lopdf::{Stream, StringFormat, dictionary};

    use super::*;
    use crate::essais::{CleEssai, Identite, PdfSigne, pdf_signe};

    /// Des octets qui ne se compressent pas (suite pseudo-aléatoire), pour des tailles sûres.
    pub(crate) fn bruit(longueur: usize, graine: u32) -> Vec<u8> {
        let mut etat = graine.wrapping_mul(2_654_435_761).max(1);
        (0..longueur)
            .map(|_| {
                etat ^= etat << 13;
                etat ^= etat >> 17;
                etat ^= etat << 5;
                (etat >> 24) as u8
            })
            .collect()
    }

    /// Une page qui a un peu de tout, chaque partie de taille connue : une image de 300 × 300
    /// pixels sans filtre (270 000 octets) et son masque (90 000), dessinée sur 100 × 100 points ;
    /// une police incorporée en partie (40 000) ; une pièce jointe (30 000) ; des métadonnées XMP
    /// d'un PDF/A-2b (8 000) ; une vignette (5 000) ; un profil de couleur (3 000) ; des données
    /// privées (12 000) ; un commentaire et son apparence (2 000) ; des signets et des balises.
    pub(crate) fn pdf_lourd() -> Document {
        let mut document = Document::with_version("1.7");
        let flux = |dictionnaire: Dictionary, contenu: Vec<u8>| Stream::new(dictionnaire, contenu);
        let masque = document.add_object(flux(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 300, "Height" => 300,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 },
            bruit(90_000, 1),
        ));
        let image = document.add_object(flux(
            dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 300, "Height" => 300,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "SMask" => masque },
            bruit(270_000, 2),
        ));
        let programme =
            document.add_object(flux(dictionary! { "Length1" => 40_000 }, bruit(40_000, 3)));
        let descripteur = document.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => "ABCDEF+Essai", "Flags" => 32,
            "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()], "ItalicAngle" => 0,
            "Ascent" => 800, "Descent" => -200, "CapHeight" => 700, "StemV" => 80, "FontFile2" => programme,
        });
        let police = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "ABCDEF+Essai",
            "FirstChar" => 32, "LastChar" => 32, "Widths" => vec![500.into()], "FontDescriptor" => descripteur,
        });
        let profil = document.add_object(flux(
            dictionary! { "N" => 3, "Alternate" => "DeviceRGB" },
            bruit(3_000, 4),
        ));
        let prive = document.add_object(flux(dictionary! {}, bruit(12_000, 5)));
        let vignette = document.add_object(flux(
            dictionary! { "Width" => 40, "Height" => 40, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 },
            bruit(5_000, 6),
        ));
        let contenu = document.add_object(flux(
            dictionary! {},
            b"q 100 0 0 100 50 600 cm /Im1 Do Q BT /F1 12 Tf 50 500 Td (Essai) Tj ET".to_vec(),
        ));
        let apparence = document.add_object(flux(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 100.into(), 50.into()] },
            bruit(2_000, 7),
        ));
        let arbre = document.new_object_id();
        let page = document.new_object_id();
        let carre = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Square", "P" => page,
            "Rect" => vec![300.into(), 300.into(), 400.into(), 350.into()],
            "AP" => dictionary! { "N" => apparence },
        });
        document.objects.insert(
            page,
            Object::Dictionary(dictionary! {
                "Type" => "Page", "Parent" => arbre, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Contents" => contenu, "Thumb" => vignette, "Annots" => vec![carre.into()], "StructParents" => 0,
                "PieceInfo" => dictionary! { "Illustrator" => dictionary! { "Private" => prive } },
                "Resources" => dictionary! {
                    "XObject" => dictionary! { "Im1" => image },
                    "Font" => dictionary! { "F1" => police },
                    "ColorSpace" => dictionary! { "CS0" => vec!["ICCBased".into(), profil.into()] },
                },
            }),
        );
        document.objects.insert(
            arbre,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let fichier = document.add_object(flux(
            dictionary! { "Type" => "EmbeddedFile" },
            bruit(30_000, 8),
        ));
        let specification = document.add_object(dictionary! {
            "Type" => "Filespec", "F" => Object::string_literal("devis.xlsx"),
            "UF" => Object::string_literal("devis.xlsx"), "EF" => dictionary! { "F" => fichier },
        });
        let mut xmp = String::from(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
             <rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\
             <pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance></rdf:Description>",
        );
        while xmp.len() < 7_980 {
            xmp.push_str("<!-- remplissage -->");
        }
        xmp.truncate(7_980);
        xmp.push_str("</rdf:RDF></x:xmpmeta>");
        let metadonnees = document.add_object(flux(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            xmp.into_bytes(),
        ));
        let signet = document.new_object_id();
        let signets = document.add_object(
            dictionary! { "Type" => "Outlines", "First" => signet, "Last" => signet, "Count" => 1 },
        );
        document.objects.insert(
            signet,
            Object::Dictionary(dictionary! {
                "Title" => Object::String(b"Introduction".to_vec(), StringFormat::Literal), "Parent" => signets,
                "Dest" => vec![page.into(), "Fit".into()],
            }),
        );
        let element = document.new_object_id();
        let structure = document.add_object(dictionary! { "Type" => "StructTreeRoot", "K" => element,
            "ParentTree" => dictionary! { "Nums" => vec![0.into(), vec![element.into()].into()] } });
        document.objects.insert(
            element,
            Object::Dictionary(dictionary! { "Type" => "StructElem", "S" => "P", "P" => structure, "Pg" => page, "K" => 0 }),
        );
        let catalogue = document.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => arbre, "Outlines" => signets, "Metadata" => metadonnees,
            "StructTreeRoot" => structure, "MarkInfo" => dictionary! { "Marked" => true },
            "Names" => dictionary! { "EmbeddedFiles" => dictionary! {
                "Names" => vec![Object::string_literal("devis.xlsx"), specification.into()] } },
        });
        let info =
            document.add_object(dictionary! { "Title" => Object::string_literal("Rapport") });
        document.trailer.set("Root", catalogue);
        document.trailer.set("Info", info);
        document
    }

    pub(crate) fn ecrit(mut document: Document, modernes: bool) -> Vec<u8> {
        let mut octets = Vec::new();
        if modernes {
            document.save_modern(&mut octets).unwrap();
        } else {
            document.save_to(&mut octets).unwrap();
        }
        octets
    }

    fn part(poids: &Poids, sorte: Sorte) -> (u64, usize) {
        poids
            .parts
            .iter()
            .find(|p| p.sorte == sorte)
            .map_or((0, 0), |p| (p.octets, p.nombre))
    }

    /// Chaque sorte a au moins la taille de ce qu'elle contient, et guère plus.
    fn verifier(poids: &Poids, marge: u64) {
        assert_eq!(
            poids.parts.iter().map(|p| p.octets).sum::<u64>(),
            poids.total
        );
        for (sorte, attendu, nombre) in [
            (Sorte::Images, 360_000, 1),
            (Sorte::Polices, 40_000, 1),
            (Sorte::PiecesJointes, 30_000, 1),
            (Sorte::DonneesPrivees, 12_000, 0),
            (Sorte::Metadonnees, 8_000, 0),
            (Sorte::Vignettes, 5_000, 1),
            (Sorte::ProfilsCouleur, 3_000, 0),
            (Sorte::Commentaires, 2_000, 1),
        ] {
            let (octets, compte) = part(poids, sorte);
            assert!(
                (attendu..attendu + marge).contains(&octets),
                "{sorte:?} : {octets} octets, {attendu} attendus"
            );
            assert_eq!(compte, nombre, "{sorte:?}");
        }
        for sorte in [
            Sorte::Pages,
            Sorte::Signets,
            Sorte::Balises,
            Sorte::Structure,
        ] {
            assert!(part(poids, sorte).0 > 0, "{sorte:?}");
        }
        assert_eq!(part(poids, Sorte::Pages).1, 1);
        // La structure en dernier, les autres de la plus lourde à la plus légère.
        assert_eq!(poids.parts[0].sorte, Sorte::Images);
        assert_eq!(poids.parts.last().unwrap().sorte, Sorte::Structure);
    }

    #[test]
    fn mesure_ce_qui_pese_dans_un_pdf_classique() {
        let octets = ecrit(pdf_lourd(), false);
        let poids = peser(&octets, "essai.pdf").unwrap();
        assert_eq!(poids.total, octets.len() as u64);
        verifier(&poids, 1_000);
        // L'image, son masque compris, sur 100 points : 216 points par pouce.
        assert_eq!(
            poids.images,
            [ImageLourde {
                page: Some(0),
                largeur: 300,
                hauteur: 300,
                octets: part(&poids, Sorte::Images).0,
                format: "brute",
                ppp: Some(216),
            }]
        );
        assert_eq!(poids.polices.len(), 1);
        assert_eq!(
            (
                poids.polices[0].nom.as_str(),
                poids.polices[0].exemplaires,
                poids.polices[0].partielle
            ),
            ("Essai", 1, true)
        );
        assert!(poids.polices[0].octets >= 40_000);
        assert_eq!(poids.pdfa.as_deref(), Some("PDF/A-2b"));
        assert!(!poids.signe);
        assert_eq!(poids.versions, 1);
    }

    #[test]
    fn partage_les_flux_d_objets_entre_les_objets_qu_ils_rangent() {
        let octets = ecrit(pdf_lourd(), true);
        assert!(String::from_utf8_lossy(&octets).contains("/ObjStm"));
        verifier(&peser(&octets, "essai.pdf").unwrap(), 1_000);
    }

    #[test]
    fn compte_les_anciennes_versions_dans_la_structure() {
        let octets = ecrit(pdf_lourd(), false);
        let avant = peser(&octets, "essai.pdf").unwrap();
        // Un enregistrement ajouté : les métadonnées remplacées par d'autres, aussi lourdes.
        let document = charger(&octets, "essai.pdf").unwrap();
        let id = document
            .catalog()
            .unwrap()
            .get(b"Metadata")
            .unwrap()
            .as_reference()
            .unwrap();
        let racine = document
            .trailer
            .get(b"Root")
            .unwrap()
            .as_reference()
            .unwrap();
        let texte = String::from_utf8_lossy(&octets);
        let precedente: usize = texte[texte.rfind("startxref").unwrap() + 9..]
            .split_ascii_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let mut ajout = octets.clone();
        let debut = ajout.len() + 1;
        let nouvelles = bruit(8_000, 9);
        ajout.extend_from_slice(
            format!(
                "\n{} {} obj\n<< /Type /Metadata /Subtype /XML /Length 8000 >>\nstream\n",
                id.0, id.1
            )
            .as_bytes(),
        );
        ajout.extend_from_slice(&nouvelles);
        ajout.extend_from_slice(b"\nendstream\nendobj\n");
        let table = ajout.len();
        ajout.extend_from_slice(
            format!(
                "xref\n{} 1\n{debut:010} {:05} n\r\ntrailer\n<< /Size {} /Root {} {} R /Prev {precedente} >>\nstartxref\n{table}\n%%EOF\n",
                id.0, id.1, document.max_id + 1, racine.0, racine.1
            )
            .as_bytes(),
        );
        let apres = peser(&ajout, "essai.pdf").unwrap();
        assert_eq!(apres.versions, 2);
        assert_eq!(
            apres.parts.iter().map(|p| p.octets).sum::<u64>(),
            apres.total
        );
        // Les nouvelles métadonnées comptent pour elles ; les anciennes, dans la structure.
        let metadonnees = part(&apres, Sorte::Metadonnees).0;
        assert!((8_000..9_000).contains(&metadonnees), "{metadonnees}");
        assert!(part(&apres, Sorte::Structure).0 >= part(&avant, Sorte::Structure).0 + 8_000);
        // Le nouveau texte n'est plus celui d'un PDF/A.
        assert_eq!(apres.pdfa, None);
    }

    #[test]
    fn dit_qu_un_pdf_est_signe() {
        let autorite = Identite::autorite(CleEssai::p256("poids"), "Autorité d'essai");
        let signe = pdf_signe(&PdfSigne {
            signataire: &autorite,
            autres: Vec::new(),
            sous_filtre: "ETSI.CAdES.detached",
            date: 1_764_000_000,
            horodatage: None,
            certification: None,
            horodatage_du_document: false,
        });
        let poids = peser(&signe, "signé.pdf").unwrap();
        assert!(poids.signe);
        assert_eq!(
            poids.parts.iter().map(|p| p.octets).sum::<u64>(),
            poids.total
        );
    }

    #[test]
    fn mesure_un_flux_qui_contient_le_mot_endobj() {
        let mut document = Document::with_version("1.7");
        let mut contenu = bruit(5_000, 10);
        contenu.extend_from_slice(b"endobj endobj");
        contenu.extend(bruit(5_000, 11));
        let fichier = document.add_object(Stream::new(
            dictionary! { "Type" => "EmbeddedFile" },
            contenu,
        ));
        let specification = document.add_object(
            dictionary! { "Type" => "Filespec", "EF" => dictionary! { "F" => fichier } },
        );
        let arbre = document.new_object_id();
        let page = document.add_object(dictionary! { "Type" => "Page", "Parent" => arbre,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()] });
        document.objects.insert(
            arbre,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre,
            "Names" => dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("a"), specification.into()] } } });
        document.trailer.set("Root", catalogue);
        let poids = peser(&ecrit(document, false), "essai.pdf").unwrap();
        let (octets, nombre) = part(&poids, Sorte::PiecesJointes);
        assert!((10_013..10_500).contains(&octets), "{octets}");
        assert_eq!(nombre, 1);
    }

    /// Sur de vrais PDF (dossier `AUTOMAT_POIDS_CORPUS`) : ce qui pèse dans chacun, sorte par
    /// sorte, la somme égale à la taille du fichier.
    #[test]
    #[ignore = "corpus de PDF réels, à lancer à la main"]
    fn corpus() {
        let dossier = std::env::var("AUTOMAT_POIDS_CORPUS").expect("AUTOMAT_POIDS_CORPUS");
        let mut fichiers: Vec<_> = std::fs::read_dir(&dossier)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")))
            .collect();
        fichiers.sort();
        for chemin in fichiers {
            let octets = std::fs::read(&chemin).unwrap();
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            match peser(&octets, &nom) {
                Ok(poids) => {
                    assert_eq!(
                        poids.parts.iter().map(|p| p.octets).sum::<u64>(),
                        poids.total,
                        "{nom}"
                    );
                    let parts: Vec<String> = poids
                        .parts
                        .iter()
                        .map(|p| format!("{:?} {} ({})", p.sorte, p.octets, p.nombre))
                        .collect();
                    println!(
                        "{nom} : {} octets, {} version(s){}{}\n  {}",
                        poids.total,
                        poids.versions,
                        if poids.signe { ", signé" } else { "" },
                        poids
                            .pdfa
                            .as_deref()
                            .map(|p| format!(", {p}"))
                            .unwrap_or_default(),
                        parts.join(" · ")
                    );
                    for image in &poids.images {
                        println!(
                            "  image {}×{} {} {} octets, page {:?}, {:?} ppp",
                            image.largeur,
                            image.hauteur,
                            image.format,
                            image.octets,
                            image.page,
                            image.ppp
                        );
                    }
                    for police in &poids.polices {
                        println!(
                            "  police {} × {} : {} octets{}",
                            police.nom,
                            police.exemplaires,
                            police.octets,
                            if police.partielle { "" } else { " (entière)" }
                        );
                    }
                }
                Err(erreur) => println!("{nom} : {}", erreur.message),
            }
        }
    }
}
