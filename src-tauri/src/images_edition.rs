//! Modifier les images d'un PDF (1.3.0) : celles que la page dessine elle-même, une par une (pas
//! celles d'un formulaire XObject, un groupe que d'autres pages peuvent réutiliser). Chacune est
//! désignée par son rang dans l'ordre où la page les dessine, dans le PDF d'origine : les
//! modifications sont toujours rejouées depuis lui, comme les autres retouches du lecteur.
//!
//! Une image se déplace, s'agrandit ou se réduit dans un nouveau cadre (tournée ou retournée dans le
//! PDF, elle le reste), se remplace par une autre (centrée dans son cadre, droite à l'écran et sans
//! être déformée), ou se supprime. Elle se recadre, pivote d'un quart de tour ou se retourne (1.3.0,
//! étape 2) : la partie gardée, retournée puis tournée, est centrée sans être déformée dans son
//! cadre. Son dessin est entouré d'un « q … cm … Q » qui ne change rien d'autre sur la page (un
//! tracé de découpe en plus, pour une image recadrée : les bords coupés sont cachés, pas effacés) ;
//! une image supprimée n'est plus dessinée.

use std::collections::BTreeMap;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};

use crate::annotations::Zone;
use crate::erreur::Erreur;
use crate::geometrie::{Cadre, Matrice, boite, resoudre};
use crate::images::ImagePdf;
use crate::marques;
use crate::pdf::contenu_page;

/// Les coins du carré unité, où toute image est dessinée avant sa matrice.
const CARRE_UNITE: [(f64, f64); 4] = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
/// Le préfixe du nom d'une image de remplacement dans les ressources de la page.
const PREFIXE: &str = "AutomatImage";

/// Une image que la page dessine elle-même, telle que le lecteur la montre.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageModifiable {
    /// Son rang parmi les images que la page dessine, dans l'ordre (la dernière est au-dessus).
    pub rang: usize,
    /// Sa place sur la page affichée (points, depuis le coin haut gauche).
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
    /// Sa définition, en pixels.
    pub pixels: (u32, u32),
}

/// Ce que le lecteur a fait d'une image : son état, rejoué sur le PDF d'origine.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RetoucheImage {
    /// La page, à partir de 0.
    pub page: usize,
    pub rang: usize,
    #[serde(default)]
    pub supprimee: bool,
    /// Son nouveau cadre sur la page affichée ; sinon, celui d'origine.
    #[serde(default)]
    pub zone: Option<Zone>,
    /// Le fichier de l'image qui la remplace.
    #[serde(default)]
    pub remplacement: Option<String>,
    /// Pivotée de quarts de tour dans le sens des aiguilles d'une montre, à l'écran : 0, 90, 180 ou 270.
    #[serde(default)]
    pub rotation: i64,
    /// Retournée de gauche à droite (avant d'être pivotée).
    #[serde(default)]
    pub miroir: bool,
    /// La partie gardée, en fractions de l'image entière, depuis son coin haut gauche, avant
    /// qu'elle soit retournée ou pivotée.
    #[serde(default)]
    pub recadrage: Option<Zone>,
}

/// Une image dessinée par la page : l'opération qui la dessine, et la matrice courante alors.
struct Dessin {
    operation: usize,
    ctm: Matrice,
    pixels: (u32, u32),
}

fn entier(dictionnaire: &Dictionary, cles: &[&[u8]]) -> u32 {
    cles.iter()
        .find_map(|cle| dictionnaire.get(cle).ok()?.as_i64().ok())
        .map_or(0, |n| n.clamp(0, i64::from(u32::MAX)) as u32)
}

/// Les images XObject des ressources de la page (héritées du parent comprises), par nom.
fn images_de_la_page(document: &Document, id_page: ObjectId) -> BTreeMap<Vec<u8>, (u32, u32)> {
    let mut images = BTreeMap::new();
    let (propres, heritees) = document
        .get_page_resources(id_page)
        .unwrap_or((None, Vec::new()));
    let dictionnaires = propres.into_iter().cloned().chain(
        heritees
            .into_iter()
            .filter_map(|id| document.get_dictionary(id).ok().cloned()),
    );
    for ressources in dictionnaires {
        let Some(objets) = ressources
            .get(b"XObject")
            .ok()
            .and_then(|o| resoudre(document, o).as_dict().ok())
        else {
            continue;
        };
        for (nom, objet) in objets {
            let Ok(flux) = resoudre(document, objet).as_stream() else {
                continue;
            };
            if flux.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image") {
                images.entry(nom.clone()).or_insert((
                    entier(&flux.dict, &[b"Width"]),
                    entier(&flux.dict, &[b"Height"]),
                ));
            }
        }
    }
    images
}

