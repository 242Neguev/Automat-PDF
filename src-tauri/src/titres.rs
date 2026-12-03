//! Les titres d'un document (1.5.0) : de quoi proposer des signets à un PDF qui n'en a pas.
//!
//! Une ligne est un titre quand elle est nettement plus grande que le texte courant ; ou un peu plus
//! grande, ou en gras, quand elle est isolée et courte, sans ponctuation de phrase à la fin. Les en-têtes et pieds de page répétés,
//! les numéros de page et les lignes d'un tableau sont laissés de côté. Les niveaux suivent les
//! tailles (la plus grande donne le premier niveau, le gras passe avant le maigre) ; le titre du
//! document, seul de sa taille en première page, reste au premier niveau avec les chapitres.
//!
//! Une page en colonnes se lit colonne par colonne (1.7.0, voir `colonnes`) : un intertitre y est seul
//! sur sa ligne, même à la hauteur d'une ligne de l'autre colonne, et ses voisines sont celles de sa
//! colonne.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde::Serialize;

use crate::colonnes;
use crate::contenu::{self, Caractere, Images};
use crate::erreur::Erreur;
use crate::pdf_en_word::{self, Ligne};

/// Un titre trouvé : son texte, son niveau, sa page et la hauteur où il commence (depuis le haut
/// de la page affichée), un peu au-dessus de lui.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TitreTrouve {
    pub titre: String,
    pub niveau: usize,
    pub page: usize,
    pub y: f64,
}

/// Titres proposés au plus.
const TITRES_MAX: usize = 500;
/// Niveaux au plus : au-delà, ce sont des styles du texte courant plus que des titres.
const NIVEAUX_MAX: usize = 3;
/// Un titre est au moins de cette taille, en tailles du texte courant…
const PLUS_GRAND: f64 = 1.18;
/// … ou de celle-ci s'il est isolé (« Article 1. Objet du bail » en 12 points pour un texte en 11).
const UN_PEU_PLUS_GRAND: f64 = 1.05;
/// Une ligne en gras de la taille du texte courant est un titre si elle est isolée : un blanc
/// d'au moins cette hauteur (en tailles) la sépare de la ligne d'avant.
const BLANC_AVANT: f64 = 1.5;
/// Une voisine du même style, à moins de cette distance (en tailles), fait d'une ligne l'élément
/// d'une liste (les puces d'une diapositive), pas un titre.
const VOISINE: f64 = 2.5;
/// Un style qui fait plus que cette part des lignes du document est celui du texte courant.
const PART_DU_TEXTE: f64 = 0.3;
/// Longueur d'un titre au plus (caractères, mots).
const LONGUEUR_MAX: usize = 150;
const MOTS_MAX: usize = 18;

/// Une ligne de texte, résumée.
#[derive(Debug, Clone)]
struct LigneLue {
    texte: String,
    /// Ligne de base, depuis le haut de la page affichée.
    base: f64,
    taille: f64,
    gras: bool,
    /// Morceaux séparés par de grands blancs : plus d'un, c'est un tableau ou une table des
    /// matières (un titre et son numéro de page).
    segments: usize,
    /// Rang de sa zone dans la page (une colonne, une bande sur toute la largeur), dans l'ordre de
    /// lecture : ses voisines sont dans la même.
    zone: usize,
}

impl LigneLue {
    fn de(ligne: &Ligne, zone: usize) -> Option<LigneLue> {
        let texte = ligne
            .segments
            .iter()
            .map(|segment| segment.texte())
            .collect::<Vec<_>>()
            .join(" ");
        let texte = texte.split_whitespace().collect::<Vec<_>>().join(" ");
        if texte.is_empty() {
            return None;
        }
        let (mut gras, mut total) = (0_usize, 0_usize);
        for segment in &ligne.segments {
            for (morceau, style) in &segment.morceaux {
                let lettres = morceau.chars().filter(|c| !c.is_whitespace()).count();
                total += lettres;
                if style.gras {
                    gras += lettres;
                }
            }
        }
        Some(LigneLue {
            texte,
            base: ligne.base,
            taille: ligne.taille,
            gras: total > 0 && gras * 5 >= total * 4,
            segments: ligne.segments.len(),
            zone,
        })
    }

