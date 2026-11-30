//! Comparer deux versions d'un PDF (outil « Comparer deux PDF ») : le texte ajouté, supprimé,
//! modifié ou déplacé, mot à mot, avec sa place sur les pages des deux versions pour l'y
//! surligner ; et les pages des deux versions mises en regard. Seul le texte est comparé, pas les
//! images ni la mise en forme ; celui des pages numérisées seulement s'il a été reconnu.
//!
//! Les mots se comparent dans l'ordre de lecture (texte.rs), ramenés à ce qui compte : ligatures,
//! apostrophes et traits d'union typographiques confondus, mots coupés en fin de ligne recollés.
//! Les en-têtes et les pieds de page répétés peuvent être laissés de côté : une page ajoutée change
//! le « Page 3 sur 12 » de toutes les autres. Les mots communs sont trouvés comme le fait
//! `git diff --patience` : les mots rares présents dans les deux versions découpent le texte en
//! passages plus courts, comparés ensuite mot à mot (plus longue suite commune).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::erreur::Erreur;
use crate::rendu::{self, FormatPage};
use crate::texte::{self, Mot};

/// Différences données au plus : au-delà, les deux PDF ne sont sans doute pas deux versions d'un
/// même document, et la liste ne se lirait plus.
const DIFFERENCES_MAX: usize = 1500;
/// Hauteur des bandes du haut et du bas de la page où se trouvent les en-têtes et les pieds de page
/// (part de la hauteur de la page).
const BANDE_ENTETE: f64 = 0.12;
/// Au-delà de ce nombre de cases (mots de l'une × mots de l'autre), deux passages ne se comparent
/// pas mot à mot d'un seul coup : ils sont d'abord découpés autour de leurs mots rares communs.
const CASES_MAX: usize = 1_000_000;
/// Un mot présent plus souvent que cela, d'un côté ou de l'autre, ne sert pas à découper.
const RARETE_MAX: u32 = 64;
/// Couples de mots rares essayés au plus pour découper un passage.
const COUPLES_MAX: usize = 500_000;
/// Un passage déplacé : au moins tant de mots et de lettres (sinon, c'est un hasard).
const DEPLACE_MOTS: usize = 3;
const DEPLACE_LETTRES: usize = 12;
/// Mots de contexte donnés avant et après chaque différence.
const CONTEXTE: usize = 4;
/// Deux différences séparées seulement par un ou deux petits mots communs (« de », « à la ») n'en
/// font qu'une : lettres de ces mots, au plus.
const PETIT_ECART: usize = 4;

/// Réglages de la comparaison.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// Laisser de côté les en-têtes et les pieds de page répétés (numéros de page, titre courant).
    pub ignorer_entetes: bool,
}

/// Ce qui a changé d'une version à l'autre.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Sorte {
    /// Du texte de la nouvelle version, absent de l'ancienne.
    Ajout,
    /// Du texte de l'ancienne version, absent de la nouvelle.
    Suppression,
    /// Du texte remplacé par un autre.
    Modification,
    /// Du texte retiré d'un endroit et remis, tel quel, à un autre.
    Deplacement,
}

/// Un rectangle sur une page affichée, en points depuis son coin en haut à gauche.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cadre {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
}

/// Une différence vue dans l'une des versions : son texte, et ses cadres sur les pages (un par
/// ligne). Sans texte (un ajout vu dans l'ancienne version, une suppression vue dans la nouvelle) :
/// un seul cadre, sans largeur, à l'endroit où le texte manque.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cote {
    pub texte: String,
    /// La page du premier cadre.
    pub page: usize,
    pub cadres: Vec<Cadre>,
}

/// Une différence, vue dans les deux versions.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Difference {
    pub sorte: Sorte,
    pub avant: Cote,
    pub apres: Cote,
    /// Les quelques mots qui la précèdent et qui la suivent dans la nouvelle version : pour la lire
    /// dans la liste.
    pub contexte_avant: String,
    pub contexte_apres: String,
}

/// Deux pages mises en regard, une de chaque version ; l'une manque quand une version a une page
/// de plus à cet endroit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rangee {
    pub avant: Option<usize>,
    pub apres: Option<usize>,
}

/// Ce que la comparaison a trouvé.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparaison {
    /// La taille des pages de chaque version, telles qu'elles s'affichent.
    pub formats_avant: Vec<FormatPage>,
    pub formats_apres: Vec<FormatPage>,
    /// Les différences, dans l'ordre de la nouvelle version.
    pub differences: Vec<Difference>,
    /// Différences trouvées au-delà de la limite, non données.
    pub en_plus: usize,
    pub rangees: Vec<Rangee>,
    /// Mots comparés dans chaque version, et mots communs aux deux.
    pub mots_avant: usize,
    pub mots_apres: usize,
    pub mots_communs: usize,
    /// Pages sans texte (numérisées, sans texte reconnu) de chaque version : rien n'y est comparé.
    pub sans_texte_avant: Vec<usize>,
    pub sans_texte_apres: Vec<usize>,
    /// Lignes d'en-tête et de pied de page laissées de côté dans chaque version.
    pub entetes_avant: usize,
    pub entetes_apres: usize,
}

/// Le rectangle d'un mot sur la page affichée : [gauche, haut, droite, bas]. Le mot part de (x, y),
/// s'étend sur sa longueur dans son sens d'écriture et sur sa taille en travers (texte.rs).
fn bornes(mot: &Mot) -> [f64; 4] {
    let (x, y, longueur, taille) = (mot.x, mot.y, mot.longueur, mot.taille);
    match mot.sens % 4 {
        1 => [x - taille, y, x, y + longueur],
        2 => [x - longueur, y - taille, x, y],
        3 => [x, y - longueur, x + taille, y],
        _ => [x, y, x + longueur, y + taille],
    }
}