/// Les images que dessinent ces opérations du contenu de la page, dans l'ordre.
fn dessins(images: &BTreeMap<Vec<u8>, (u32, u32)>, operations: &[Operation]) -> Vec<Dessin> {
    let mut liste = Vec::new();
    let mut pile = Vec::new();
    let mut ctm = Matrice::IDENTITE;
    for (rang, operation) in operations.iter().enumerate() {
        let o = &operation.operands;
        match operation.operator.as_str() {
            "q" => pile.push(ctm),
            // Un « Q » de trop est ignoré, comme le font les lecteurs.
            "Q" => ctm = pile.pop().unwrap_or(ctm),
            "cm" => {
                if let Some(matrice) = Matrice::de_nombres(o) {
                    ctm = matrice.puis(ctm);
                }
            }
            "Do" => {
                if let Some(pixels) = o
                    .first()
                    .and_then(|nom| nom.as_name().ok())
                    .and_then(|nom| images.get(nom))
                {
                    liste.push(Dessin {
                        operation: rang,
                        ctm,
                        pixels: *pixels,
                    });
                }
            }
            "BI" => {
                if let Some(Object::Stream(image)) = o.first() {
                    liste.push(Dessin {
                        operation: rang,
                        ctm,
                        pixels: (
                            entier(&image.dict, &[b"W", b"Width"]),
                            entier(&image.dict, &[b"H", b"Height"]),
                        ),
                    });
                }
            }
            _ => {}
        }
    }
    liste
}

/// Une page : son identifiant, ses opérations, son cadre ; `None` si son contenu est illisible.
fn lire_page(document: &Document, page: usize) -> Option<(ObjectId, Vec<Operation>, Cadre)> {
    let id = *document.get_pages().values().nth(page)?;
    let dictionnaire = document.get_dictionary(id).ok()?;
    let operations = Content::decode(&contenu_page(document, dictionnaire)?)
        .ok()?
        .operations;
    Some((id, operations, Cadre::de_page(document, dictionnaire)))
}

/// La place d'une image sur la page affichée : [gauche, bas, droite, haut], axe vertical vers le haut.
fn cadre_vue(ctm: Matrice, cadre: &Cadre) -> [f64; 4] {
    boite(ctm.puis(cadre.vers_vue()), &CARRE_UNITE)
}

/// Les images que chaque page dessine elle-même (une liste par page, dans l'ordre des pages).
pub fn images_modifiables(document: &Document) -> Vec<Vec<ImageModifiable>> {
    (0..document.get_pages().len())
        .map(|page| {
            let Some((id, operations, cadre)) = lire_page(document, page) else {
                return Vec::new();
            };
            let (_, hauteur) = cadre.taille_vue();
            dessins(&images_de_la_page(document, id), &operations)
                .into_iter()
                .enumerate()
                .map(|(rang, dessin)| {
                    let [gauche, bas, droite, haut] = cadre_vue(dessin.ctm, &cadre);
                    ImageModifiable {
                        rang,
                        x: gauche,
                        y: hauteur - haut,
                        largeur: droite - gauche,
                        hauteur: haut - bas,
                        pixels: dessin.pixels,
                    }
                })
                .collect()
        })
        .collect()
}

/// Le rectangle `[gauche, bas, droite, haut]` (axe vertical vers le haut) d'une zone de la page
/// affichée.
fn rectangle_vue(zone: &Zone, hauteur: f64) -> [f64; 4] {
    [
        zone.x,
        hauteur - zone.y - zone.hauteur,
        zone.x + zone.largeur,
        hauteur - zone.y,
    ]
}

/// Un quart de tour (ou plusieurs) dans le sens des aiguilles d'une montre, axe vertical vers le haut.
fn quart_de_tour(degres: i64) -> Matrice {
    match degres.rem_euclid(360) / 90 {
        1 => Matrice([0.0, -1.0, 1.0, 0.0, 0.0, 0.0]),
        2 => Matrice([-1.0, 0.0, 0.0, -1.0, 0.0, 0.0]),
        3 => Matrice([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]),
        _ => Matrice::IDENTITE,
    }
}

/// Où dessiner une image retouchée, sur la page affichée (axe vertical vers le haut).
struct Placement {
    /// Du carré unité de l'image à la page affichée.
    matrice: Matrice,
    /// Le rectangle de la partie gardée, quand l'image est recadrée : on découpe le dessin à ses bords.
    decoupe: Option<[f64; 4]>,
}