    /// Le style d'un titre : sa taille au demi-point, et le gras.
    fn style(&self) -> (i64, bool) {
        ((self.taille * 2.0).round() as i64, self.gras)
    }
}

/// Un titre candidat, avant les niveaux.
#[derive(Debug, Clone)]
struct Candidat {
    texte: String,
    page: usize,
    /// Haut de sa première ligne, depuis le haut de la page affichée.
    haut: f64,
    style: (i64, bool),
}

/// Les titres du document, dans l'ordre des pages.
pub fn trouver(octets: Arc<Vec<u8>>, nom: &str) -> Result<Vec<TitreTrouve>, Erreur> {
    let mut pages: Vec<Vec<LigneLue>> = Vec::new();
    // Les tailles du texte, au dixième de point, et leur nombre de caractères.
    let mut tailles: BTreeMap<i64, usize> = BTreeMap::new();
    contenu::relever_une_a_une(octets, nom, None, Images::Aucune, |_, page| {
        let caracteres: Vec<&Caractere> = page
            .caracteres
            .iter()
            .filter(|c| c.sens == 0 && !c.texte.trim().is_empty())
            .collect();
        for caractere in &caracteres {
            *tailles
                .entry((caractere.taille * 10.0).round() as i64)
                .or_default() += 1;
        }
        // Zone par zone : dans une page en colonnes, un intertitre est seul sur sa ligne, et ses
        // voisines sont celles de sa colonne.
        pages.push(
            colonnes::zones(caracteres, page.largeur, page.hauteur)
                .into_iter()
                .enumerate()
                .flat_map(|(rang, zone)| {
                    pdf_en_word::lignes(zone.caracteres)
                        .iter()
                        .filter_map(|ligne| LigneLue::de(ligne, rang))
                        .collect::<Vec<_>>()
                })
                .collect(),
        );
        Ok(())
    })?;
    Ok(titres(&pages, taille_courante(&tailles)))
}

/// La taille du texte courant : la médiane des tailles, pondérée par le nombre de caractères.
fn taille_courante(tailles: &BTreeMap<i64, usize>) -> f64 {
    let total: usize = tailles.values().sum();
    let mut vus = 0;
    for (&taille, &nombre) in tailles {
        vus += nombre;
        if vus * 2 >= total {
            return taille as f64 / 10.0;
        }
    }
    0.0
}