/// Un mot ramené à ce qui compte pour la comparaison : formes de compatibilité (ligature « ﬁ »,
/// exposant « ² »), apostrophes et traits d'union typographiques confondus, caractères invisibles
/// retirés, comme les traits d'union entre deux lettres (« peut-être » se compare alors à
/// « peut-  être » coupé en fin de ligne, et « contrac-  tuel » à « contractuel »).
fn simplifier(texte: &str) -> String {
    let caracteres: Vec<char> = texte
        .nfkc()
        .filter_map(|c| match c {
            '\u{2019}' | '\u{2018}' | '\u{02BC}' | '\u{2032}' | '\u{00B4}' | '`' => Some('\''),
            '\u{2010}' | '\u{2011}' => Some('-'),
            '\u{00AD}' | '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' => None,
            c => Some(c),
        })
        .collect();
    let lettre = |rang: Option<usize>| {
        rang.and_then(|rang| caracteres.get(rang))
            .is_some_and(|c| c.is_alphabetic())
    };
    caracteres
        .iter()
        .enumerate()
        .filter(|&(rang, &c)| !(c == '-' && lettre(rang.checked_sub(1)) && lettre(Some(rang + 1))))
        .map(|(_, &c)| c)
        .collect()
}

/// Les mots simplifiés rencontrés, chacun avec son numéro : les versions se comparent par numéros.
#[derive(Default)]
struct Cles(HashMap<String, u32>);

impl Cles {
    fn cle(&mut self, texte: &str) -> u32 {
        let suivante = u32::try_from(self.0.len()).unwrap_or(u32::MAX);
        *self.0.entry(simplifier(texte)).or_insert(suivante)
    }
}

/// Un mot comparé : son numéro (`Cles`), son texte, et les mots de la page qu'il réunit (page,
/// rang) : deux pour un mot coupé en fin de ligne.
struct Jeton {
    cle: u32,
    texte: String,
    mots: Vec<(usize, usize)>,
}

impl Jeton {
    fn page(&self) -> usize {
        self.mots[0].0
    }

    fn lettres(&self) -> usize {
        self.texte.chars().count()
    }
}

/// Le début d'un mot coupé en fin de ligne (« contrac- » : « contrac »), s'il l'est : il finit par
/// un trait d'union qui suit une lettre.
fn coupe(texte: &str) -> Option<&str> {
    let debut =
        texte.strip_suffix(|c: char| matches!(c, '-' | '\u{2010}' | '\u{2011}' | '\u{00AD}'))?;
    debut
        .chars()
        .next_back()
        .filter(|c| c.is_alphabetic())
        .map(|_| debut)
}

/// Les lignes d'une page : les rangs de leurs mots.
fn lignes(mots: &[Mot]) -> Vec<Range<usize>> {
    let mut lignes = Vec::new();
    let mut debut = 0;
    for (rang, mot) in mots.iter().enumerate().skip(1) {
        if mot.debut_ligne {
            lignes.push(debut..rang);
            debut = rang;
        }
    }
    if debut < mots.len() {
        lignes.push(debut..mots.len());
    }
    lignes
}

/// La clé d'une ligne d'en-tête ou de pied de page : son texte en minuscules, chaque nombre
/// remplacé par « # » (« Page 3 sur 12 » : « page # sur # »).
fn cle_entete(mots: &[Mot]) -> String {
    let mut cle = String::new();
    for mot in mots {
        if !cle.is_empty() {
            cle.push(' ');
        }
        let mut dans_un_nombre = false;
        for c in mot.texte.chars() {
            if c.is_ascii_digit() {
                if !dans_un_nombre {
                    cle.push('#');
                }
                dans_un_nombre = true;
            } else {
                dans_un_nombre = false;
                cle.extend(c.to_lowercase());
            }
        }
    }
    cle
}

/// Les mots des en-têtes et des pieds de page répétés : les lignes du haut ou du bas des pages dont
/// le texte (nombres mis à part) revient sur la moitié des pages au moins, et sur deux au moins.
/// Rend, pour chaque page, les mots écartés, et le nombre de lignes écartées.
fn entetes(pages: &[Vec<Mot>], formats: &[FormatPage]) -> (Vec<Vec<bool>>, usize) {
    let mut ecartes: Vec<Vec<bool>> = pages.iter().map(|mots| vec![false; mots.len()]).collect();
    let mut candidates: Vec<(usize, Range<usize>, String)> = Vec::new();
    let mut pages_de: HashMap<String, HashSet<usize>> = HashMap::new();
    for (page, mots) in pages.iter().enumerate() {
        let hauteur = formats
            .get(page)
            .map_or(842.0, |format| f64::from(format.hauteur));
        for ligne in lignes(mots) {
            let (haut, bas) = mots[ligne.clone()].iter().map(bornes).fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(haut, bas), [_, y0, _, y1]| (haut.min(y0), bas.max(y1)),
            );
            let en_bordure =
                bas <= BANDE_ENTETE * hauteur || haut >= (1.0 - BANDE_ENTETE) * hauteur;
            let cle = cle_entete(&mots[ligne.clone()]);
            if en_bordure && !cle.is_empty() {
                pages_de.entry(cle.clone()).or_default().insert(page);
                candidates.push((page, ligne, cle));
            }
        }
    }
    let seuil = pages.len().div_ceil(2).max(2);
    let mut nombre = 0;
    for (page, ligne, cle) in candidates {
        if pages_de[&cle].len() >= seuil {
            ecartes[page][ligne].fill(true);
            nombre += 1;
        }
    }
    (ecartes, nombre)
}

/// Les mots gardés, dans l'ordre de lecture, réunis en jetons : un mot coupé en fin de ligne et la
/// suite de la ligne suivante n'en font qu'un.
fn jetons(pages: &[Vec<Mot>], ecartes: &[Vec<bool>], cles: &mut Cles) -> Vec<Jeton> {
    let gardes: Vec<(usize, usize)> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, mots)| {
            (0..mots.len())
                .filter(move |&rang| !ecartes[page][rang])
                .map(move |rang| (page, rang))
        })
        .collect();
    let mut jetons = Vec::with_capacity(gardes.len());
    let mut k = 0;
    while k < gardes.len() {
        let (page, rang) = gardes[k];
        let mot = &pages[page][rang];
        if let Some(debut) = coupe(&mot.texte)
            && let Some(&(page_suite, rang_suite)) = gardes.get(k + 1)
            && let Some(suite) = pages[page_suite].get(rang_suite)
            && suite.debut_ligne
            && let Some(premiere) = suite.texte.chars().next()
            && premiere.is_alphabetic()
        {
            // « contrac- tuelles » se lit « contractuelles » ; « Saint- Denis », « Saint-Denis ».
            let texte = if premiere.is_lowercase() {
                format!("{debut}{}", suite.texte)
            } else {
                format!("{}{}", mot.texte, suite.texte)
            };
            jetons.push(Jeton {
                cle: cles.cle(&texte),
                texte,
                mots: vec![(page, rang), (page_suite, rang_suite)],
            });
            k += 2;
            continue;
        }
        jetons.push(Jeton {
            cle: cles.cle(&mot.texte),
            texte: mot.texte.clone(),
            mots: vec![(page, rang)],
        });
        k += 1;
    }
    jetons
}

