//! L'ordre de lecture d'une page en colonnes (1.7.0).
//!
//! Une page en deux colonnes, ou plus, se lit colonne par colonne : la première de haut en bas,
//! puis la suivante. Ce qui passe par-dessus la gouttière (un titre sur toute la largeur, une
//! introduction, un pied de page centré) se lit à sa place, entre les bandes de colonnes.
//!
//! Une gouttière est un creux vertical du texte : sur toute sa largeur, moins de lignes y ont des
//! caractères qu'à sa gauche et qu'à sa droite (seules celles qui la traversent : un titre, un pied
//! de page). Elle sépare deux colonnes de texte, et pas celles d'un tableau ni les champs d'un
//! formulaire, quand chaque côté a au moins quatre lignes, qu'il est plus large que dix fois la
//! taille du texte, et que la plupart de ses lignes sont du texte courant : d'un seul tenant, d'au
//! moins trois mots, pleines (au moins les trois quarts de la largeur du côté). Un côté peut être
//! lui-même fait de colonnes (trois colonnes) ; chaque colonne est à son tour examinée.
//!
//! Les zones couvrent toute la page, sans se chevaucher : ce qui n'est pas du texte (une image)
//! se range dans la zone qui contient son centre.

use crate::contenu::Caractere;

/// Lignes d'une colonne au moins.
const LIGNES_MIN: usize = 4;
/// Largeur d'une gouttière au moins, en tailles du texte (une espace entre deux mots en fait
/// environ 0,3).
const GOUTTIERE_MIN: f64 = 0.8;
/// Largeur d'une colonne de texte au moins, en tailles du texte.
const COLONNE_MIN: f64 = 10.0;
/// Une ligne pleine occupe au moins cette part de la largeur de sa colonne.
const PLEINE: f64 = 0.75;
/// Mots d'une ligne de texte courant au moins.
const MOTS_MIN: usize = 3;
/// Un blanc entre deux caractères sépare deux mots au-delà de cette part de la taille.
const ESPACE: f64 = 0.15;
/// Pour relever le texte d'une rangée, ses mots sont réunis par-dessus les blancs plus étroits
/// que cette part de la taille (les espaces, pas les gouttières).
const MOTS_REUNIS: f64 = 0.6;
/// Découpes imbriquées au plus (des colonnes dans des colonnes).
const PROFONDEUR_MAX: usize = 4;
/// Gouttières essayées au plus, à chaque découpe.
const CANDIDATES_MAX: usize = 8;
/// Pas du relevé, en points.
const PAS: f64 = 0.5;

/// Une partie de la page à lire d'un seul tenant, dans l'ordre de lecture : une bande sur toute la
/// largeur, ou une colonne.
#[derive(Debug)]
pub(crate) struct Zone<'c> {
    pub(crate) caracteres: Vec<&'c Caractere>,
    /// Gauche, haut, droite, bas (points, depuis le coin haut gauche de la page affichée).
    pub(crate) boite: [f64; 4],
}

/// Distance d'un point à une boîte (gauche, haut, droite, bas) : nulle s'il y est.
pub(crate) fn distance(boite: [f64; 4], x: f64, y: f64) -> f64 {
    let dx = (boite[0] - x).max(x - boite[2]).max(0.0);
    let dy = (boite[1] - y).max(y - boite[3]).max(0.0);
    dx.hypot(dy)
}

/// Les caractères d'une même ligne de base, de gauche à droite.
#[derive(Debug, Clone)]
struct Rangee<'c> {
    caracteres: Vec<&'c Caractere>,
    base: f64,
    taille: f64,
}

impl<'c> Rangee<'c> {
    fn nouvelle(mut caracteres: Vec<&'c Caractere>) -> Option<Self> {
        if caracteres.is_empty() {
            return None;
        }
        caracteres.sort_by(|a, b| a.debut.total_cmp(&b.debut));
        let base = caracteres.iter().map(|c| c.ligne).sum::<f64>() / caracteres.len() as f64;
        let taille = caracteres.iter().map(|c| c.taille).fold(0.0, f64::max);
        Some(Rangee {
            caracteres,
            base,
            taille,
        })
    }