/// L'image que `source` dessine (du carré unité à la page affichée), recadrée, retournée puis
/// pivotée comme le dit la retouche, et centrée sans être déformée dans le rectangle `cadre` de la
/// page affichée (axe vertical vers le haut). `None` pour une image ou un cadre de taille nulle.
fn placer(source: Matrice, retouche: &RetoucheImage, cadre: [f64; 4]) -> Option<Placement> {
    // L'image entière, ramenée au carré unité (axe vertical vers le haut).
    let entiere = boite(source, &CARRE_UNITE);
    let (l, h) = (entiere[2] - entiere[0], entiere[3] - entiere[1]);
    if l < 1e-9 || h < 1e-9 {
        return None;
    }
    let normaliser =
        Matrice::translation(-entiere[0], -entiere[1]).puis(Matrice::echelle(1.0 / l, 1.0 / h));
    // Retournée puis pivotée autour de son centre : le carré unité reste le carré unité.
    let tourner = Matrice::translation(-0.5, -0.5)
        .puis(Matrice::echelle(
            if retouche.miroir { -1.0 } else { 1.0 },
            1.0,
        ))
        .puis(quart_de_tour(retouche.rotation))
        .puis(Matrice::translation(0.5, 0.5));
    // La partie gardée (fractions depuis le haut), dans le carré unité, axe vers le haut ; vide ou
    // illisible, l'image entière.
    let gardee = retouche
        .recadrage
        .as_ref()
        .map(|r| {
            [
                r.x.clamp(0.0, 1.0),
                (1.0 - r.y - r.hauteur).clamp(0.0, 1.0),
                (r.x + r.largeur).clamp(0.0, 1.0),
                (1.0 - r.y).clamp(0.0, 1.0),
            ]
        })
        .filter(|g| g[2] - g[0] > 1e-6 && g[3] - g[1] > 1e-6)
        .unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let recadree =
        gardee[0] > 1e-6 || gardee[1] > 1e-6 || gardee[2] < 1.0 - 1e-6 || gardee[3] < 1.0 - 1e-6;
    let coins = [
        (gardee[0], gardee[1]),
        (gardee[2], gardee[1]),
        (gardee[0], gardee[3]),
        (gardee[2], gardee[3]),
    ];
    let vue = boite(tourner, &coins);
    let (gl, gh) = (vue[2] - vue[0], vue[3] - vue[1]);
    // Sa taille une fois pivotée, puis centrée dans le cadre sans être déformée.
    let (pl, ph) = if retouche.rotation.rem_euclid(180) == 0 {
        (gl * l, gh * h)
    } else {
        (gl * h, gh * l)
    };
    let (cl, ch) = (cadre[2] - cadre[0], cadre[3] - cadre[1]);
    let echelle = (cl / pl.max(1e-9)).min(ch / ph.max(1e-9));
    if !(echelle.is_finite() && echelle > 1e-9) {
        return None;
    }
    let (fl, fh) = (pl * echelle, ph * echelle);
    let place = [
        cadre[0] + (cl - fl) / 2.0,
        cadre[1] + (ch - fh) / 2.0,
        cadre[0] + (cl + fl) / 2.0,
        cadre[1] + (ch + fh) / 2.0,
    ];
    let ajuster = Matrice::translation(-vue[0], -vue[1])
        .puis(Matrice::echelle(fl / gl, fh / gh))
        .puis(Matrice::translation(place[0], place[1]));
    Some(Placement {
        matrice: source.puis(normaliser).puis(tourner).puis(ajuster),
        decoupe: recadree.then_some(place),
    })
}

fn operation_cm(matrice: Matrice) -> Operation {
    Operation::new(
        "cm",
        matrice.0.iter().map(|v| Object::Real(*v as f32)).collect(),
    )
}

/// Un nom libre dans les ressources XObject de la page.
fn nom_libre(pris: &Dictionary) -> Vec<u8> {
    (0..)
        .map(|n| format!("{PREFIXE}{n}").into_bytes())
        .find(|nom| !pris.has(nom))
        .unwrap_or_else(|| PREFIXE.as_bytes().to_vec())
}