/// Les mots et la taille des pages d'une version, tels qu'ils s'affichent.
struct Lue {
    pages: Vec<Vec<Mot>>,
    formats: Vec<FormatPage>,
}

fn lire(octets: Arc<Vec<u8>>, nom: &str) -> Result<Lue, Erreur> {
    Ok(Lue {
        formats: rendu::formats(octets.clone(), nom)?,
        pages: texte::mots_des_pages(octets, nom)?,
    })
}

/// Une version, prête à comparer.
struct Version {
    pages: Vec<Vec<Mot>>,
    formats: Vec<FormatPage>,
    jetons: Vec<Jeton>,
    sans_texte: Vec<usize>,
    entetes: usize,
}

impl Version {
    fn nouvelle(lue: Lue, options: Options, cles: &mut Cles) -> Version {
        let sans_texte = (0..lue.pages.len())
            .filter(|&page| lue.pages[page].is_empty())
            .collect();
        let (ecartes, entetes) = if options.ignorer_entetes {
            entetes(&lue.pages, &lue.formats)
        } else {
            let aucun = lue.pages.iter().map(|mots| vec![false; mots.len()]);
            (aucun.collect(), 0)
        };
        let jetons = jetons(&lue.pages, &ecartes, cles);
        Version {
            pages: lue.pages,
            formats: lue.formats,
            jetons,
            sans_texte,
            entetes,
        }
    }

    /// Le texte des jetons donnés, séparés par une espace.
    fn texte(&self, rangs: Range<usize>) -> String {
        let textes: Vec<&str> = self.jetons[rangs]
            .iter()
            .map(|jeton| jeton.texte.as_str())
            .collect();
        textes.join(" ")
    }

    /// Les jetons donnés vus sur les pages : leur texte, et un cadre par ligne ; sans jeton, le
    /// repère de l'endroit où ils manquent (avant le jeton `rangs.start`).
    fn cote(&self, rangs: Range<usize>) -> Cote {
        if rangs.is_empty() {
            return self.repere(rangs.start);
        }
        let mut cadres: Vec<Cadre> = Vec::new();
        let mut precedent: Option<(usize, usize)> = None;
        for &(page, rang) in self.jetons[rangs.clone()]
            .iter()
            .flat_map(|jeton| &jeton.mots)
        {
            let mots = &self.pages[page];
            let [x0, y0, x1, y1] = bornes(&mots[rang]);
            // Même ligne : même page, et aucun début de ligne depuis le mot précédent.
            let meme_ligne = precedent.is_some_and(|(page_avant, rang_avant)| {
                page_avant == page
                    && rang_avant < rang
                    && !mots[rang_avant + 1..=rang]
                        .iter()
                        .any(|mot| mot.debut_ligne)
            });
            match cadres.last_mut() {
                Some(cadre) if meme_ligne => {
                    let (gauche, haut) = (cadre.x.min(x0), cadre.y.min(y0));
                    let droite = (cadre.x + cadre.largeur).max(x1);
                    let bas = (cadre.y + cadre.hauteur).max(y1);
                    *cadre = Cadre {
                        page,
                        x: gauche,
                        y: haut,
                        largeur: droite - gauche,
                        hauteur: bas - haut,
                    };
                }
                _ => cadres.push(Cadre {
                    page,
                    x: x0,
                    y: y0,
                    largeur: x1 - x0,
                    hauteur: y1 - y0,
                }),
            }
            precedent = Some((page, rang));
        }
        Cote {
            texte: self.texte(rangs),
            page: cadres.first().map_or(0, |cadre| cadre.page),
            cadres,
        }
    }

    /// L'endroit où manque, dans cette version, le texte de l'autre, avant le jeton `rang` : juste
    /// après le mot qui le précède (en tête du document, juste avant le premier). Un cadre sans
    /// largeur, de la hauteur de ce mot.
    fn repere(&self, rang: usize) -> Cote {
        let voisin = match rang.checked_sub(1) {
            Some(precedent) => self.jetons[precedent].mots.last().map(|&mot| (mot, true)),
            None => self.jetons.first().map(|jeton| (jeton.mots[0], false)),
        };
        let cadre = match voisin {
            Some(((page, rang), apres)) => {
                let [x0, y0, x1, y1] = bornes(&self.pages[page][rang]);
                Cadre {
                    page,
                    x: if apres { x1 } else { x0 },
                    y: y0,
                    largeur: 0.0,
                    hauteur: y1 - y0,
                }
            }
            None => Cadre {
                page: 0,
                x: 0.0,
                y: 0.0,
                largeur: 0.0,
                hauteur: 0.0,
            },
        };
        Cote {
            texte: String::new(),
            page: cadre.page,
            cadres: vec![cadre],
        }
    }
}

/// La plus longue suite de couples (i, j) croissante en j, prise dans `couples` (rangés par i
/// croissant, et par j décroissant pour un même i : un seul couple par i est alors gardé).
fn plus_longue_croissante(couples: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // `fins[n]` : le couple qui finit la meilleure suite de longueur n + 1 trouvée jusqu'ici.
    let mut fins: Vec<usize> = Vec::new();
    let mut precedents: Vec<Option<usize>> = vec![None; couples.len()];
    for (k, &(_, j)) in couples.iter().enumerate() {
        let place = fins.partition_point(|&fin| couples[fin].1 < j);
        if place > 0 {
            precedents[k] = Some(fins[place - 1]);
        }
        if place == fins.len() {
            fins.push(k);
        } else {
            fins[place] = k;
        }
    }
    let mut suite = Vec::with_capacity(fins.len());
    let mut courant = fins.last().copied();
    while let Some(k) = courant {
        suite.push(couples[k]);
        courant = precedents[k];
    }
    suite.reverse();
    suite
}