    fn haut(&self) -> f64 {
        self.base - self.taille
    }

    fn bas(&self) -> f64 {
        self.base + 0.3 * self.taille
    }

    fn debut(&self) -> f64 {
        self.caracteres
            .iter()
            .map(|c| c.debut)
            .fold(f64::INFINITY, f64::min)
    }

    fn fin(&self) -> f64 {
        self.caracteres
            .iter()
            .map(|c| c.fin)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    /// Ses morceaux d'un seul tenant : ses caractères réunis quand moins de `blanc` les sépare.
    fn morceaux(&self, blanc: f64) -> Vec<(f64, f64)> {
        let mut morceaux: Vec<(f64, f64)> = Vec::new();
        for caractere in &self.caracteres {
            match morceaux.last_mut() {
                Some((_, fin)) if caractere.debut - *fin < blanc => {
                    *fin = fin.max(caractere.fin);
                }
                _ => morceaux.push((caractere.debut, caractere.fin)),
            }
        }
        morceaux
    }

    /// Ses mots : ses morceaux séparés au moins d'une espace.
    fn mots(&self) -> usize {
        self.morceaux(ESPACE * self.taille).len()
    }

    /// Traverse-t-elle la gouttière `(debut, fin)` ?
    fn traverse(&self, (debut, fin): (f64, f64)) -> bool {
        self.caracteres
            .iter()
            .any(|c| c.debut < fin - 0.25 && c.fin > debut + 0.25)
    }

    /// Ses caractères d'un côté de `milieu` (leur centre).
    fn cote(&self, milieu: f64, gauche: bool) -> Option<Rangee<'c>> {
        Rangee::nouvelle(
            self.caracteres
                .iter()
                .copied()
                .filter(|c| ((c.debut + c.fin) / 2.0 < milieu) == gauche)
                .collect(),
        )
    }
}

/// Les rangées de la page, de haut en bas : les caractères de même ligne de base (comme les lignes
/// de `pdf_en_word`).
fn rangees(mut caracteres: Vec<&Caractere>) -> Vec<Rangee<'_>> {
    caracteres.sort_by(|a, b| a.ligne.total_cmp(&b.ligne));
    let mut groupes: Vec<Vec<&Caractere>> = Vec::new();
    for caractere in caracteres {
        match groupes.last_mut() {
            Some(groupe)
                if (caractere.ligne - groupe[0].ligne).abs()
                    <= 0.4 * groupe[0].taille.min(caractere.taille) =>
            {
                groupe.push(caractere);
            }
            _ => groupes.push(vec![caractere]),
        }
    }
    groupes.into_iter().filter_map(Rangee::nouvelle).collect()
}