fn titres(pages: &[Vec<LigneLue>], courante: f64) -> Vec<TitreTrouve> {
    if courante <= 0.0 {
        return Vec::new();
    }
    // Les lignes qui reviennent sur bien des pages (en-têtes, pieds de page), chiffres à part.
    let mut repetees: HashMap<String, usize> = HashMap::new();
    for lignes in pages {
        let mut sur_la_page: Vec<String> = lignes.iter().map(|l| sans_chiffres(&l.texte)).collect();
        sur_la_page.sort();
        sur_la_page.dedup();
        for texte in sur_la_page {
            *repetees.entry(texte).or_default() += 1;
        }
    }
    let repetee = |texte: &str| {
        pages.len() >= 3
            && repetees.get(&sans_chiffres(texte)).copied().unwrap_or(0)
                >= 3.max(pages.len().div_ceil(3))
    };
    // Les styles du texte courant : ceux d'une grande part des lignes.
    let mut par_style: HashMap<(i64, bool), usize> = HashMap::new();
    let mut lignes_en_tout = 0;
    for ligne in pages.iter().flatten() {
        *par_style.entry(ligne.style()).or_default() += 1;
        lignes_en_tout += 1;
    }
    let courant = |style: (i64, bool)| {
        par_style.get(&style).copied().unwrap_or(0) as f64 > PART_DU_TEXTE * lignes_en_tout as f64
    };

    let mut candidats: Vec<Candidat> = Vec::new();
    for (page, lignes) in pages.iter().enumerate() {
        let mut rang = 0;
        while rang < lignes.len() {
            let ligne = &lignes[rang];
            let avant = rang
                .checked_sub(1)
                .map(|r| &lignes[r])
                .filter(|avant| avant.zone == ligne.zone);
            let isolee = avant.is_none_or(|avant| {
                ligne.base - avant.base >= BLANC_AVANT * ligne.taille.max(avant.taille)
            });
            let grande = ligne.taille >= PLUS_GRAND * courante;
            let gras_isole = ligne.gras && ligne.taille >= 0.95 * courante && isolee;
            let un_peu_plus_grande = ligne.taille >= UN_PEU_PLUS_GRAND * courante && isolee;
            if !(grande || gras_isole || un_peu_plus_grande)
                || ligne.segments > 1
                || courant(ligne.style())
                || !ressemble_a_un_titre(&ligne.texte, !grande)
                || repetee(&ligne.texte)
            {
                rang += 1;
                continue;
            }
            // Un titre sur deux ou trois lignes : les suivantes du même style, serrées.
            let mut texte = ligne.texte.clone();
            let mut fin = rang;
            while fin + 1 < lignes.len() && fin < rang + 2 {
                let suivante = &lignes[fin + 1];
                let serree = suivante.base - lignes[fin].base
                    <= 1.6 * suivante.taille.max(lignes[fin].taille);
                if suivante.style() != ligne.style()
                    || !serree
                    || suivante.segments > 1
                    || suivante.zone != ligne.zone
                {
                    break;
                }
                texte.push(' ');
                texte.push_str(&suivante.texte);
                fin += 1;
            }
            let meme_style_proche = |autre: Option<&LigneLue>, ecart: f64| {
                autre.is_some_and(|autre| {
                    autre.zone == ligne.zone
                        && autre.style() == ligne.style()
                        && ecart.abs() <= VOISINE * ligne.taille
                })
            };
            let dans_une_liste =
                meme_style_proche(avant, avant.map_or(0.0, |avant| ligne.base - avant.base))
                    || meme_style_proche(
                        lignes.get(fin + 1),
                        lignes
                            .get(fin + 1)
                            .map_or(0.0, |apres| apres.base - lignes[fin].base),
                    );
            if !dans_une_liste && texte.chars().count() <= LONGUEUR_MAX * 2 {
                candidats.push(Candidat {
                    texte,
                    page,
                    haut: (ligne.base - 1.2 * ligne.taille).max(0.0),
                    style: ligne.style(),
                });
            }
            rang = fin + 1;
        }
    }
    niveaux(candidats)
}