/// Les mots les plus rares présents des deux côtés, appariés sans se croiser, le plus grand nombre
/// possible : de quoi découper un long passage. Rangs dans `a` et dans `b`.
fn ancres(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let mut comptes: HashMap<u32, (u32, u32)> = HashMap::new();
    for &cle in a {
        comptes.entry(cle).or_default().0 += 1;
    }
    for &cle in b {
        if let Some(compte) = comptes.get_mut(&cle) {
            compte.1 += 1;
        }
    }
    let Some(rarete) = comptes
        .values()
        .filter(|(_, dans_b)| *dans_b > 0)
        .map(|&(dans_a, dans_b)| dans_a.max(dans_b))
        .min()
    else {
        return Vec::new();
    };
    let retenus: HashSet<u32> = comptes
        .iter()
        .filter(|(_, (dans_a, dans_b))| *dans_b > 0 && (*dans_a).max(*dans_b) == rarete)
        .map(|(&cle, _)| cle)
        .collect();
    let nombre: usize = retenus
        .iter()
        .map(|cle| {
            let (dans_a, dans_b) = comptes[cle];
            dans_a as usize * dans_b as usize
        })
        .sum();
    if rarete > RARETE_MAX || nombre > COUPLES_MAX {
        return Vec::new();
    }
    let mut places_b: HashMap<u32, Vec<usize>> = HashMap::new();
    for (j, cle) in b.iter().enumerate() {
        if retenus.contains(cle) {
            places_b.entry(*cle).or_default().push(j);
        }
    }
    let mut couples = Vec::with_capacity(nombre);
    for (i, cle) in a.iter().enumerate() {
        if let Some(places) = places_b.get(cle) {
            couples.extend(places.iter().rev().map(|&j| (i, j)));
        }
    }
    plus_longue_croissante(&couples)
}

/// La plus longue suite commune de deux passages courts (rangs dans `a` et dans `b`).
fn plus_longue_suite(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let largeur = m + 1;
    // longueurs[i * largeur + j] : longueur de la plus longue suite commune de a[i..] et b[j..].
    let mut longueurs = vec![0u32; (n + 1) * largeur];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            longueurs[i * largeur + j] = if a[i] == b[j] {
                longueurs[(i + 1) * largeur + j + 1] + 1
            } else {
                longueurs[(i + 1) * largeur + j].max(longueurs[i * largeur + j + 1])
            };
        }
    }
    let mut couples = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            couples.push((i, j));
            i += 1;
            j += 1;
        } else if longueurs[(i + 1) * largeur + j] >= longueurs[i * largeur + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    couples
}

/// Les mots communs aux deux versions, dans l'ordre (rangs dans `a` et dans `b`, croissants) : le
/// début et la fin communs, puis, d'un passage à l'autre, la plus longue suite commune des
/// passages courts ; les longs sont d'abord découpés autour de leurs mots rares communs.
fn apparier(a: &[u32], b: &[u32]) -> Vec<(usize, usize)> {
    let mut couples = Vec::new();
    let mut passages = vec![(0..a.len(), 0..b.len())];
    while let Some((mut pa, mut pb)) = passages.pop() {
        while !pa.is_empty() && !pb.is_empty() && a[pa.start] == b[pb.start] {
            couples.push((pa.start, pb.start));
            pa.start += 1;
            pb.start += 1;
        }
        while !pa.is_empty() && !pb.is_empty() && a[pa.end - 1] == b[pb.end - 1] {
            pa.end -= 1;
            pb.end -= 1;
            couples.push((pa.end, pb.end));
        }
        if pa.is_empty() || pb.is_empty() {
            continue;
        }
        if pa.len().saturating_mul(pb.len()) <= CASES_MAX {
            let suite = plus_longue_suite(&a[pa.clone()], &b[pb.clone()]);
            couples.extend(suite.into_iter().map(|(i, j)| (pa.start + i, pb.start + j)));
            continue;
        }
        let (mut debut_a, mut debut_b) = (pa.start, pb.start);
        for (i, j) in ancres(&a[pa.clone()], &b[pb.clone()]) {
            let (i, j) = (pa.start + i, pb.start + j);
            passages.push((debut_a..i, debut_b..j));
            couples.push((i, j));
            (debut_a, debut_b) = (i + 1, j + 1);
        }
        if debut_a > pa.start {
            passages.push((debut_a..pa.end, debut_b..pb.end));
        }
    }
    couples.sort_unstable();
    couples
}

/// Un passage où les versions diffèrent : des jetons de l'ancienne, des jetons de la nouvelle
/// (l'une des deux suites peut être vide).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Morceau {
    a: Range<usize>,
    b: Range<usize>,
}

/// Les passages entre les mots communs.
fn morceaux(couples: &[(usize, usize)], na: usize, nb: usize) -> Vec<Morceau> {
    let mut morceaux = Vec::new();
    let (mut i, mut j) = (0, 0);
    for &(ci, cj) in couples.iter().chain([(na, nb)].iter()) {
        if ci > i || cj > j {
            morceaux.push(Morceau { a: i..ci, b: j..cj });
        }
        (i, j) = (ci + 1, cj + 1);
    }
    morceaux
}

/// Un ajout ou une suppression qui peut glisser sans rien changer à ce qu'il dit (« Article [2 bis :
/// travaux. Article] 3 », ou « [Article 2 bis : travaux.] Article 3 ») est placé là où il commence
/// une ligne, et où la suite en commence une : comme il a été écrit.
fn caler(morceaux: &mut [Morceau], (a, va): (&[u32], &Version), (b, vb): (&[u32], &Version)) {
    for k in 0..morceaux.len() {
        let (min_a, min_b) = k.checked_sub(1).map_or((0, 0), |avant| {
            (morceaux[avant].a.end, morceaux[avant].b.end)
        });
        let (max_a, max_b) = morceaux.get(k + 1).map_or((a.len(), b.len()), |suivant| {
            (suivant.a.start, suivant.b.start)
        });
        let morceau = &mut morceaux[k];
        if morceau.a.is_empty() && !morceau.b.is_empty() {
            let (plein, vide) = glisser(
                &morceau.b,
                morceau.a.start,
                b,
                (min_b, max_b),
                (min_a, max_a),
                vb,
            );
            (morceau.b, morceau.a) = (plein, vide..vide);
        } else if morceau.b.is_empty() && !morceau.a.is_empty() {
            let (plein, vide) = glisser(
                &morceau.a,
                morceau.b.start,
                a,
                (min_a, max_a),
                (min_b, max_b),
                va,
            );
            (morceau.a, morceau.b) = (plein, vide..vide);
        }
    }
}