/// La taille du texte : la médiane de celles des rangées.
fn taille_du_texte(rangees: &[Rangee<'_>]) -> f64 {
    let mut tailles: Vec<f64> = rangees.iter().map(|r| r.taille).collect();
    tailles.sort_by(f64::total_cmp);
    tailles.get(tailles.len() / 2).copied().unwrap_or(0.0)
}

/// Les gouttières possibles : les creux du nombre de rangées qui ont du texte à chaque abscisse
/// (leurs mots réunis), entourés de plus de texte des deux côtés, les plus creux d'abord ; chacun
/// affiné (voir `affiner`) et assez large.
fn gouttieres(rangees: &[Rangee<'_>], taille: f64) -> Vec<(f64, f64)> {
    let gauche = rangees
        .iter()
        .map(Rangee::debut)
        .fold(f64::INFINITY, f64::min);
    let droite = rangees
        .iter()
        .map(Rangee::fin)
        .fold(f64::NEG_INFINITY, f64::max);
    if !(gauche.is_finite() && droite > gauche) {
        return Vec::new();
    }
    let premier = (gauche / PAS).floor() as i64;
    let pas = ((droite / PAS).ceil() as i64 - premier).max(0) as usize;
    let mut occupation = vec![0usize; pas];
    for rangee in rangees {
        for (debut, fin) in rangee.morceaux(MOTS_REUNIS * rangee.taille) {
            let de = ((debut / PAS).floor() as i64 - premier).max(0) as usize;
            let a = (((fin / PAS).ceil() as i64 - premier).max(0) as usize).min(pas);
            for case in &mut occupation[de.min(a)..a] {
                *case += 1;
            }
        }
    }
    // Les paliers plus bas que leurs deux voisins.
    let mut creux: Vec<(usize, f64, f64)> = Vec::new();
    let mut rang = 0;
    while rang < pas {
        let valeur = occupation[rang];
        let mut fin = rang;
        while fin + 1 < pas && occupation[fin + 1] == valeur {
            fin += 1;
        }
        if rang > 0
            && fin + 1 < pas
            && occupation[rang - 1] > valeur
            && occupation[fin + 1] > valeur
        {
            creux.push((
                valeur,
                (premier + rang as i64) as f64 * PAS,
                (premier + fin as i64 + 1) as f64 * PAS,
            ));
        }
        rang = fin + 1;
    }
    creux.sort_by(|a, b| a.0.cmp(&b.0).then((b.2 - b.1).total_cmp(&(a.2 - a.1))));
    let mut retenues: Vec<(f64, f64)> = Vec::new();
    for (_, debut, fin) in creux {
        if retenues.len() >= CANDIDATES_MAX {
            break;
        }
        if let Some((debut, fin)) = affiner(rangees, (debut, fin))
            && fin - debut >= GOUTTIERE_MIN * taille
            && !retenues.iter().any(|&(d, f)| debut < f && fin > d)
        {
            retenues.push((debut, fin));
        }
    }
    retenues
}

/// La gouttière autour d'un creux : de la fin du texte à sa gauche au début du texte à sa droite,
/// d'après les rangées qui ne le traversent pas, et leurs seuls morceaux longs (au moins la moitié
/// de la largeur de leur côté) : un pied de page centré, plus court que la gouttière, ne la réduit
/// pas. `None` s'il n'y a pas de texte des deux côtés.
fn affiner(rangees: &[Rangee<'_>], creux: (f64, f64)) -> Option<(f64, f64)> {
    let milieu = (creux.0 + creux.1) / 2.0;
    let parties = |gauche: bool| -> Vec<(f64, f64)> {
        rangees
            .iter()
            .filter(|r| !r.traverse(creux))
            .filter_map(|r| r.cote(milieu, gauche))
            .map(|cote| (cote.debut(), cote.fin()))
            .collect()
    };
    let longues = |parties: Vec<(f64, f64)>| -> Vec<(f64, f64)> {
        let debut = parties.iter().map(|p| p.0).fold(f64::INFINITY, f64::min);
        let fin = parties
            .iter()
            .map(|p| p.1)
            .fold(f64::NEG_INFINITY, f64::max);
        parties
            .into_iter()
            .filter(|p| p.1 - p.0 >= 0.5 * (fin - debut))
            .collect()
    };
    let gauche = longues(parties(true))
        .iter()
        .map(|p| p.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let droite = longues(parties(false))
        .iter()
        .map(|p| p.0)
        .fold(f64::INFINITY, f64::min);
    (gauche.is_finite() && droite.is_finite() && droite > gauche).then_some((gauche, droite))
}

/// Les lignes d'un côté sont-elles une colonne de texte courant ?
fn colonne_de_texte(cote: &[Rangee<'_>], taille: f64) -> bool {
    if cote.len() < LIGNES_MIN {
        return false;
    }
    let gauche = cote.iter().map(Rangee::debut).fold(f64::INFINITY, f64::min);
    let droite = cote
        .iter()
        .map(Rangee::fin)
        .fold(f64::NEG_INFINITY, f64::max);
    let largeur = droite - gauche;
    if largeur < COLONNE_MIN * taille {
        return false;
    }
    let pleines = cote
        .iter()
        .filter(|r| {
            r.fin() - r.debut() >= PLEINE * largeur
                && r.morceaux(GOUTTIERE_MIN * taille).len() == 1
                && r.mots() >= MOTS_MIN
        })
        .count();
    pleines >= 2 && 2 * pleines >= cote.len()
}

/// Un côté est-il fait de colonnes de texte : une seule, ou plusieurs, de part et d'autre d'une
/// autre gouttière que ses lignes ne traversent pas ?
fn colonnes_de_texte(cote: &[Rangee<'_>], taille: f64, profondeur: usize) -> bool {
    if colonne_de_texte(cote, taille) {
        return true;
    }
    if profondeur == 0 || cote.len() < LIGNES_MIN {
        return false;
    }
    gouttieres(cote, taille).into_iter().any(|gouttiere| {
        if cote.iter().any(|r| r.traverse(gouttiere)) {
            return false;
        }
        let milieu = (gouttiere.0 + gouttiere.1) / 2.0;
        let gauche: Vec<Rangee<'_>> = cote.iter().filter_map(|r| r.cote(milieu, true)).collect();
        let droite: Vec<Rangee<'_>> = cote.iter().filter_map(|r| r.cote(milieu, false)).collect();
        colonnes_de_texte(&gauche, taille, profondeur - 1)
            && colonnes_de_texte(&droite, taille, profondeur - 1)
    })
}

/// Une rangée termine-t-elle le paragraphe de la précédente ? Même taille, juste en dessous, même
/// bord gauche.
fn termine(avant: &Rangee<'_>, rangee: &Rangee<'_>) -> bool {
    let taille = avant.taille.max(rangee.taille);
    (avant.taille - rangee.taille).abs() <= 0.5
        && rangee.base > avant.base
        && rangee.base - avant.base <= 1.75 * taille
        && (rangee.debut() - avant.debut()).abs() <= taille
}

/// Une suite de rangées : sur toute la largeur, ou en deux colonnes de part et d'autre d'une
/// gouttière.
enum Partie<'c> {
    Pleine(Vec<Rangee<'c>>),
    Colonnes(Vec<Rangee<'c>>, Vec<Rangee<'c>>),
}

impl Partie<'_> {
    fn haut_bas(&self) -> (f64, f64) {
        let (une, autre): (&[Rangee<'_>], &[Rangee<'_>]) = match self {
            Partie::Pleine(rangees) => (rangees, &[]),
            Partie::Colonnes(gauche, droite) => (gauche, droite),
        };
        let toutes = || une.iter().chain(autre.iter());
        (
            toutes().map(Rangee::haut).fold(f64::INFINITY, f64::min),
            toutes().map(Rangee::bas).fold(f64::NEG_INFINITY, f64::max),
        )
    }
}

/// Les rangées partagées par la gouttière : celles qui la traversent restent sur toute la
/// largeur ; les suites de celles qui ne la traversent pas font deux colonnes, si ce sont des
/// colonnes de texte. `None` si aucune suite n'en fait.
fn partager<'c>(
    rangees: &[Rangee<'c>],
    gouttiere: (f64, f64),
    taille: f64,
) -> Option<Vec<Partie<'c>>> {
    let milieu = (gouttiere.0 + gouttiere.1) / 2.0;
    let mut parties: Vec<Partie<'c>> = Vec::new();
    let mut en_colonnes = false;
    let mut rang = 0;
    while rang < rangees.len() {
        let traversee = rangees[rang].traverse(gouttiere);
        let mut suivant = rang;
        while suivant < rangees.len() && rangees[suivant].traverse(gouttiere) == traversee {
            suivant += 1;
        }
        let mut suite = &rangees[rang..suivant];
        // La dernière ligne, courte, d'un paragraphe sur toute la largeur ne traverse pas la
        // gouttière : elle reste avec lui plutôt que d'ouvrir la colonne de gauche.
        if !traversee
            && let Some(Partie::Pleine(avant)) = parties.last_mut()
            && let (Some(derniere), Some(premiere)) = (avant.last(), suite.first())
            && termine(derniere, premiere)
        {
            avant.push(premiere.clone());
            suite = &suite[1..];
            if suite.is_empty() {
                rang = suivant;
                continue;
            }
        }
        let mut partie = Partie::Pleine(suite.to_vec());
        if !traversee {
            let gauche: Vec<Rangee<'c>> =
                suite.iter().filter_map(|r| r.cote(milieu, true)).collect();
            let droite: Vec<Rangee<'c>> =
                suite.iter().filter_map(|r| r.cote(milieu, false)).collect();
            if colonnes_de_texte(&gauche, taille, 2) && colonnes_de_texte(&droite, taille, 2) {
                partie = Partie::Colonnes(gauche, droite);
                en_colonnes = true;
            }
        }
        // Deux suites sur toute la largeur qui se suivent n'en font qu'une.
        match (parties.last_mut(), partie) {
            (Some(Partie::Pleine(avant)), Partie::Pleine(suite)) => avant.extend(suite),
            (_, partie) => parties.push(partie),
        }
        rang = suivant;
    }
    en_colonnes.then_some(parties)
}

/// Découpe `rangees` (dans `region`, une partie de la page) en zones, ajoutées à `sortie` dans
/// l'ordre de lecture.
fn decouper<'c>(
    rangees: Vec<Rangee<'c>>,
    region: [f64; 4],
    profondeur: usize,
    sortie: &mut Vec<Zone<'c>>,
) {
    if rangees.is_empty() {
        return;
    }
    let taille = taille_du_texte(&rangees);
    if profondeur < PROFONDEUR_MAX && taille > 0.0 {
        for gouttiere in gouttieres(&rangees, taille) {
            let Some(parties) = partager(&rangees, gouttiere, taille) else {
                continue;
            };
            let milieu = (gouttiere.0 + gouttiere.1) / 2.0;
            // Les parties se partagent la hauteur de la région, à mi-chemin l'une de l'autre.
            let bords: Vec<(f64, f64)> = parties.iter().map(Partie::haut_bas).collect();
            for (rang, partie) in parties.into_iter().enumerate() {
                let haut = if rang == 0 {
                    region[1]
                } else {
                    (bords[rang - 1].1 + bords[rang].0) / 2.0
                };
                let bas = if rang + 1 == bords.len() {
                    region[3]
                } else {
                    (bords[rang].1 + bords[rang + 1].0) / 2.0
                };
                match partie {
                    Partie::Pleine(rangees) => decouper(
                        rangees,
                        [region[0], haut, region[2], bas],
                        profondeur + 1,
                        sortie,
                    ),
                    Partie::Colonnes(gauche, droite) => {
                        decouper(
                            gauche,
                            [region[0], haut, milieu, bas],
                            profondeur + 1,
                            sortie,
                        );
                        decouper(
                            droite,
                            [milieu, haut, region[2], bas],
                            profondeur + 1,
                            sortie,
                        );
                    }
                }
            }
            return;
        }
    }
    sortie.push(Zone {
        caracteres: rangees.into_iter().flat_map(|r| r.caracteres).collect(),
        boite: region,
    });
}

/// Les zones d'une page de `largeur` × `hauteur`, dans l'ordre de lecture : une seule, toute la
/// page, quand elle n'a pas de colonnes. Les caractères sont ceux du texte horizontal.
pub(crate) fn zones(caracteres: Vec<&Caractere>, largeur: f64, hauteur: f64) -> Vec<Zone<'_>> {
    let mut sortie = Vec::new();
    decouper(
        rangees(caracteres),
        [0.0, 0.0, largeur, hauteur],
        0,
        &mut sortie,
    );
    sortie
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::contenu::Police;

    /// Les caractères d'un texte écrit à partir de `x` sur la ligne `base`, chacun large d'une
    /// demi-taille ; les espaces ne sont pas des caractères (comme dans le texte relevé).
    fn ecrire(texte: &str, x: f64, base: f64, taille: f64) -> Vec<Caractere> {
        let police = Arc::new(Police {
            famille: "Helvetica".into(),
            gras: false,
            italique: false,
        });
        texte
            .chars()
            .enumerate()
            .filter(|(_, c)| !c.is_whitespace())
            .map(|(rang, c)| {
                let debut = x + rang as f64 * taille / 2.0;
                Caractere {
                    texte: c.to_string(),
                    sens: 0,
                    debut,
                    fin: debut + taille / 2.0,
                    ligne: base,
                    taille,
                    police: police.clone(),
                    couleur: [0, 0, 0],
                    invisible: false,
                }
            })
            .collect()
    }

    /// Le texte de chaque zone : ses rangées, de haut en bas, séparées par « / ».
    fn textes(zones: &[Zone<'_>]) -> Vec<String> {
        zones
            .iter()
            .map(|zone| {
                rangees(zone.caracteres.clone())
                    .iter()
                    .map(|r| {
                        r.caracteres
                            .iter()
                            .map(|c| c.texte.as_str())
                            .collect::<String>()
                    })
                    .collect::<Vec<_>>()
                    .join(" / ")
            })
            .collect()
    }

    fn gauche(zone: &Zone<'_>) -> f64 {
        zone.caracteres
            .iter()
            .map(|c| c.debut)
            .fold(f64::INFINITY, f64::min)
    }

    const LIGNE: &str = "texte courant de la colonne bien rempli";

    /// Une page : un titre sur toute la largeur, puis deux colonnes de six lignes (de 50 à 245 et
    /// de 310 à 505 points ; la dernière ligne de chaque colonne est courte ; la colonne de droite
    /// décalée de `decalage` points vers le bas), puis un pied de page centré.
    fn deux_colonnes(decalage: f64) -> Vec<Caractere> {
        let mut caracteres = ecrire(
            "Le journal de la maison, numero de decembre",
            50.0,
            60.0,
            20.0,
        );
        for rang in 0..6 {
            let base = 120.0 + 14.0 * rang as f64;
            let (gauche, droite) = if rang == 5 {
                ("et finA", "et finB")
            } else {
                (LIGNE, LIGNE)
            };
            caracteres.extend(ecrire(gauche, 50.0, base, 10.0));
            caracteres.extend(ecrire(droite, 310.0, base + decalage, 10.0));
        }
        caracteres.extend(ecrire("Page 1 sur 2", 270.0, 800.0, 9.0));
        caracteres
    }

    #[test]
    fn lit_deux_colonnes_l_une_apres_l_autre() {
        // Les lignes des deux colonnes à la même hauteur, ou décalées (polices, interlignes
        // différents) : l'ordre est le même.
        for decalage in [0.0, 7.0] {
            let caracteres = deux_colonnes(decalage);
            let zones = zones(caracteres.iter().collect(), 595.0, 842.0);
            let textes = textes(&zones);
            assert_eq!(zones.len(), 4, "{decalage} : {textes:#?}");
            assert!(textes[0].starts_with("Lejournal"), "{textes:#?}");
            assert!(
                textes[1].ends_with("etfinA") && !textes[1].contains("finB"),
                "{textes:#?}"
            );
            assert!(
                textes[2].ends_with("etfinB") && !textes[2].contains("finA"),
                "{textes:#?}"
            );
            assert_eq!(textes[3], "Page1sur2");
            // Les zones couvrent la page : le titre en haut, les deux colonnes côte à côte, le pied.
            assert_eq!(zones[0].boite[1], 0.0);
            assert_eq!(zones[1].boite[1], zones[2].boite[1]);
            assert!(
                zones[1].boite[2] > 245.0 && zones[1].boite[2] < 310.0,
                "{:?}",
                zones[1].boite
            );
            assert_eq!(zones[1].boite[2], zones[2].boite[0]);
            assert_eq!(zones[3].boite[3], 842.0);
            // Une image dans la colonne de droite est dans sa zone.
            assert_eq!(
                zones
                    .iter()
                    .position(|zone| distance(zone.boite, 400.0, 150.0) == 0.0),
                Some(2)
            );
        }
    }

    #[test]
    fn la_derniere_ligne_d_un_chapeau_reste_avec_lui() {
        // Sous le titre, un chapeau de deux lignes : la première traverse la gouttière, la
        // seconde, courte, non.
        let mut caracteres = deux_colonnes(0.0);
        caracteres.extend(ecrire(
            "Les nouvelles de la maison, chaque mois, pour toute l'equipe et ses amis",
            50.0,
            86.0,
            10.0,
        ));
        caracteres.extend(ecrire("et les clients.", 50.0, 99.0, 10.0));
        let zones = zones(caracteres.iter().collect(), 595.0, 842.0);
        let textes = textes(&zones);
        assert_eq!(zones.len(), 4, "{textes:#?}");
        assert!(textes[0].ends_with("etlesclients."), "{textes:#?}");
        assert!(textes[1].starts_with("textecourant"), "{textes:#?}");
    }

    #[test]
    fn une_page_sans_colonnes_est_une_seule_zone() {
        let mut caracteres = Vec::new();
        for rang in 0..8 {
            caracteres.extend(ecrire(
                "Une ligne pleine de texte courant, sur toute la largeur de la page.",
                50.0,
                100.0 + 14.0 * rang as f64,
                10.0,
            ));
        }
        let zones = zones(caracteres.iter().collect(), 595.0, 842.0);
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].caracteres.len(), caracteres.len());
        assert_eq!(zones[0].boite, [0.0, 0.0, 595.0, 842.0]);
    }

    #[test]
    fn un_tableau_ou_un_formulaire_n_est_pas_en_colonnes() {
        let mut caracteres = Vec::new();
        // Un tableau : cinq rangées de quatre cellules.
        for rang in 0..5 {
            let base = 100.0 + 16.0 * rang as f64;
            caracteres.extend(ecrire("Octobre 2026", 50.0, base, 10.0));
            caracteres.extend(ecrire("128 commandes", 160.0, base, 10.0));
            caracteres.extend(ecrire("121 livrees", 300.0, base, 10.0));
            caracteres.extend(ecrire("7 en retard", 430.0, base, 10.0));
        }
        // Un formulaire : des libellés courts et leurs réponses.
        for rang in 0..5 {
            let base = 300.0 + 16.0 * rang as f64;
            caracteres.extend(ecrire("Nom :", 50.0, base, 10.0));
            caracteres.extend(ecrire("Jeanne Martin, Brazzaville", 160.0, base, 10.0));
        }
        let zones = zones(caracteres.iter().collect(), 595.0, 842.0);
        assert_eq!(zones.len(), 1, "{:#?}", textes(&zones));
    }

    #[test]
    fn trois_colonnes_et_une_bande_entre_deux() {
        let mut caracteres = Vec::new();
        let colonne = "un texte de colonne assez long";
        let bande = |base: f64, caracteres: &mut Vec<Caractere>| {
            for rang in 0..5 {
                for x in [40.0, 230.0, 420.0] {
                    caracteres.extend(ecrire(colonne, x, base + 14.0 * rang as f64, 9.0));
                }
            }
        };
        bande(100.0, &mut caracteres);
        caracteres.extend(ecrire(
            "Un intertitre qui traverse toute la page, de gauche a droite sans s'arreter du tout",
            40.0,
            200.0,
            9.0,
        ));
        bande(230.0, &mut caracteres);
        let zones = zones(caracteres.iter().collect(), 595.0, 842.0);
        let textes = textes(&zones);
        // Trois colonnes, la bande, trois colonnes.
        assert_eq!(zones.len(), 7, "{textes:#?}");
        let gauches: Vec<f64> = zones.iter().map(gauche).collect();
        assert_eq!(&gauches[..3], &[40.0, 230.0, 420.0]);
        assert!(textes[3].starts_with("Unintertitre"), "{textes:#?}");
        assert_eq!(&gauches[4..], &[40.0, 230.0, 420.0]);
    }
}