/// Les niveaux, d'après les styles : le plus grand d'abord, le gras avant le maigre. Le titre du
/// document (seul de son style, le plus grand, en première page) est au premier niveau, comme les
/// chapitres ; deux tailles presque égales font un même niveau, comme un style qui ne sert qu'une
/// fois et le suivant, à peine plus petit (un titre de diapositive plus grand que les autres) ; un
/// style au-delà du troisième niveau n'est pas un titre.
fn niveaux(candidats: Vec<Candidat>) -> Vec<TitreTrouve> {
    let mut nombres: HashMap<(i64, bool), usize> = HashMap::new();
    for candidat in &candidats {
        *nombres.entry(candidat.style).or_default() += 1;
    }
    let mut styles: Vec<(i64, bool)> = nombres.keys().copied().collect();
    styles.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    let titre_du_document = styles.first().copied().filter(|&style| {
        nombres[&style] == 1
            && styles.len() > 1
            && candidats.iter().any(|c| c.style == style && c.page == 0)
    });
    let mut rangs: HashMap<(i64, bool), usize> = HashMap::new();
    let mut precedent: Option<(i64, bool)> = None;
    let mut rang = 0;
    for &style in styles
        .iter()
        .filter(|&&style| Some(style) != titre_du_document)
    {
        if let Some(avant) = precedent {
            let rapport = avant.0 as f64 / style.0.max(1) as f64;
            if !(rapport < 1.12 || (nombres[&avant] == 1 && rapport <= 1.3)) {
                rang += 1;
            }
        }
        rangs.insert(style, rang);
        precedent = Some(style);
    }
    let mut titres: Vec<TitreTrouve> = Vec::new();
    for candidat in candidats {
        let niveau = if Some(candidat.style) == titre_du_document {
            0
        } else {
            rangs[&candidat.style]
        };
        if niveau >= NIVEAUX_MAX {
            continue;
        }
        // Le premier au premier niveau ; chacun au plus un niveau sous le précédent.
        let plus_profond = titres.last().map_or(0, |avant| avant.niveau + 1);
        titres.push(TitreTrouve {
            titre: candidat.texte,
            niveau: niveau.min(plus_profond),
            page: candidat.page,
            y: (candidat.haut * 10.0).round() / 10.0,
        });
        if titres.len() >= TITRES_MAX {
            break;
        }
    }
    titres
}

/// Un titre : quelques mots, au moins une lettre, qui ne commence pas en minuscule et ne finit
/// pas comme une phrase ; ni un numéro de page. `strict` : en gras de la taille du texte courant,
/// il ne finit pas non plus par un point.
fn ressemble_a_un_titre(texte: &str, strict: bool) -> bool {
    let caracteres = texte.chars().count();
    let mots = texte.split_whitespace().count();
    let premiere = texte.chars().find(|c| c.is_alphanumeric());
    !(!(2..=LONGUEUR_MAX).contains(&caracteres)
        || mots > MOTS_MAX
        || !texte.chars().any(char::is_alphabetic)
        || premiere.is_some_and(char::is_lowercase)
        || texte.ends_with([',', ';'])
        || (strict && (texte.ends_with('.') || mots > 12))
        || numero_de_page(texte))
}

/// « 3 », « Page 3 », « 3 / 10 », « Page 3 sur 10 », « - 3 - ».
fn numero_de_page(texte: &str) -> bool {
    let minuscules = texte.to_lowercase();
    let mots: Vec<&str> = minuscules
        .split(|c: char| c.is_whitespace() || c == '/' || c == '-')
        .filter(|mot| !mot.is_empty())
        .collect();
    !mots.is_empty()
        && mots.iter().all(|mot| {
            mot.chars().all(|c| c.is_ascii_digit()) || matches!(*mot, "page" | "sur" | "of" | "p.")
        })
        && mots
            .iter()
            .any(|mot| mot.chars().all(|c| c.is_ascii_digit()))
}