/// La meilleure place d'un passage `plein` (jetons de `version`, clés `cles`) qui manque dans
/// l'autre version à la place `vide` : il glisse tant que le mot qui le quitte d'un côté est le même
/// que celui qui le rejoint de l'autre, sans entrer dans les passages voisins (`bornes_plein`,
/// `bornes_vide`).
fn glisser(
    plein: &Range<usize>,
    vide: usize,
    cles: &[u32],
    bornes_plein: (usize, usize),
    bornes_vide: (usize, usize),
    version: &Version,
) -> (Range<usize>, usize) {
    let commence_une_ligne = |rang: usize| {
        version.jetons.get(rang).is_none_or(|jeton| {
            let (page, rang) = jeton.mots[0];
            version.pages[page][rang].debut_ligne
        })
    };
    let note = |debut: usize, fin: usize| {
        2 * u8::from(commence_une_ligne(debut)) + u8::from(commence_une_ligne(fin))
    };
    let (mut debut, mut fin, mut place) = (plein.start, plein.end, vide);
    while debut > bornes_plein.0 && place > bornes_vide.0 && cles[debut - 1] == cles[fin - 1] {
        (debut, fin, place) = (debut - 1, fin - 1, place - 1);
    }
    let mut meilleure = (note(debut, fin), debut, fin, place);
    while fin < bornes_plein.1 && place < bornes_vide.1 && cles[debut] == cles[fin] {
        (debut, fin, place) = (debut + 1, fin + 1, place + 1);
        if note(debut, fin) > meilleure.0 {
            meilleure = (note(debut, fin), debut, fin, place);
        }
    }
    (meilleure.1..meilleure.2, meilleure.3)
}

/// Deux passages que séparent seulement un ou deux petits mots communs (« le prix de vente » →
/// « le tarif de location ») n'en font qu'un : une seule différence, plus lisible.
fn reunir(morceaux: Vec<Morceau>, a: &[Jeton]) -> Vec<Morceau> {
    let mut reunis: Vec<Morceau> = Vec::with_capacity(morceaux.len());
    for morceau in morceaux {
        if let Some(dernier) = reunis.last_mut() {
            let entre = &a[dernier.a.end..morceau.a.start];
            let lettres: usize = entre.iter().map(Jeton::lettres).sum();
            if entre.len() <= 2 && lettres <= PETIT_ECART {
                dernier.a.end = morceau.a.end;
                dernier.b.end = morceau.b.end;
                continue;
            }
        }
        reunis.push(morceau);
    }
    reunis
}

/// Les différences, dans l'ordre de la nouvelle version : un passage retiré à un endroit et remis
/// tel quel à un autre est un déplacement, donné là où il a été remis.
fn differences(va: &Version, vb: &Version, morceaux: &[Morceau]) -> Vec<Difference> {
    let cles = |version: &Version, rangs: &Range<usize>| -> Vec<u32> {
        version.jetons[rangs.clone()]
            .iter()
            .map(|jeton| jeton.cle)
            .collect()
    };
    let deplacable = |version: &Version, rangs: &Range<usize>| {
        let lettres: usize = version.jetons[rangs.clone()]
            .iter()
            .map(Jeton::lettres)
            .sum();
        rangs.len() >= DEPLACE_MOTS && lettres >= DEPLACE_LETTRES
    };
    // Les passages seulement retirés, par leur texte (le premier du document à la fin de sa liste).
    let mut retires: HashMap<Vec<u32>, Vec<usize>> = HashMap::new();
    for (k, morceau) in morceaux.iter().enumerate().rev() {
        if morceau.b.is_empty() && deplacable(va, &morceau.a) {
            retires.entry(cles(va, &morceau.a)).or_default().push(k);
        }
    }
    let mut deplace_de: HashMap<usize, usize> = HashMap::new();
    let mut deplaces: HashSet<usize> = HashSet::new();
    for (k, morceau) in morceaux.iter().enumerate() {
        if morceau.a.is_empty()
            && deplacable(vb, &morceau.b)
            && let Some(liste) = retires.get_mut(&cles(vb, &morceau.b))
            && let Some(retire) = liste.pop()
        {
            deplace_de.insert(k, retire);
            deplaces.insert(retire);
        }
    }
    let mut differences = Vec::new();
    for (k, morceau) in morceaux.iter().enumerate() {
        if deplaces.contains(&k) {
            continue;
        }
        let (sorte, avant) = match deplace_de.get(&k) {
            Some(&retire) => (Sorte::Deplacement, morceaux[retire].a.clone()),
            None if morceau.a.is_empty() => (Sorte::Ajout, morceau.a.clone()),
            None if morceau.b.is_empty() => (Sorte::Suppression, morceau.a.clone()),
            None => (Sorte::Modification, morceau.a.clone()),
        };
        let (debut, fin) = (morceau.b.start, morceau.b.end);
        differences.push(Difference {
            sorte,
            avant: va.cote(avant),
            apres: vb.cote(morceau.b.clone()),
            contexte_avant: vb.texte(debut.saturating_sub(CONTEXTE)..debut),
            contexte_apres: vb.texte(fin..(fin + CONTEXTE).min(vb.jetons.len())),
        });
    }
    differences
}

/// Les pages des deux versions mises en regard : celles qui ont le plus de mots en commun, dans
/// l'ordre (`comptes` : mots communs à la page i de l'ancienne et à la page j de la nouvelle).
/// Entre deux pages ainsi appariées, les autres se mettent en regard dans l'ordre ; celles en trop
/// d'un côté restent seules.
fn mettre_en_regard(na: usize, nb: usize, comptes: &HashMap<(usize, usize), u32>) -> Vec<Rangee> {
    let compte = |i: usize, j: usize| comptes.get(&(i, j)).copied().unwrap_or(0);
    let mut appariees = Vec::new();
    // Au-delà, trop de pages pour ce calcul : elles se mettent en regard dans l'ordre.
    if (na + 1).saturating_mul(nb + 1) <= 4 * CASES_MAX {
        let largeur = nb + 1;
        // score[i * largeur + j] : le plus de mots communs pour les i premières pages de
        // l'ancienne et les j premières de la nouvelle.
        let mut score = vec![0u32; (na + 1) * largeur];
        for i in 1..=na {
            for j in 1..=nb {
                let ensemble = score[(i - 1) * largeur + j - 1] + compte(i - 1, j - 1);
                score[i * largeur + j] = ensemble
                    .max(score[(i - 1) * largeur + j])
                    .max(score[i * largeur + j - 1]);
            }
        }
        let (mut i, mut j) = (na, nb);
        while i > 0 && j > 0 {
            let commun = compte(i - 1, j - 1);
            if commun > 0 && score[i * largeur + j] == score[(i - 1) * largeur + j - 1] + commun {
                appariees.push((i - 1, j - 1));
                i -= 1;
                j -= 1;
            } else if score[(i - 1) * largeur + j] >= score[i * largeur + j - 1] {
                i -= 1;
            } else {
                j -= 1;
            }
        }
        appariees.reverse();
    }
    let mut rangees = Vec::new();
    let (mut i, mut j) = (0, 0);
    for &(ai, aj) in appariees.iter().chain([(na, nb)].iter()) {
        for k in 0..(ai - i).max(aj - j) {
            rangees.push(Rangee {
                avant: (i + k < ai).then_some(i + k),
                apres: (j + k < aj).then_some(j + k),
            });
        }
        if ai < na && aj < nb {
            rangees.push(Rangee {
                avant: Some(ai),
                apres: Some(aj),
            });
        }
        (i, j) = (ai + 1, aj + 1);
    }
    rangees
}