/// Applique les retouches d'images au document, page par page, depuis leur contenu d'origine.
/// `lire` donne l'image d'un fichier de remplacement. Une page dont le contenu ne se lit pas, ou
/// une image introuvable, est laissée telle quelle.
pub fn appliquer(
    document: &mut Document,
    retouches: &[RetoucheImage],
    lire: impl Fn(&str) -> Result<ImagePdf, Erreur>,
) -> Result<(), Erreur> {
    let mut par_page: BTreeMap<usize, Vec<&RetoucheImage>> = BTreeMap::new();
    for retouche in retouches {
        par_page.entry(retouche.page).or_default().push(retouche);
    }
    for (page, retouches) in par_page {
        let Some((id_page, operations, cadre)) = lire_page(document, page) else {
            continue;
        };
        let (_, hauteur) = cadre.taille_vue();
        let dessins = dessins(&images_de_la_page(document, id_page), &operations);
        // Les ressources de la page, avec celles qu'elle hérite : de quoi ajouter une image.
        let mut ressources = document
            .get_page_resources(id_page)
            .ok()
            .and_then(|(propres, heritees)| {
                propres.cloned().or_else(|| {
                    heritees
                        .first()
                        .and_then(|id| document.get_dictionary(*id).ok().cloned())
                })
            })
            .unwrap_or_default();
        let mut objets = ressources
            .get(b"XObject")
            .ok()
            .and_then(|o| resoudre(document, o).as_dict().ok())
            .cloned()
            .unwrap_or_default();
        let mut remplacements: BTreeMap<usize, Vec<Operation>> = BTreeMap::new();
        let mut modifiee = false;
        for retouche in retouches {
            let Some(dessin) = dessins.get(retouche.rang) else {
                continue;
            };
            modifiee = true;
            if retouche.supprimee {
                remplacements.insert(dessin.operation, Vec::new());
                continue;
            }
            let Some(inverse) = inverse(dessin.ctm) else {
                continue;
            };
            let voulu = retouche.zone.as_ref().map_or_else(
                || cadre_vue(dessin.ctm, &cadre),
                |zone| rectangle_vue(zone, hauteur),
            );
            // L'image, du carré unité à la page affichée : celle d'origine où le PDF la dessine (une
            // image tournée ou retournée le reste) ; celle qui la remplace, droite.
            let (source, dessiner) = match &retouche.remplacement {
                Some(chemin) => {
                    let image = lire(chemin)?;
                    let pixels = (f64::from(image.largeur), f64::from(image.hauteur));
                    let (objet, _) = marques::ajouter_image(document, image);
                    let nom = nom_libre(&objets);
                    objets.set(nom.clone(), objet);
                    (
                        Matrice::echelle(pixels.0.max(1.0), pixels.1.max(1.0)),
                        Operation::new("Do", vec![Object::Name(nom)]),
                    )
                }
                None => (
                    dessin.ctm.puis(cadre.vers_vue()),
                    operations[dessin.operation].clone(),
                ),
            };
            let Some(placement) = placer(source, retouche, voulu) else {
                continue;
            };
            // Du repère de la page affichée à celui où l'image est dessinée (sa matrice d'origine).
            let vers_dessin = cadre.depuis_vue().puis(inverse);
            let mut suite = vec![Operation::new("q", Vec::new())];
            if let Some([gauche, bas, droite, haut]) = placement.decoupe {
                for (rang, (x, y)) in [(gauche, bas), (droite, bas), (droite, haut), (gauche, haut)]
                    .into_iter()
                    .enumerate()
                {
                    let (x, y) = vers_dessin.point(x, y);
                    suite.push(Operation::new(
                        if rang == 0 { "m" } else { "l" },
                        vec![Object::Real(x as f32), Object::Real(y as f32)],
                    ));
                }
                for operateur in ["h", "W", "n"] {
                    suite.push(Operation::new(operateur, Vec::new()));
                }
            }
            suite.extend([
                operation_cm(placement.matrice.puis(vers_dessin)),
                dessiner,
                Operation::new("Q", Vec::new()),
            ]);
            remplacements.insert(dessin.operation, suite);
        }
        if !modifiee {
            continue;
        }
        let mut nouvelles = Vec::with_capacity(operations.len() + 4 * remplacements.len());
        for (rang, operation) in operations.into_iter().enumerate() {
            match remplacements.remove(&rang) {
                Some(suite) => nouvelles.extend(suite),
                None => nouvelles.push(operation),
            }
        }
        let contenu = Content {
            operations: nouvelles,
        }
        .encode()
        .map_err(|_| Erreur::simple("Une page n'a pas pu être réécrite."))?;
        let flux = document.add_object(Stream::new(Dictionary::new(), contenu));
        if !objets.is_empty() {
            ressources.set("XObject", objets);
        }
        let page = document
            .get_dictionary_mut(id_page)
            .map_err(|_| Erreur::simple("Une page n'a pas pu être modifiée."))?;
        page.set("Contents", flux);
        page.set("Resources", ressources);
    }
    Ok(())
}

/// L'inverse d'une matrice, si elle en a un (une image de taille nulle n'en a pas).
fn inverse(matrice: Matrice) -> Option<Matrice> {
    let [a, b, c, d, ..] = matrice.0;
    ((a * d - b * c).abs() > 1e-12).then(|| matrice.inverse())
}

#[cfg(test)]
mod tests {
    use lopdf::dictionary;

    use super::*;