/// Le texte sans ses chiffres (« Page 3 sur 10 » comme « Page 4 sur 10 »).
fn sans_chiffres(texte: &str) -> String {
    texte
        .chars()
        .map(|c| if c.is_ascii_digit() { '#' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Document, Object, ObjectId, Stream, dictionary};

    /// Une ligne d'une page d'essai : taille, gras, hauteur de la ligne de base depuis le bas de
    /// la page (A4), texte (en WinAnsi : « \351 » pour « é »).
    type LigneEssai<'a> = (f64, bool, f64, &'a str);

    /// Un PDF A4 d'essai, une page par liste de lignes, en Helvetica et Helvetica gras.
    fn pdf(pages: &[Vec<LigneEssai>]) -> Vec<u8> {
        let mut document = Document::with_version("1.7");
        let arbre = document.new_object_id();
        let police = |document: &mut Document, nom: &str| {
            document.add_object(dictionary! {
                "Type" => "Font", "Subtype" => "Type1", "BaseFont" => nom, "Encoding" => "WinAnsiEncoding",
            })
        };
        let maigre = police(&mut document, "Helvetica");
        let gras = police(&mut document, "Helvetica-Bold");
        let mut enfants: Vec<Object> = Vec::new();
        for lignes in pages {
            let mut contenu = String::new();
            for (taille, en_gras, y, texte) in lignes {
                contenu.push_str(&format!(
                    "BT /{} {taille} Tf 72 {y} Td ({texte}) Tj ET\n",
                    if *en_gras { "F2" } else { "F1" }
                ));
            }
            let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
            let page: ObjectId = document.add_object(dictionary! {
                "Type" => "Page", "Parent" => arbre, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => maigre, "F2" => gras } },
                "Contents" => flux,
            });
            enfants.push(page.into());
        }
        let nombre = enfants.len() as i64;
        document.objects.insert(
            arbre,
            Object::Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => enfants, "Count" => nombre },
            ),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// Des lignes de texte courant, en 11 points, à partir de `y`, vers le bas.
    fn paragraphe(y: f64, nombre: usize) -> Vec<LigneEssai<'static>> {
        (0..nombre)
            .map(|i| {
                (
                    11.0,
                    false,
                    y - 14.0 * i as f64,
                    "Le texte courant du rapport, sur une ligne pleine de mots.",
                )
            })
            .collect()
    }

    fn resume(titres: &[TitreTrouve]) -> Vec<(&str, usize, usize)> {
        titres
            .iter()
            .map(|t| (t.titre.as_str(), t.niveau, t.page))
            .collect()
    }

    fn rapport() -> Vec<Vec<LigneEssai<'static>>> {
        let mut premiere = vec![
            (24.0, true, 780.0, "Rapport annuel 2026"),
            (16.0, true, 720.0, "1. Introduction"),
        ];
        premiere.extend(paragraphe(696.0, 6));
        premiere.push((13.0, true, 590.0, "1.1 Contexte"));
        premiere.extend(paragraphe(566.0, 8));
        premiere.push((9.0, false, 40.0, "Page 1 sur 3"));
        let mut deuxieme = vec![(16.0, true, 780.0, "2. R\\351sultats")];
        deuxieme.extend(paragraphe(756.0, 5));
        deuxieme.push((13.0, true, 670.0, "2.1 Chiffres cl\\351s de"));
        deuxieme.push((13.0, true, 654.0, "l'exercice"));
        deuxieme.extend(paragraphe(630.0, 4));
        // En gras, mais une phrase : pas un titre.
        deuxieme.push((
            11.0,
            true,
            560.0,
            "Une phrase en gras qui finit par un point.",
        ));
        deuxieme.extend(paragraphe(536.0, 3));
        deuxieme.push((9.0, false, 40.0, "Page 2 sur 3"));
        let mut troisieme = vec![(16.0, true, 780.0, "3. Conclusion")];
        troisieme.extend(paragraphe(756.0, 6));
        troisieme.extend(paragraphe(650.0, 4));
        troisieme.push((9.0, false, 40.0, "Page 3 sur 3"));
        vec![premiere, deuxieme, troisieme]
    }

    #[test]
    fn trouve_les_titres_et_leurs_niveaux() {
        let titres = trouver(Arc::new(pdf(&rapport())), "rapport.pdf").unwrap();
        assert_eq!(
            resume(&titres),
            vec![
                ("Rapport annuel 2026", 0, 0),
                ("1. Introduction", 0, 0),
                ("1.1 Contexte", 1, 0),
                ("2. Résultats", 0, 1),
                ("2.1 Chiffres clés de l'exercice", 1, 1),
                ("3. Conclusion", 0, 2),
            ]
        );
        // « 1. Introduction » : ligne de base à 122 pt du haut, 16 pt : le signet mène un peu
        // au-dessus.
        let introduction = &titres[1];
        assert!(
            (introduction.y - (122.0 - 1.2 * 16.0)).abs() < 2.0,
            "{introduction:?}"
        );
    }

    fn ligne(texte: &str, base: f64, taille: f64, gras: bool) -> LigneLue {
        LigneLue {
            texte: texte.into(),
            base,
            taille,
            gras,
            segments: 1,
            zone: 0,
        }
    }

    /// Une ligne en gras de la taille du texte courant : un titre si elle est isolée et ne finit pas
    /// comme une phrase. (Le gras se lit dans les polices incorporées, comme celles des PDF exportés
    /// d'un traitement de texte ; pas dans Helvetica-Bold non incorporée mêlée à Helvetica.)
    #[test]
    fn une_ligne_en_gras_isolee_est_un_titre() {
        let courant = "Du texte courant, sur une ligne pleine de mots.";
        let mut page = vec![ligne("Chapitre premier", 60.0, 16.0, true)];
        page.extend((0..10).map(|i| ligne(courant, 90.0 + 14.0 * i as f64, 11.0, false)));
        page.push(ligne("Perspectives", 260.0, 11.0, true));
        page.push(ligne(
            "Une phrase en gras qui finit par un point.",
            300.0,
            11.0,
            true,
        ));
        page.extend((0..5).map(|i| ligne(courant, 320.0 + 14.0 * i as f64, 11.0, false)));
        // Collée au paragraphe : pas isolée.
        page.push(ligne("Note importante", 390.0, 11.0, true));
        page.push(ligne("Chapitre second", 440.0, 16.0, true));
        page.extend((0..5).map(|i| ligne(courant, 470.0 + 14.0 * i as f64, 11.0, false)));
        let trouves = titres(&[page], 11.0);
        assert_eq!(
            resume(&trouves),
            vec![
                ("Chapitre premier", 0, 0),
                ("Perspectives", 1, 0),
                ("Chapitre second", 0, 0)
            ]
        );
    }

    /// Un contrat : le titre en 20 points, ses articles en 12 points, isolés, le texte en 11.
    #[test]
    fn une_ligne_un_peu_plus_grande_et_isolee_est_un_titre() {
        let courant = "Le bailleur donne en location au locataire un local de 120 m² situé au";
        let mut page = vec![ligne("CONTRAT DE LOCATION", 72.0, 20.0, false)];
        page.extend((0..4).map(|i| ligne(courant, 120.0 + 17.0 * i as f64, 11.0, false)));
        page.push(ligne("Article 1. Objet du bail", 220.0, 12.0, false));
        page.extend((0..3).map(|i| ligne(courant, 240.0 + 15.0 * i as f64, 11.0, false)));
        page.push(ligne(
            "Article 2. Destination des lieux",
            320.0,
            12.0,
            false,
        ));
        page.extend((0..3).map(|i| ligne(courant, 340.0 + 15.0 * i as f64, 11.0, false)));
        // En 12 points, mais dans le paragraphe : pas un titre.
        page.push(ligne("Un mot plus grand", 385.0, 12.0, false));
        let trouves = titres(&[page], 11.0);
        assert_eq!(
            resume(&trouves),
            vec![
                ("CONTRAT DE LOCATION", 0, 0),
                ("Article 1. Objet du bail", 0, 0),
                ("Article 2. Destination des lieux", 0, 0)
            ]
        );
    }

    /// Un diaporama : un titre de diapositive plus grand que les autres reste à leur niveau.
    #[test]
    fn un_style_qui_ne_sert_qu_une_fois_rejoint_le_suivant() {
        let page = |titre: &str, taille: f64| {
            let mut lignes = vec![ligne(titre, 60.0, taille, true)];
            lignes.extend((0..4).map(|i| {
                ligne(
                    "Une puce de la diapositive, assez longue.",
                    150.0 + 30.0 * i as f64,
                    18.0,
                    false,
                )
            }));
            lignes
        };
        let mut premiere = vec![
            ligne("Bilan commercial 2026", 237.0, 54.0, true),
            ligne("Direction des ventes", 292.0, 24.0, false),
        ];
        premiere.extend((0..4).map(|i| {
            ligne(
                "Une puce de la diapositive, assez longue.",
                350.0 + 30.0 * i as f64,
                18.0,
                false,
            )
        }));
        // Des puces plus grandes que le texte courant, l'une sous l'autre : une liste, pas des titres.
        let mut faits = page("Faits marquants", 33.0);
        for (i, puce) in [
            "Les ventes progressent de 12 % sur l'année",
            "Trois nouveaux clients",
            "Délais de livraison ramenés à 48 heures",
        ]
        .iter()
        .enumerate()
        {
            faits.push(ligne(puce, 300.0 + 44.0 * i as f64, 22.5, false));
        }
        let pages = vec![
            premiere,
            faits,
            page("Une équipe engagée", 40.5),
            page("Perspectives", 33.0),
        ];
        let trouves = titres(&pages, 18.0);
        assert_eq!(
            resume(&trouves),
            vec![
                ("Bilan commercial 2026", 0, 0),
                ("Direction des ventes", 1, 0),
                ("Faits marquants", 0, 1),
                ("Une équipe engagée", 0, 2),
                ("Perspectives", 0, 3),
            ]
        );
    }

    #[test]
    fn un_document_sans_titres_n_en_propose_pas() {
        let pages = vec![paragraphe(780.0, 20), paragraphe(780.0, 20)];
        assert!(
            trouver(Arc::new(pdf(&pages)), "texte.pdf")
                .unwrap()
                .is_empty()
        );
        assert!(
            trouver(Arc::new(pdf(&[vec![]])), "vide.pdf")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn laisse_les_numeros_de_page_et_les_phrases() {
        for oui in [
            "Introduction",
            "1. Introduction",
            "Article 3 : durée du bail",
            "ANNEXE A",
        ] {
            assert!(ressemble_a_un_titre(oui, true), "{oui}");
        }
        for non in [
            "12",
            "Page 3 sur 10",
            "- 4 -",
            "3 / 10",
            "suite du texte",
            "Fin de la phrase,",
            "x",
        ] {
            assert!(!ressemble_a_un_titre(non, false), "{non}");
        }
        assert!(!ressemble_a_un_titre(
            "Une phrase qui finit par un point.",
            true
        ));
        assert!(ressemble_a_un_titre(
            "Une phrase qui finit par un point.",
            false
        ));
    }

    #[test]
    fn la_taille_courante_est_la_mediane_ponderee() {
        let tailles: BTreeMap<i64, usize> =
            [(110, 900), (160, 50), (240, 10)].into_iter().collect();
        assert_eq!(taille_courante(&tailles), 11.0);
        assert_eq!(taille_courante(&BTreeMap::new()), 0.0);
    }

    /// Les titres trouvés dans chaque PDF d'un dossier, pour comparer deux versions du code :
    /// `AUTOMAT_TITRES_CORPUS=<dossier> cargo test --lib titres::tests::corpus -- --ignored
    /// --nocapture`.
    #[test]
    #[ignore]
    fn corpus() {
        let dossier = std::env::var("AUTOMAT_TITRES_CORPUS").expect("AUTOMAT_TITRES_CORPUS");
        let mut chemins: Vec<std::path::PathBuf> = std::fs::read_dir(&dossier)
            .unwrap()
            .filter_map(|entree| entree.ok().map(|entree| entree.path()))
            .filter(|chemin| {
                chemin
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        chemins.sort();
        for chemin in chemins {
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            match trouver(Arc::new(std::fs::read(&chemin).unwrap()), &nom) {
                Ok(titres) => {
                    println!("{nom} : {} titre(s)", titres.len());
                    for titre in titres {
                        println!(
                            "    niveau {} · page {} · {} · « {} »",
                            titre.niveau,
                            titre.page + 1,
                            titre.y,
                            titre.titre
                        );
                    }
                }
                Err(erreur) => println!("{nom} : {erreur:?}"),
            }
        }
    }
}