/// Compare l'ancienne version d'un PDF (`avant`) à la nouvelle (`apres`).
pub fn comparer(
    avant: Arc<Vec<u8>>,
    nom_avant: &str,
    apres: Arc<Vec<u8>>,
    nom_apres: &str,
    options: Options,
) -> Result<Comparaison, Erreur> {
    // Les deux versions se lisent en même temps.
    let (lue_avant, lue_apres) = std::thread::scope(|portee| {
        let lecture = portee.spawn(move || lire(avant, nom_avant));
        let lue_apres = lire(apres, nom_apres);
        (lecture.join(), lue_apres)
    });
    let lue_avant =
        lue_avant.map_err(|_| Erreur::simple(format!("« {nom_avant} » n'a pas pu être lu.")))??;
    let lue_apres = lue_apres?;
    let mut cles = Cles::default();
    let va = Version::nouvelle(lue_avant, options, &mut cles);
    let vb = Version::nouvelle(lue_apres, options, &mut cles);
    let a: Vec<u32> = va.jetons.iter().map(|jeton| jeton.cle).collect();
    let b: Vec<u32> = vb.jetons.iter().map(|jeton| jeton.cle).collect();
    let couples = apparier(&a, &b);
    let mut comptes: HashMap<(usize, usize), u32> = HashMap::new();
    for &(i, j) in &couples {
        *comptes
            .entry((va.jetons[i].page(), vb.jetons[j].page()))
            .or_default() += 1;
    }
    let rangees = mettre_en_regard(va.pages.len(), vb.pages.len(), &comptes);
    let mut passages = morceaux(&couples, a.len(), b.len());
    caler(&mut passages, (&a, &va), (&b, &vb));
    let passages = reunir(passages, &va.jetons);
    let mut differences = differences(&va, &vb, &passages);
    let en_plus = differences.len().saturating_sub(DIFFERENCES_MAX);
    differences.truncate(DIFFERENCES_MAX);
    Ok(Comparaison {
        differences,
        en_plus,
        rangees,
        mots_avant: a.len(),
        mots_apres: b.len(),
        mots_communs: couples.len(),
        sans_texte_avant: va.sans_texte,
        sans_texte_apres: vb.sans_texte,
        entetes_avant: va.entetes,
        entetes_apres: vb.entetes,
        formats_avant: va.formats,
        formats_apres: vb.formats,
    })
}

#[cfg(test)]
mod tests {
    use lopdf::Stream;

    use super::*;
    use crate::essais::{pdf_herite, scan};
    use crate::pdf::charger;

    const AVEC_ENTETES: Options = Options {
        ignorer_entetes: true,
    };
    const SANS_ENTETES: Options = Options {
        ignorer_entetes: false,
    };