    /// Une image de `l` × `h` pixels, en gris.
    fn flux_image(l: u32, h: u32) -> Stream {
        Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => i64::from(l), "Height" => i64::from(h),
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![128; (l * h) as usize],
        )
    }

    /// Une page A4 (rotation `tourner`) dont le contenu est `contenu`, avec deux images, « Im0 » (4 ×
    /// 2 pixels) et « Im1 » (3 × 3), et un formulaire « Fm0 » qui dessine Im0.
    fn document(contenu: &str, tourner: i64) -> Document {
        let mut document = Document::with_version("1.7");
        let arbre = document.new_object_id();
        let im0 = document.add_object(flux_image(4, 2));
        let im1 = document.add_object(flux_image(3, 3));
        let forme = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
                "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => im0 } },
            },
            b"/Im0 Do".to_vec(),
        ));
        let flux = document.add_object(Stream::new(Dictionary::new(), contenu.as_bytes().to_vec()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => arbre, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Rotate" => tourner,
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => im0, "Im1" => im1, "Fm0" => forme } },
            "Contents" => flux,
        });
        document.objects.insert(
            arbre,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
            ),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        document
    }

    const CONTENU: &str = "q 200 0 0 100 72 642 cm /Im0 Do Q\n\
        q 50 0 0 50 300 300 cm /Fm0 Do Q\n\
        q 30 0 0 30 400 100 cm BI /W 2 /H 1 /CS /G /BPC 8 ID AA EI Q\n\
        q 60 0 0 60 100 100 cm /Im1 Do Q";

    fn cadres(document: &Document) -> Vec<(usize, [i64; 4])> {
        images_modifiables(document)[0]
            .iter()
            .map(|i| {
                (
                    i.rang,
                    [i.x, i.y, i.largeur, i.hauteur].map(|v| v.round() as i64),
                )
            })
            .collect()
    }

    fn zone(x: f64, y: f64, largeur: f64, hauteur: f64) -> Option<Zone> {
        Some(Zone {
            x,
            y,
            largeur,
            hauteur,
        })
    }

    /// Les découpes de la première page : le rectangle de chaque tracé suivi de « W », sur la page
    /// affichée (x, y depuis le haut, largeur, hauteur), arrondi.
    fn decoupes(document: &Document) -> Vec<[i64; 4]> {
        let (_, operations, cadre) = lire_page(document, 0).unwrap();
        let (_, hauteur) = cadre.taille_vue();
        let (mut pile, mut ctm, mut points, mut liste) =
            (Vec::new(), Matrice::IDENTITE, Vec::new(), Vec::new());
        for operation in &operations {
            let o = &operation.operands;
            match operation.operator.as_str() {
                "q" => pile.push(ctm),
                "Q" => ctm = pile.pop().unwrap_or(ctm),
                "cm" => ctm = Matrice::de_nombres(o).unwrap().puis(ctm),
                "m" | "l" => points.push((
                    f64::from(o[0].as_float().unwrap()),
                    f64::from(o[1].as_float().unwrap()),
                )),
                "W" => {
                    let [g, b, d, h] = boite(ctm.puis(cadre.vers_vue()), &points);
                    liste.push([g, hauteur - h, d - g, h - b].map(|v| v.round() as i64));
                }
                "n" => points.clear(),
                _ => {}
            }
        }
        liste
    }

    /// Où la matrice qui dessine la première image de la page envoie des coins de son carré unité
    /// (sur la page, arrondi).
    fn coins(document: &Document, points: &[(f64, f64)]) -> Vec<(i64, i64)> {
        let (id, operations, _) = lire_page(document, 0).unwrap();
        let ctm = dessins(&images_de_la_page(document, id), &operations)[0].ctm;
        points
            .iter()
            .map(|&(x, y)| {
                let (x, y) = ctm.point(x, y);
                (x.round() as i64, y.round() as i64)
            })
            .collect()
    }

    #[test]
    fn recadre_une_image_et_decoupe_son_dessin_aux_bords_gardes() {
        let mut document = document(CONTENU, 0);
        // Sa moitié droite gardée (100 × 100 points), posée en (100, 200).
        appliquer(
            &mut document,
            &[RetoucheImage {
                rang: 0,
                zone: zone(100.0, 200.0, 100.0, 100.0),
                recadrage: zone(0.5, 0.0, 0.5, 1.0),
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        // L'image entière est dessinée à gauche de la partie gardée ; la découpe ne laisse voir
        // que celle-ci. Les autres images n'ont pas de découpe.
        assert_eq!(cadres(&document)[0], (0, [0, 200, 200, 100]));
        assert_eq!(decoupes(&document), vec![[100, 200, 100, 100]]);

        // Le haut et le bas coupés d'un quart, sur l'image entière laissée en place : la partie
        // gardée, 200 × 50, au milieu de son cadre d'origine.
        let mut document = self::document(CONTENU, 0);
        appliquer(
            &mut document,
            &[RetoucheImage {
                rang: 0,
                zone: zone(72.0, 125.0, 200.0, 50.0),
                recadrage: zone(0.0, 0.25, 1.0, 0.5),
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(cadres(&document)[0], (0, [72, 100, 200, 100]));
        assert_eq!(decoupes(&document), vec![[72, 125, 200, 50]]);

        // Sur une page tournée d'un quart de tour, la moitié du haut (à l'écran) gardée sur place.
        let mut document = self::document("q 200 0 0 100 72 642 cm /Im0 Do Q", 90);
        assert_eq!(cadres(&document), vec![(0, [642, 72, 100, 200])]);
        appliquer(
            &mut document,
            &[RetoucheImage {
                rang: 0,
                zone: zone(642.0, 72.0, 100.0, 100.0),
                recadrage: zone(0.0, 0.0, 1.0, 0.5),
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(cadres(&document), vec![(0, [642, 72, 100, 200])]);
        assert_eq!(decoupes(&document), vec![[642, 72, 100, 100]]);
    }

    #[test]
    fn pivote_et_retourne_une_image() {
        // Le coin haut gauche de l'image est (0, 1) dans son carré unité ; le bas gauche, (0, 0).
        let haut_gauche_et_bas_gauche = [(0.0, 1.0), (0.0, 0.0)];
        // D'origine : 200 × 100 points, de (72, 642) à (272, 742) sur la page.
        assert_eq!(
            coins(&document(CONTENU, 0), &haut_gauche_et_bas_gauche),
            vec![(72, 742), (72, 642)]
        );
        let retouchee = |retouche: RetoucheImage| {
            let mut document = document(CONTENU, 0);
            appliquer(&mut document, &[retouche], |_| unreachable!()).unwrap();
            document
        };
        // Un quart de tour à droite, dans un cadre de 100 × 200 : le haut gauche passe en haut à
        // droite, le bas gauche en haut à gauche.
        let pivotee = retouchee(RetoucheImage {
            rang: 0,
            zone: zone(100.0, 100.0, 100.0, 200.0),
            rotation: 90,
            ..Default::default()
        });
        assert_eq!(cadres(&pivotee)[0], (0, [100, 100, 100, 200]));
        assert_eq!(
            coins(&pivotee, &haut_gauche_et_bas_gauche),
            vec![(200, 742), (100, 742)]
        );
        // Retournée de gauche à droite, à sa place : le haut gauche passe en haut à droite.
        let retournee = retouchee(RetoucheImage {
            rang: 0,
            miroir: true,
            ..Default::default()
        });
        assert_eq!(cadres(&retournee)[0], (0, [72, 100, 200, 100]));
        assert_eq!(
            coins(&retournee, &haut_gauche_et_bas_gauche),
            vec![(272, 742), (272, 642)]
        );
        // Un demi-tour : le haut gauche passe en bas à droite.
        let renversee = retouchee(RetoucheImage {
            rang: 0,
            rotation: 180,
            ..Default::default()
        });
        assert_eq!(
            coins(&renversee, &haut_gauche_et_bas_gauche),
            vec![(272, 642), (272, 742)]
        );
        // Un quart de tour à gauche après le miroir : le haut gauche passe en haut à gauche.
        let les_deux = retouchee(RetoucheImage {
            rang: 0,
            zone: zone(100.0, 100.0, 100.0, 200.0),
            rotation: 270,
            miroir: true,
            ..Default::default()
        });
        assert_eq!(
            coins(&les_deux, &haut_gauche_et_bas_gauche),
            vec![(100, 742), (200, 742)]
        );
    }

    #[test]
    fn recadre_puis_pivote_et_pivote_une_image_remplacee() {
        // La moitié gauche gardée puis pivotée d'un quart de tour à droite : elle devient le haut
        // de l'image pivotée, qui descend sous le cadre (caché par la découpe).
        let mut document = document(CONTENU, 0);
        appliquer(
            &mut document,
            &[RetoucheImage {
                rang: 0,
                zone: zone(300.0, 300.0, 100.0, 100.0),
                recadrage: zone(0.0, 0.0, 0.5, 1.0),
                rotation: 90,
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(cadres(&document)[0], (0, [300, 300, 100, 200]));
        assert_eq!(decoupes(&document), vec![[300, 300, 100, 100]]);

        // Une image de 30 × 10 pixels qui en remplace une autre, pivotée : 20 × 60 dans son cadre.
        let png = {
            let mut octets = Vec::new();
            image::RgbImage::from_pixel(30, 10, image::Rgb([200, 30, 30]))
                .write_to(
                    &mut std::io::Cursor::new(&mut octets),
                    image::ImageFormat::Png,
                )
                .unwrap();
            octets
        };
        let mut document = self::document(CONTENU, 0);
        appliquer(
            &mut document,
            &[RetoucheImage {
                rang: 2,
                zone: zone(100.0, 100.0, 20.0, 60.0),
                remplacement: Some("logo.png".into()),
                rotation: 90,
                ..Default::default()
            }],
            |chemin| crate::images::image_decodee(&png, chemin),
        )
        .unwrap();
        assert_eq!(cadres(&document)[2], (2, [100, 100, 20, 60]));
        assert!(decoupes(&document).is_empty());
    }

    #[test]
    fn liste_les_images_que_la_page_dessine_elle_meme() {
        let document = document(CONTENU, 0);
        let images = &images_modifiables(&document)[0];
        // L'image du formulaire n'est pas listée ; l'image intégrée au contenu l'est.
        assert_eq!(
            cadres(&document),
            vec![
                (0, [72, 100, 200, 100]),
                (1, [400, 712, 30, 30]),
                (2, [100, 682, 60, 60]),
            ]
        );
        assert_eq!(images[0].pixels, (4, 2));
        assert_eq!(images[1].pixels, (2, 1));
        assert_eq!(images[2].pixels, (3, 3));
    }

    #[test]
    fn deplace_agrandit_et_supprime_une_image() {
        let mut document = document(CONTENU, 0);
        let zone = |x, y, largeur, hauteur| {
            Some(Zone {
                x,
                y,
                largeur,
                hauteur,
            })
        };
        appliquer(
            &mut document,
            &[
                RetoucheImage {
                    page: 0,
                    rang: 0,
                    supprimee: false,
                    zone: zone(100.0, 200.0, 300.0, 150.0),
                    remplacement: None,
                    ..Default::default()
                },
                RetoucheImage {
                    page: 0,
                    rang: 1,
                    supprimee: true,
                    zone: None,
                    remplacement: None,
                    ..Default::default()
                },
            ],
            |_| unreachable!(),
        )
        .unwrap();
        // L'image intégrée supprimée : les autres gardent leur rang relatif.
        assert_eq!(
            cadres(&document),
            vec![(0, [100, 200, 300, 150]), (1, [100, 682, 60, 60])]
        );
        // Rien d'autre ne change : le formulaire est toujours dessiné.
        let page = *document.get_pages().values().next().unwrap();
        let contenu = String::from_utf8_lossy(
            &contenu_page(&document, document.get_dictionary(page).unwrap()).unwrap(),
        )
        .into_owned();
        assert!(contenu.contains("/Fm0 Do") && !contenu.contains("BI"));
    }

    #[test]
    fn une_image_tournee_le_reste_et_une_page_tournee_se_lit_a_l_ecran() {
        // Une image tournée d'un quart de tour (100 × 50 points une fois tournée).
        let mut tournee = document("q 0 100 -50 0 300 400 cm /Im0 Do Q", 0);
        assert_eq!(cadres(&tournee), vec![(0, [250, 342, 50, 100])]);
        appliquer(
            &mut tournee,
            &[RetoucheImage {
                page: 0,
                rang: 0,
                supprimee: false,
                zone: Some(Zone {
                    x: 50.0,
                    y: 50.0,
                    largeur: 100.0,
                    hauteur: 200.0,
                }),
                remplacement: None,
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(cadres(&tournee), vec![(0, [50, 50, 100, 200])]);
        let page = *tournee.get_pages().values().next().unwrap();
        let operations = Content::decode(
            &contenu_page(&tournee, tournee.get_dictionary(page).unwrap()).unwrap(),
        )
        .unwrap()
        .operations;
        let ctm = dessins(&images_de_la_page(&tournee, page), &operations)[0].ctm;
        assert!(
            ctm.0[0].abs() < 1e-3 && ctm.0[3].abs() < 1e-3,
            "toujours tournée : {:?}",
            ctm.0
        );

        // Une page tournée d'un quart de tour : les places sont celles de la page affichée.
        let mut page_tournee = document("q 200 0 0 100 72 642 cm /Im0 Do Q", 90);
        assert_eq!(cadres(&page_tournee), vec![(0, [642, 72, 100, 200])]);
        appliquer(
            &mut page_tournee,
            &[RetoucheImage {
                page: 0,
                rang: 0,
                supprimee: false,
                zone: Some(Zone {
                    x: 10.0,
                    y: 20.0,
                    largeur: 100.0,
                    hauteur: 200.0,
                }),
                remplacement: None,
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        assert_eq!(cadres(&page_tournee), vec![(0, [10, 20, 100, 200])]);
    }

    #[test]
    fn remplace_une_image_centree_dans_son_cadre_sans_la_deformer() {
        let mut document = document(CONTENU, 0);
        let png = {
            let mut octets = Vec::new();
            image::RgbImage::from_pixel(30, 10, image::Rgb([200, 30, 30]))
                .write_to(
                    &mut std::io::Cursor::new(&mut octets),
                    image::ImageFormat::Png,
                )
                .unwrap();
            octets
        };
        appliquer(
            &mut document,
            &[RetoucheImage {
                page: 0,
                rang: 2,
                supprimee: false,
                zone: None,
                remplacement: Some("logo.png".into()),
                ..Default::default()
            }],
            |chemin| {
                assert_eq!(chemin, "logo.png");
                crate::images::image_decodee(&png, chemin)
            },
        )
        .unwrap();
        // Une image de 30 × 10 dans le carré de 60 points : 60 × 20, centrée en hauteur.
        let images = &images_modifiables(&document)[0];
        let remplacee = images.iter().find(|i| i.rang == 2).unwrap();
        assert_eq!(remplacee.pixels, (30, 10));
        assert_eq!(
            [
                remplacee.x,
                remplacee.y,
                remplacee.largeur,
                remplacee.hauteur
            ]
            .map(|v| v.round() as i64),
            [100, 702, 60, 20]
        );
        // L'image d'origine reste dans les ressources (d'autres pages peuvent l'utiliser) ; la
        // nouvelle a un nom à elle.
        let page = *document.get_pages().values().next().unwrap();
        let ressources = document
            .get_dictionary(page)
            .unwrap()
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap();
        let objets = ressources.get(b"XObject").unwrap().as_dict().unwrap();
        assert!(objets.has(b"Im1") && objets.has(b"AutomatImage0"));
    }

    #[test]
    fn laisse_la_page_si_rien_n_est_a_modifier() {
        let mut document = document(CONTENU, 0);
        let avant = document.get_pages();
        appliquer(
            &mut document,
            &[RetoucheImage {
                page: 0,
                rang: 9,
                supprimee: true,
                zone: None,
                remplacement: None,
                ..Default::default()
            }],
            |_| unreachable!(),
        )
        .unwrap();
        let page = *avant.values().next().unwrap();
        assert!(
            document
                .get_dictionary(page)
                .unwrap()
                .get(b"Contents")
                .unwrap()
                .as_reference()
                .is_ok()
        );
        assert_eq!(cadres(&document).len(), 3);
    }

    #[test]
    fn enregistre_le_pdf_avec_l_image_deplacee_puis_remplacee_par_un_jpeg_tel_quel() {
        use crate::commentaires::Retouches;
        use crate::essais::fichier_temporaire;
        use crate::images::{FormatFeuille, ImageSource, OptionsImages, images_en_pdf};
        let encoder = |format, couleur| {
            let mut octets = Vec::new();
            image::RgbImage::from_pixel(40, 20, image::Rgb(couleur))
                .write_to(&mut std::io::Cursor::new(&mut octets), format)
                .unwrap();
            octets
        };
        let photo = encoder(image::ImageFormat::Png, [20, 90, 160]);
        let pdf = images_en_pdf(
            &[ImageSource {
                nom: "photo.png".into(),
                octets: &photo,
                rotation: 0,
                ppp: None,
            }],
            OptionsImages {
                format: FormatFeuille::A4,
                marge_mm: 20.0,
            },
        )
        .unwrap();
        let chemin = fichier_temporaire("images-edition", "Affiche.pdf", &pdf);
        let jpeg = encoder(image::ImageFormat::Jpeg, [200, 40, 40]);
        let logo = fichier_temporaire("images-edition", "logo.jpg", &jpeg);
        let sortie = chemin.replace("Affiche.pdf", "Affiche - modifié.pdf");
        let enregistrer = |retouche: RetoucheImage| {
            crate::operations::annoter_pdf(
                &chemin,
                &[],
                &sortie,
                false,
                Some(&Retouches {
                    images: vec![retouche],
                    ..Retouches::default()
                }),
            )
            .unwrap();
            crate::pdf::charger(&std::fs::read(&sortie).unwrap(), "x.pdf").unwrap()
        };
        let zone = Some(Zone {
            x: 100.0,
            y: 100.0,
            largeur: 200.0,
            hauteur: 100.0,
        });
        let deplacee = enregistrer(RetoucheImage {
            page: 0,
            rang: 0,
            supprimee: false,
            zone,
            remplacement: None,
            ..Default::default()
        });
        let image = &images_modifiables(&deplacee)[0][0];
        assert_eq!(
            [image.x, image.y, image.largeur, image.hauteur].map(|v| v.round() as i64),
            [100, 100, 200, 100]
        );
        let remplacee = enregistrer(RetoucheImage {
            page: 0,
            rang: 0,
            supprimee: false,
            zone,
            remplacement: Some(logo),
            ..Default::default()
        });
        let image = &images_modifiables(&remplacee)[0][0];
        assert_eq!(image.pixels, (40, 20));
        // Le JPEG est repris tel quel, octet pour octet.
        assert!(
            remplacee
                .objects
                .values()
                .any(|o| o.as_stream().is_ok_and(|flux| flux
                    .dict
                    .get(b"Filter")
                    .and_then(Object::as_name)
                    .ok()
                    == Some(b"DCTDecode")
                    && flux.content == jpeg))
        );
    }
}