    /// Un PDF de pages A4 qui ont les lignes données, en Helvetica 12, une tous les 16 points à
    /// partir du haut du texte ; « @haut: » écrit la ligne en en-tête, « @bas: » en pied de page.
    fn pdf_pages(pages: &[&[&str]]) -> Vec<u8> {
        let mut document = charger(&pdf_herite(pages.len(), "x"), "p.pdf").unwrap();
        let ids = document.get_pages();
        for (rang, lignes) in pages.iter().enumerate() {
            let mut contenu = String::new();
            let mut corps = 0;
            for ligne in lignes.iter() {
                let (y, texte) = if let Some(texte) = ligne.strip_prefix("@haut:") {
                    (810.0, texte)
                } else if let Some(texte) = ligne.strip_prefix("@bas:") {
                    (40.0, texte)
                } else {
                    corps += 1;
                    (716.0 - 16.0 * f64::from(corps), *ligne)
                };
                contenu.push_str(&format!("BT /F1 12 Tf 1 0 0 1 72 {y} Tm ({texte}) Tj ET\n"));
            }
            let flux =
                document.add_object(Stream::new(lopdf::Dictionary::new(), contenu.into_bytes()));
            let page = ids[&(u32::try_from(rang).unwrap() + 1)];
            document
                .get_dictionary_mut(page)
                .unwrap()
                .set("Contents", flux);
        }
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    fn comparer_pages(avant: &[&[&str]], apres: &[&[&str]], options: Options) -> Comparaison {
        comparer(
            Arc::new(pdf_pages(avant)),
            "avant.pdf",
            Arc::new(pdf_pages(apres)),
            "apres.pdf",
            options,
        )
        .unwrap()
    }

    fn rangee(avant: Option<usize>, apres: Option<usize>) -> Rangee {
        Rangee { avant, apres }
    }

    #[test]
    fn simplifie_les_mots_avant_de_les_comparer() {
        assert_eq!(simplifier("\u{FB01}n"), "fin");
        assert_eq!(simplifier("l\u{2019}article"), "l'article");
        assert_eq!(simplifier("peut-\u{EA}tre"), "peut\u{EA}tre");
        assert_eq!(simplifier("Saint\u{2011}Denis"), "SaintDenis");
        // Lettre et accent séparés, ou réunis : le même mot.
        assert_eq!(simplifier("cre\u{301}e"), simplifier("cr\u{E9}e"));
        // Un tiret seul, et un trait d'union entre deux chiffres, comptent.
        assert_eq!(simplifier("-"), "-");
        assert_eq!(simplifier("10-12"), "10-12");
        assert_eq!(coupe("contrac-"), Some("contrac"));
        assert_eq!(coupe("12-"), None);
        assert_eq!(coupe("-"), None);
    }

    #[test]
    fn apparie_les_mots_communs_dans_l_ordre() {
        assert_eq!(
            apparier(&[1, 2, 3, 4], &[1, 3, 4, 5]),
            [(0, 0), (2, 1), (3, 2)]
        );
        assert_eq!(apparier(&[], &[1, 2]), []);
        assert_eq!(apparier(&[7, 8], &[9]), []);
        // Le même mot répété : la plus longue suite commune.
        assert_eq!(
            apparier(&[1, 1, 2, 1], &[1, 2, 1, 1]),
            [(0, 0), (2, 1), (3, 3)]
        );
    }

    #[test]
    fn apparie_vite_un_long_document_peu_change() {
        // 60 000 mots, dont un sur sept est le même petit mot ; une suppression, un ajout et une
        // modification au milieu, loin les uns des autres.
        let a: Vec<u32> = (0..60_000u32)
            .map(|i| if i % 7 == 0 { 0 } else { i + 1 })
            .collect();
        let mut b = a.clone();
        b.remove(40_000);
        b.insert(20_000, 999_999);
        b[30_000] = 888_888;
        let debut = std::time::Instant::now();
        let couples = apparier(&a, &b);
        assert!(
            debut.elapsed().as_secs_f64() < 10.0,
            "{:?}",
            debut.elapsed()
        );
        assert_eq!(couples.len(), a.len() - 2);
        assert!(
            couples
                .windows(2)
                .all(|c| c[0].0 < c[1].0 && c[0].1 < c[1].1)
        );
        assert!(couples.iter().all(|&(i, j)| a[i] == b[j]));
    }

    #[test]
    fn deux_versions_identiques_n_ont_aucune_difference() {
        let pages: &[&[&str]] = &[
            &["Contrat de location", "Le loyer est de 800 euros."],
            &["Fait a Brazzaville."],
        ];
        let comparaison = comparer_pages(pages, pages, AVEC_ENTETES);
        assert!(comparaison.differences.is_empty(), "{comparaison:?}");
        assert_eq!(comparaison.mots_communs, comparaison.mots_avant);
        assert_eq!(comparaison.mots_avant, 12);
        assert_eq!(
            comparaison.rangees,
            [rangee(Some(0), Some(0)), rangee(Some(1), Some(1))]
        );
        assert_eq!(comparaison.formats_apres.len(), 2);
    }

    #[test]
    fn trouve_un_montant_modifie_et_sa_place_sur_les_deux_pages() {
        let comparaison = comparer_pages(
            &[&[
                "Bail d'habitation",
                "Le loyer mensuel est de 1 200 euros, payable le 5.",
            ]],
            &[&[
                "Bail d'habitation",
                "Le loyer mensuel est de 1 500 euros, payable le 5.",
            ]],
            AVEC_ENTETES,
        );
        assert_eq!(comparaison.differences.len(), 1, "{comparaison:?}");
        let difference = &comparaison.differences[0];
        assert_eq!(difference.sorte, Sorte::Modification);
        assert_eq!(
            (
                difference.avant.texte.as_str(),
                difference.apres.texte.as_str()
            ),
            ("200", "500")
        );
        assert_eq!(difference.contexte_avant, "mensuel est de 1");
        assert_eq!(difference.contexte_apres, "euros, payable le 5.");
        // Sur la deuxième ligne (ligne de base à 842 − 684 = 158, haut des lettres 9,6 au-dessus),
        // au même endroit dans les deux versions.
        for cote in [&difference.avant, &difference.apres] {
            assert_eq!(cote.page, 0);
            assert_eq!(cote.cadres.len(), 1);
            let cadre = cote.cadres[0];
            assert!((cadre.y - (158.0 - 9.6)).abs() < 0.5, "{cadre:?}");
            assert!((cadre.hauteur - 12.0).abs() < 0.5, "{cadre:?}");
            assert!(cadre.x > 180.0 && cadre.x < 260.0, "{cadre:?}");
            assert!(cadre.largeur > 10.0 && cadre.largeur < 30.0, "{cadre:?}");
        }
    }

    #[test]
    fn un_ajout_et_une_suppression_ont_un_repere_dans_l_autre_version() {
        let ancienne: &[&[&str]] = &[&[
            "Article 1 : objet du contrat.",
            "Article 2 : le preneur paie le loyer chaque mois.",
        ]];
        let nouvelle: &[&[&str]] = &[&[
            "Article 1 : objet et duree du contrat.",
            "Article 2 : le preneur paie le loyer.",
        ]];
        let comparaison = comparer_pages(ancienne, nouvelle, AVEC_ENTETES);
        let sortes: Vec<Sorte> = comparaison.differences.iter().map(|d| d.sorte).collect();
        assert_eq!(
            sortes,
            [Sorte::Ajout, Sorte::Modification],
            "{comparaison:?}"
        );
        let ajout = &comparaison.differences[0];
        assert_eq!(ajout.apres.texte, "et duree");
        assert_eq!(ajout.avant.texte, "");
        // Le repère, dans l'ancienne version : juste après « objet », sans largeur.
        let repere = ajout.avant.cadres[0];
        assert_eq!(repere.largeur, 0.0);
        assert!(
            repere.x > 100.0 && repere.x < 200.0 && repere.hauteur > 10.0,
            "{repere:?}"
        );
        // « loyer chaque mois. » devient « loyer. » : une modification.
        let modification = &comparaison.differences[1];
        assert_eq!(modification.avant.texte, "loyer chaque mois.");
        assert_eq!(modification.apres.texte, "loyer.");

        let inverse = comparer_pages(nouvelle, ancienne, AVEC_ENTETES);
        assert_eq!(inverse.differences[0].sorte, Sorte::Suppression);
        assert_eq!(inverse.differences[0].avant.texte, "et duree");
        assert_eq!(inverse.differences[0].apres.cadres[0].largeur, 0.0);
    }

    #[test]
    fn deux_changements_proches_n_en_font_qu_un() {
        let comparaison = comparer_pages(
            &[&["Le montant est payable a la livraison du materiel."]],
            &[&["Le montant est reglable a la commande du materiel."]],
            AVEC_ENTETES,
        );
        assert_eq!(comparaison.differences.len(), 1, "{comparaison:?}");
        let difference = &comparaison.differences[0];
        assert_eq!(difference.avant.texte, "payable a la livraison");
        assert_eq!(difference.apres.texte, "reglable a la commande");
    }

    #[test]
    fn un_paragraphe_deplace_est_un_deplacement() {
        let a = "Le preneur paie le loyer chaque mois.";
        let b = "Le bailleur entretient la toiture du batiment.";
        let c = "Les charges sont reparties au prorata.";
        let comparaison = comparer_pages(&[&[a, b, c]], &[&[a, c, b]], AVEC_ENTETES);
        assert_eq!(comparaison.differences.len(), 1, "{comparaison:?}");
        let deplacement = &comparaison.differences[0];
        assert_eq!(deplacement.sorte, Sorte::Deplacement);
        assert_eq!(deplacement.avant.texte, deplacement.apres.texte);
        // Le passage n'est plus sur la même ligne.
        assert_ne!(deplacement.avant.cadres[0].y, deplacement.apres.cadres[0].y);
    }

    #[test]
    fn un_mot_coupe_en_fin_de_ligne_est_le_meme_mot() {
        let comparaison = comparer_pages(
            &[&[
                "Les obligations contrac-",
                "tuelles des parties, peut-",
                "etre.",
            ]],
            &[&["Les obligations contractuelles des parties, peut-etre."]],
            AVEC_ENTETES,
        );
        assert!(comparaison.differences.is_empty(), "{comparaison:?}");
    }

    #[test]
    fn les_numeros_de_page_d_une_page_ajoutee_ne_comptent_pas() {
        let ancienne: &[&[&str]] = &[
            &[
                "@haut:Contrat de bail",
                "Article 1 : objet.",
                "@bas:Page 1 sur 3",
            ],
            &[
                "@haut:Contrat de bail",
                "Article 2 : duree.",
                "@bas:Page 2 sur 3",
            ],
            &[
                "@haut:Contrat de bail",
                "Article 3 : loyer.",
                "@bas:Page 3 sur 3",
            ],
        ];
        let nouvelle: &[&[&str]] = &[
            &[
                "@haut:Contrat de bail",
                "Article 1 : objet.",
                "@bas:Page 1 sur 4",
            ],
            &[
                "@haut:Contrat de bail",
                "Article 2 : duree.",
                "@bas:Page 2 sur 4",
            ],
            &[
                "@haut:Contrat de bail",
                "Article 2 bis : travaux.",
                "@bas:Page 3 sur 4",
            ],
            &[
                "@haut:Contrat de bail",
                "Article 3 : loyer.",
                "@bas:Page 4 sur 4",
            ],
        ];
        let comparaison = comparer_pages(ancienne, nouvelle, AVEC_ENTETES);
        assert_eq!(
            (comparaison.entetes_avant, comparaison.entetes_apres),
            (6, 8)
        );
        assert_eq!(comparaison.differences.len(), 1, "{comparaison:?}");
        assert_eq!(comparaison.differences[0].sorte, Sorte::Ajout);
        assert_eq!(
            comparaison.differences[0].apres.texte,
            "Article 2 bis : travaux."
        );
        assert_eq!(comparaison.differences[0].apres.page, 2);
        assert_eq!(
            comparaison.rangees,
            [
                rangee(Some(0), Some(0)),
                rangee(Some(1), Some(1)),
                rangee(None, Some(2)),
                rangee(Some(2), Some(3)),
            ]
        );
        // Retiré, l'article l'est en entier, comme il a été écrit (pas « 2 bis : travaux. Article »).
        let inverse = comparer_pages(nouvelle, ancienne, AVEC_ENTETES);
        assert_eq!(inverse.differences.len(), 1, "{inverse:?}");
        assert_eq!(inverse.differences[0].sorte, Sorte::Suppression);
        assert_eq!(
            inverse.differences[0].avant.texte,
            "Article 2 bis : travaux."
        );
        // Sans les écarter, chaque « sur 3 » devenu « sur 4 » est une différence.
        let tout = comparer_pages(ancienne, nouvelle, SANS_ENTETES);
        assert_eq!(tout.entetes_avant, 0);
        assert!(tout.differences.len() >= 3, "{tout:?}");
        let premiere = &tout.differences[0];
        assert_eq!(
            (premiere.avant.texte.as_str(), premiere.apres.texte.as_str()),
            ("3", "4")
        );
        assert_eq!((premiere.avant.page, premiere.apres.page), (0, 0));
    }

    #[test]
    fn met_en_regard_les_pages_qui_se_ressemblent() {
        let comptes = HashMap::from([((0, 0), 10), ((1, 1), 8), ((2, 3), 12)]);
        assert_eq!(
            mettre_en_regard(3, 4, &comptes),
            [
                rangee(Some(0), Some(0)),
                rangee(Some(1), Some(1)),
                rangee(None, Some(2)),
                rangee(Some(2), Some(3)),
            ]
        );
        // Deux pages réécrites au même endroit se mettent en regard ; une page retirée reste seule.
        let comptes = HashMap::from([((0, 0), 10), ((3, 2), 9)]);
        assert_eq!(
            mettre_en_regard(4, 3, &comptes),
            [
                rangee(Some(0), Some(0)),
                rangee(Some(1), Some(1)),
                rangee(Some(2), None),
                rangee(Some(3), Some(2)),
            ]
        );
        assert_eq!(mettre_en_regard(0, 0, &HashMap::new()), []);
    }

    #[test]
    fn une_page_numerisee_n_a_pas_de_texte_a_comparer() {
        let comparaison = comparer(
            Arc::new(scan("Bulletin")),
            "scan.pdf",
            Arc::new(pdf_pages(&[&["Bulletin de paie"]])),
            "texte.pdf",
            AVEC_ENTETES,
        )
        .unwrap();
        assert_eq!(comparaison.sans_texte_avant, [0]);
        assert!(comparaison.sans_texte_apres.is_empty());
        assert_eq!(comparaison.mots_avant, 0);
        assert_eq!(comparaison.differences.len(), 1);
        assert_eq!(comparaison.differences[0].sorte, Sorte::Ajout);
        // Rien dans l'ancienne version : le repère est en haut de sa première page.
        assert_eq!(comparaison.differences[0].avant.cadres[0].page, 0);
    }
}
