//! Créer un formulaire (1.0.0) : les champs que la page propose. Un PDF fait pour être imprimé et
//! rempli à la main montre ses places à remplir : une ligne (« Nom : ______ », des points de
//! suite, un trait tracé), la case vide d'un tableau, un cadre vide, une case à cocher (« ☐ »,
//! petit carré tracé). Chacune devient un champ proposé, nommé d'après le texte qui la précède
//! (celui qui suit une case à cocher, ou l'en-tête de sa colonne). Rien n'est écrit dans le PDF :
//! le lecteur montre les propositions, à garder, changer ou retirer, puis enregistre le formulaire.

use std::collections::HashSet;
use std::sync::Arc;

use serde::Serialize;

use crate::contenu::{self, Caractere, Images, Page, SorteTrait};
use crate::erreur::Erreur;
use crate::{formulaires, pdf};

/// Sorte d'un champ proposé.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SorteProposee {
    Texte,
    Case,
    /// Une place à remplir dont le libellé parle de signature.
    Signature,
}

/// Un champ proposé : sa page (à partir de 0), sa place en points de la page affichée depuis son
/// coin en haut à gauche, sa sorte et son nom.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChampPropose {
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
    pub sorte: SorteProposee,
    pub nom: String,
    pub multiligne: bool,
}

/// Taille du texte supposée quand rien ne la donne.
const TAILLE_ORDINAIRE: f64 = 11.0;
/// Hauteur d'un champ d'une ligne posé sur une ligne à remplir, en points : au moins, au plus.
const HAUTEUR_MIN: f64 = 12.0;
const HAUTEUR_MAX: f64 = 22.0;
/// Au-delà de cette hauteur, en points, un cadre ou une case de tableau reçoit plusieurs lignes.
const PLUSIEURS_LIGNES: f64 = 30.0;
/// Largeur d'une place à remplir, au moins, en points.
const LARGEUR_MIN: f64 = 20.0;
/// Traits verticaux et horizontaux au plus pour chercher les cases d'un tableau.
const TRAITS_TABLEAU_MAX: usize = 400;
/// Hauteur d'une place de signature posée sur une ligne, en points (moins s'il n'y a pas la place).
const HAUTEUR_SIGNATURE: f64 = 40.0;
/// Distance, en points, à laquelle on cherche l'en-tête d'une colonne de tableau au-dessus d'une case.
const ENTETE_MAX: f64 = 150.0;
/// Longueur d'un nom tiré d'un libellé, en caractères, au plus.
const NOM_MAX: usize = 40;

/// Une boîte, en points de la page affichée.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Boite {
    gauche: f64,
    haut: f64,
    droite: f64,
    bas: f64,
}

impl Boite {
    fn largeur(&self) -> f64 {
        self.droite - self.gauche
    }

    fn hauteur(&self) -> f64 {
        self.bas - self.haut
    }

    /// La part de la plus petite des deux boîtes que l'autre recouvre.
    fn part_commune(&self, autre: &Boite) -> f64 {
        let largeur = self.droite.min(autre.droite) - self.gauche.max(autre.gauche);
        let hauteur = self.bas.min(autre.bas) - self.haut.max(autre.haut);
        if largeur <= 0.0 || hauteur <= 0.0 {
            return 0.0;
        }
        let petite = (self.largeur() * self.hauteur())
            .min(autre.largeur() * autre.hauteur())
            .max(1e-6);
        largeur * hauteur / petite
    }

    fn rentree(&self, marge: f64) -> Boite {
        Boite {
            gauche: self.gauche + marge,
            haut: self.haut + marge,
            droite: self.droite - marge,
            bas: self.bas - marge,
        }
    }
}

/// Une ligne de texte de la page : ses caractères visibles, de gauche à droite.
struct LigneTexte<'c> {
    base: f64,
    taille: f64,
    signes: Vec<&'c Caractere>,
}

/// Une place à remplir trouvée sur la page, avant d'être nommée.
#[derive(Debug, Clone)]
struct Candidat {
    boite: Boite,
    sorte: SorteProposee,
    multiligne: bool,
    libelle: Option<String>,
}

/// Un caractère qui marque une ligne à remplir (souligné, points de suite).
fn marque_a_remplir(caractere: &Caractere) -> bool {
    matches!(caractere.texte.as_str(), "_" | "." | "…" | "‗")
}

/// Un caractère qui dessine une case à cocher vide (« ☐ », ou la case des polices de symboles).
fn case_dessinee(caractere: &Caractere) -> bool {
    let famille = caractere.police.famille.to_lowercase();
    match caractere.texte.as_str() {
        "☐" | "□" | "❑" | "❏" | "❒" | "❐" | "▢" | "◻" | "⬜" | "▫" | "◽" | "\u{f06f}"
        | "\u{f071}" | "\u{f0a8}" => true,
        "o" | "q" => famille.contains("wingdings") || famille.contains("dingbats"),
        _ => false,
    }
}

/// Les lignes de texte de la page, de haut en bas (le texte écrit dans un autre sens est laissé).
fn lignes_de_texte(page: &Page) -> Vec<LigneTexte<'_>> {
    let mut signes: Vec<&Caractere> = page
        .caracteres
        .iter()
        .filter(|caractere| caractere.sens == 0 && !caractere.texte.trim().is_empty())
        .collect();
    signes.sort_by(|a, b| a.ligne.total_cmp(&b.ligne));
    let mut lignes: Vec<LigneTexte<'_>> = Vec::new();
    for caractere in signes {
        match lignes.last_mut() {
            Some(ligne)
                if (caractere.ligne - ligne.base).abs()
                    <= 0.4 * ligne.taille.min(caractere.taille) =>
            {
                ligne.taille = ligne.taille.max(caractere.taille);
                ligne.signes.push(caractere);
            }
            _ => lignes.push(LigneTexte {
                base: caractere.ligne,
                taille: caractere.taille,
                signes: vec![caractere],
            }),
        }
    }
    for ligne in &mut lignes {
        ligne.signes.sort_by(|a, b| a.debut.total_cmp(&b.debut));
    }
    lignes
}

/// Le texte de caractères qui se suivent : une espace là où il y a un blanc.
fn texte_de(signes: &[&Caractere]) -> String {
    let mut texte = String::new();
    for (rang, caractere) in signes.iter().enumerate() {
        if rang > 0 && caractere.debut - signes[rang - 1].fin > 0.2 * caractere.taille {
            texte.push(' ');
        }
        texte.push_str(&caractere.texte);
    }
    texte
}

/// Un nom de champ tiré d'un libellé : sans la ponctuation des bords (« Nom : » donne « Nom »),
/// espaces réduites, 40 caractères au plus (coupé entre deux mots) ; `None` s'il ne reste rien.
fn nom_du_libelle(libelle: &str) -> Option<String> {
    let net = libelle.split_whitespace().collect::<Vec<_>>().join(" ");
    let net = net.trim_matches(|c: char| !c.is_alphanumeric() && c != ')' && c != '°');
    if net.is_empty() {
        return None;
    }
    if net.chars().count() <= NOM_MAX {
        return Some(net.to_string());
    }
    let coupe: String = net.chars().take(NOM_MAX).collect();
    let coupe = match coupe.rfind(' ') {
        Some(espace) if espace > NOM_MAX / 2 => coupe[..espace].to_string(),
        _ => coupe,
    };
    Some(coupe.trim_end().to_string())
}

/// La ligne de texte dont la hauteur des lettres recouvre le plus la bande [haut, bas].
fn ligne_dans_la_bande<'a, 'c>(
    lignes: &'a [LigneTexte<'c>],
    haut: f64,
    bas: f64,
) -> Option<&'a LigneTexte<'c>> {
    lignes
        .iter()
        .map(|ligne| {
            let (dessus, dessous) = (
                ligne.base - 0.75 * ligne.taille,
                ligne.base + 0.2 * ligne.taille,
            );
            let commun = dessous.min(bas) - dessus.max(haut);
            (ligne, commun / (dessous - dessus).max(1e-6))
        })
        .filter(|(_, part)| *part >= 0.3)
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(ligne, _)| ligne)
}

/// Le texte écrit juste à gauche de la boîte, sur sa ligne : le libellé d'une place à remplir.
/// Il s'arrête à un grand blanc, à une autre ligne à remplir ou à une case.
fn libelle_a_gauche(lignes: &[LigneTexte<'_>], boite: &Boite) -> Option<String> {
    let ligne = ligne_dans_la_bande(lignes, boite.haut, boite.bas)?;
    let avant: Vec<&Caractere> = ligne
        .signes
        .iter()
        .copied()
        .filter(|caractere| caractere.fin <= boite.gauche + 1.0)
        .collect();
    let dernier = avant.last()?;
    if boite.gauche - dernier.fin > 12.0 * ligne.taille {
        return None;
    }
    let mut debut = avant.len();
    while debut > 0 {
        let caractere = avant[debut - 1];
        if marque_a_remplir(caractere) || case_dessinee(caractere) {
            break;
        }
        if debut < avant.len() && avant[debut].debut - caractere.fin > 1.5 * ligne.taille {
            break;
        }
        debut -= 1;
    }
    nom_du_libelle(&texte_de(&avant[debut..]))
}

/// Le texte écrit juste à droite de la boîte (une case à cocher et son libellé).
fn libelle_a_droite(lignes: &[LigneTexte<'_>], boite: &Boite) -> Option<String> {
    let ligne = ligne_dans_la_bande(lignes, boite.haut, boite.bas)?;
    let apres: Vec<&Caractere> = ligne
        .signes
        .iter()
        .copied()
        .filter(|caractere| caractere.debut >= boite.droite - 1.0)
        .collect();
    let premier = apres.first()?;
    if premier.debut - boite.droite > 2.5 * ligne.taille {
        return None;
    }
    let mut fin = 0;
    while fin < apres.len() {
        let caractere = apres[fin];
        if marque_a_remplir(caractere) || case_dessinee(caractere) {
            break;
        }
        if fin > 0 && caractere.debut - apres[fin - 1].fin > 1.2 * ligne.taille {
            break;
        }
        fin += 1;
    }
    nom_du_libelle(&texte_de(&apres[..fin]))
}

/// Le texte écrit juste au-dessus de la boîte, dans sa largeur (l'en-tête d'une colonne, le titre
/// d'un cadre), ou juste au-dessous (`dessous` : le nom écrit sous une ligne de signature).
fn libelle_au_bord(lignes: &[LigneTexte<'_>], boite: &Boite, dessous: bool) -> Option<String> {
    let ligne = lignes
        .iter()
        .filter(|ligne| {
            if dessous {
                ligne.base - 0.75 * ligne.taille >= boite.bas - 1.0
                    && ligne.base - 0.75 * ligne.taille <= boite.bas + 1.2 * ligne.taille
            } else {
                ligne.base <= boite.haut + 0.3 * ligne.taille
                    && ligne.base >= boite.haut - 2.0 * ligne.taille
            }
        })
        .filter(|ligne| {
            ligne.signes.iter().any(|caractere| {
                let milieu = (caractere.debut + caractere.fin) / 2.0;
                milieu > boite.gauche - 2.0 && milieu < boite.droite + 2.0
            })
        })
        .min_by(|a, b| {
            let ecart = |ligne: &LigneTexte<'_>| {
                if dessous {
                    ligne.base - boite.bas
                } else {
                    boite.haut - ligne.base
                }
            };
            ecart(a).total_cmp(&ecart(b))
        })?;
    let dedans: Vec<&Caractere> = ligne
        .signes
        .iter()
        .copied()
        .filter(|caractere| {
            let milieu = (caractere.debut + caractere.fin) / 2.0;
            milieu > boite.gauche - 2.0
                && milieu < boite.droite + 2.0
                && !marque_a_remplir(caractere)
                && !case_dessinee(caractere)
        })
        .collect();
    nom_du_libelle(&texte_de(&dedans))
}

/// L'en-tête de la colonne d'une case de tableau : le texte le plus proche au-dessus d'elle, dans sa
/// largeur (les cases vides d'une même colonne en prennent toutes le nom, numéroté).
fn entete_de_colonne(lignes: &[LigneTexte<'_>], case: &Boite) -> Option<String> {
    let dans_la_colonne = |caractere: &&Caractere| {
        let milieu = (caractere.debut + caractere.fin) / 2.0;
        milieu > case.gauche && milieu < case.droite
    };
    let ligne = lignes
        .iter()
        .filter(|ligne| ligne.base < case.haut && ligne.base > case.haut - ENTETE_MAX)
        .filter(|ligne| ligne.signes.iter().any(dans_la_colonne))
        .max_by(|a, b| a.base.total_cmp(&b.base))?;
    let dedans: Vec<&Caractere> = ligne
        .signes
        .iter()
        .copied()
        .filter(dans_la_colonne)
        .collect();
    nom_du_libelle(&texte_de(&dedans))
}

/// Aucun texte dans la boîte (les marques d'une ligne à remplir ne comptent pas).
fn vide(lignes: &[LigneTexte<'_>], boite: &Boite) -> bool {
    let dedans = boite.rentree(1.0);
    !lignes
        .iter()
        .flat_map(|ligne| &ligne.signes)
        .any(|caractere| {
            let milieu = (caractere.debut + caractere.fin) / 2.0;
            let hauteur = caractere.ligne - 0.3 * caractere.taille;
            !marque_a_remplir(caractere)
                && milieu > dedans.gauche
                && milieu < dedans.droite
                && hauteur > dedans.haut
                && hauteur < dedans.bas
        })
}

/// Hauteur d'une ligne de texte de cette taille, pour un champ posé sur une ligne à remplir.
fn hauteur_de_ligne(taille: f64) -> f64 {
    (1.3 * taille).clamp(HAUTEUR_MIN, HAUTEUR_MAX)
}

/// Hauteur d'un champ posé sur une ligne à remplir dont le bas est `bas` : `voulue`, sans monter
/// jusqu'au texte de la ligne du dessus.
fn hauteur_sur_la_ligne(lignes: &[LigneTexte<'_>], boite: &Boite, bas: f64, voulue: f64) -> f64 {
    let plafond = lignes
        .iter()
        .filter(|ligne| ligne.base < bas - 0.5 * ligne.taille)
        .filter(|ligne| {
            ligne
                .signes
                .iter()
                .any(|c| c.fin > boite.gauche && c.debut < boite.droite)
        })
        .map(|ligne| ligne.base + 0.25 * ligne.taille)
        .fold(f64::NEG_INFINITY, f64::max);
    voulue.min(bas - plafond).max(8.0)
}

/// Les suites de « _ » (trois au moins) et de points de suite (quatre au moins) d'une ligne : des
/// lignes où écrire. Deux suites séparées d'un blanc ou d'un « / » (une date) n'en font qu'une.
fn suites_a_remplir(ligne: &LigneTexte<'_>) -> Vec<(usize, usize)> {
    let signes = &ligne.signes;
    let mut suites: Vec<(usize, usize)> = Vec::new();
    let mut rang = 0;
    while rang < signes.len() {
        if !marque_a_remplir(signes[rang]) {
            rang += 1;
            continue;
        }
        let souligne = signes[rang].texte == "_" || signes[rang].texte == "‗";
        let mut fin = rang;
        while fin + 1 < signes.len()
            && marque_a_remplir(signes[fin + 1])
            && (signes[fin + 1].texte == "_" || signes[fin + 1].texte == "‗") == souligne
            && signes[fin + 1].debut - signes[fin].fin <= 0.8 * ligne.taille
        {
            fin += 1;
        }
        let marques: usize = signes[rang..=fin]
            .iter()
            .map(|c| if c.texte == "…" { 3 } else { 1 })
            .sum();
        let largeur = signes[fin].fin - signes[rang].debut;
        if marques >= if souligne { 3 } else { 4 } && largeur >= LARGEUR_MIN / 2.0 {
            // Collée à la précédente (un blanc, « / », « - » entre elles) : la même place.
            match suites.last_mut() {
                Some(precedente)
                    if signes[rang].debut - signes[precedente.1].fin <= 1.5 * ligne.taille
                        && signes[precedente.1 + 1..rang]
                            .iter()
                            .all(|c| matches!(c.texte.as_str(), "/" | "-" | ":" | "." | "_")) =>
                {
                    precedente.1 = fin;
                }
                _ => suites.push((rang, fin)),
            }
        }
        rang = fin + 1;
    }
    suites
}

/// Les traits horizontaux (`horizontal`) ou verticaux bout à bout ou superposés, réunis.
fn reunir(mut traits: Vec<Boite>, horizontal: bool) -> Vec<Boite> {
    let milieu = |b: &Boite| {
        if horizontal {
            (b.haut + b.bas) / 2.0
        } else {
            (b.gauche + b.droite) / 2.0
        }
    };
    let debut = |b: &Boite| if horizontal { b.gauche } else { b.haut };
    let fin = |b: &Boite| if horizontal { b.droite } else { b.bas };
    traits.sort_by(|a, b| {
        milieu(a)
            .total_cmp(&milieu(b))
            .then(debut(a).total_cmp(&debut(b)))
    });
    let mut reunis: Vec<Boite> = Vec::new();
    for trait_ in traits {
        if let Some(dernier) = reunis.last_mut()
            && (milieu(dernier) - milieu(&trait_)).abs() <= 1.0
            && debut(&trait_) <= fin(dernier) + 1.5
        {
            dernier.gauche = dernier.gauche.min(trait_.gauche);
            dernier.haut = dernier.haut.min(trait_.haut);
            dernier.droite = dernier.droite.max(trait_.droite);
            dernier.bas = dernier.bas.max(trait_.bas);
            continue;
        }
        reunis.push(trait_);
    }
    reunis
}

/// Les cases des tableaux : entre deux traits verticaux et deux traits horizontaux qui vont de
/// l'un à l'autre, sans trait vertical qui la coupe.
fn cases_de_tableau(horizontaux: &[Boite], verticaux: &[Boite]) -> Vec<Boite> {
    let mut cases = Vec::new();
    if horizontaux.len() > TRAITS_TABLEAU_MAX || verticaux.len() > TRAITS_TABLEAU_MAX {
        return cases;
    }
    let x = |b: &Boite| (b.gauche + b.droite) / 2.0;
    let y = |b: &Boite| (b.haut + b.bas) / 2.0;
    let mut verticaux: Vec<&Boite> = verticaux.iter().collect();
    verticaux.sort_by(|a, b| x(a).total_cmp(&x(b)));
    for (rang, gauche) in verticaux.iter().enumerate() {
        for droite in &verticaux[rang + 1..] {
            let (xg, xd) = (x(gauche), x(droite));
            if xd - xg < LARGEUR_MIN {
                continue;
            }
            let (haut, bas) = (gauche.haut.max(droite.haut), gauche.bas.min(droite.bas));
            if bas - haut < 8.0 {
                continue;
            }
            let mut ys: Vec<f64> = horizontaux
                .iter()
                .filter(|h| h.gauche <= xg + 2.0 && h.droite >= xd - 2.0)
                .map(y)
                .filter(|&y| y >= haut - 2.0 && y <= bas + 2.0)
                .collect();
            ys.sort_by(f64::total_cmp);
            ys.dedup_by(|a, b| (*a - *b).abs() < 1.0);
            for paire in ys.windows(2) {
                let (h0, h1) = (paire[0], paire[1]);
                if !(8.0..=250.0).contains(&(h1 - h0)) {
                    continue;
                }
                let coupee = verticaux.iter().any(|v| {
                    x(v) > xg + 2.0 && x(v) < xd - 2.0 && v.haut <= h0 + 2.0 && v.bas >= h1 - 2.0
                });
                if !coupee {
                    cases.push(Boite {
                        gauche: xg,
                        haut: h0,
                        droite: xd,
                        bas: h1,
                    });
                }
            }
        }
    }
    cases
}

/// Garde une place si elle ne recouvre ni un champ du PDF ni une place déjà gardée.
fn garder(retenus: &mut Vec<Candidat>, occupees: &[Boite], candidat: Candidat) {
    if candidat.boite.largeur() < 4.0 || candidat.boite.hauteur() < 4.0 {
        return;
    }
    let recouvre = occupees
        .iter()
        .chain(retenus.iter().map(|c| &c.boite))
        .any(|boite| boite.part_commune(&candidat.boite) > 0.3);
    if !recouvre {
        retenus.push(candidat);
    }
}

/// Les places à remplir d'une page, hors de celles des champs qu'elle a déjà (`occupees`) : les
/// cases à cocher d'abord, puis les cases vides des tableaux, les cadres vides, les lignes de « _ »
/// ou de points, enfin les traits où écrire.
fn candidats(page: &Page, occupees: &[Boite]) -> Vec<Candidat> {
    let lignes = lignes_de_texte(page);
    let mut retenus: Vec<Candidat> = Vec::new();
    let boite_du_trait = |t: &contenu::Trait| Boite {
        gauche: t.gauche,
        haut: t.haut,
        droite: t.droite,
        bas: t.bas,
    };
    let cadres: Vec<Boite> = page
        .traits
        .iter()
        .filter(|t| t.sorte == SorteTrait::Cadre)
        .map(boite_du_trait)
        .collect();
    let case_a_cocher = |boite: &Boite| {
        let (l, h) = (boite.largeur(), boite.hauteur());
        (5.0..=22.0).contains(&l) && (5.0..=22.0).contains(&h) && (l - h).abs() <= 0.3 * l.max(h)
    };

    // Les cases à cocher : dessinées par un caractère, ou petits carrés tracés.
    for ligne in &lignes {
        for caractere in ligne.signes.iter().filter(|c| case_dessinee(c)) {
            let cote = (caractere.fin - caractere.debut).min(caractere.taille) * 0.85;
            let gauche = caractere.debut + (caractere.fin - caractere.debut - cote) / 2.0;
            let bas = caractere.ligne + 0.1 * caractere.taille;
            let boite = Boite {
                gauche,
                haut: bas - cote,
                droite: gauche + cote,
                bas,
            };
            let libelle =
                libelle_a_droite(&lignes, &boite).or_else(|| libelle_a_gauche(&lignes, &boite));
            garder(
                &mut retenus,
                occupees,
                Candidat {
                    boite,
                    sorte: SorteProposee::Case,
                    multiligne: false,
                    libelle,
                },
            );
        }
    }
    for cadre in cadres
        .iter()
        .filter(|c| case_a_cocher(c) && vide(&lignes, c))
    {
        let libelle = libelle_a_droite(&lignes, cadre).or_else(|| libelle_a_gauche(&lignes, cadre));
        garder(
            &mut retenus,
            occupees,
            Candidat {
                boite: *cadre,
                sorte: SorteProposee::Case,
                multiligne: false,
                libelle,
            },
        );
    }

    // Les cases vides des tableaux (les bords des cadres comptent comme des traits).
    let mut horizontaux: Vec<Boite> = page
        .traits
        .iter()
        .filter(|t| t.sorte == SorteTrait::Horizontal)
        .map(boite_du_trait)
        .collect();
    let mut verticaux: Vec<Boite> = page
        .traits
        .iter()
        .filter(|t| t.sorte == SorteTrait::Vertical)
        .map(boite_du_trait)
        .collect();
    let traits_seuls = reunir(horizontaux.clone(), true);
    let verticaux_seuls = reunir(verticaux.clone(), false);
    for cadre in cadres.iter().filter(|c| !case_a_cocher(c)) {
        let (g, h, d, b) = (cadre.gauche, cadre.haut, cadre.droite, cadre.bas);
        horizontaux.push(Boite {
            gauche: g,
            haut: h,
            droite: d,
            bas: h,
        });
        horizontaux.push(Boite {
            gauche: g,
            haut: b,
            droite: d,
            bas: b,
        });
        verticaux.push(Boite {
            gauche: g,
            haut: h,
            droite: g,
            bas: b,
        });
        verticaux.push(Boite {
            gauche: d,
            haut: h,
            droite: d,
            bas: b,
        });
    }
    let horizontaux = reunir(horizontaux, true);
    let verticaux = reunir(verticaux, false);
    let mut cases = cases_de_tableau(&horizontaux, &verticaux);
    cases.sort_by(|a, b| {
        a.haut
            .total_cmp(&b.haut)
            .then(a.gauche.total_cmp(&b.gauche))
    });
    for case in cases {
        let dedans = case.rentree(1.5);
        if dedans.largeur() < LARGEUR_MIN || dedans.hauteur() < 8.0 || !vide(&lignes, &case) {
            continue;
        }
        let libelle = libelle_a_gauche(&lignes, &dedans)
            .or_else(|| libelle_au_bord(&lignes, &case, false))
            .or_else(|| entete_de_colonne(&lignes, &case));
        garder(
            &mut retenus,
            occupees,
            Candidat {
                boite: dedans,
                sorte: SorteProposee::Texte,
                multiligne: dedans.hauteur() >= PLUSIEURS_LIGNES,
                libelle,
            },
        );
    }

    // Les lignes de « _ » et les points de suite.
    for ligne in &lignes {
        for (debut, fin) in suites_a_remplir(ligne) {
            let (premier, dernier) = (ligne.signes[debut], ligne.signes[fin]);
            let bas = ligne.base + 0.2 * ligne.taille;
            let mut boite = Boite {
                gauche: premier.debut,
                haut: bas - HAUTEUR_MIN,
                droite: dernier.fin,
                bas,
            };
            boite.haut =
                bas - hauteur_sur_la_ligne(&lignes, &boite, bas, hauteur_de_ligne(ligne.taille));
            let libelle = libelle_a_gauche(&lignes, &boite);
            garder(
                &mut retenus,
                occupees,
                Candidat {
                    boite,
                    sorte: SorteProposee::Texte,
                    multiligne: false,
                    libelle,
                },
            );
        }
    }

    // Les traits où écrire : seuls (pas ceux d'un tableau, qu'un trait vertical touche ou croise, ni
    // les bords d'un cadre), sans texte posé
    // dessus, avec un libellé à gauche, ou dessous s'ils sont courts (une ligne de signature).
    let touche_un_vertical = |trait_: &Boite| {
        let y = (trait_.haut + trait_.bas) / 2.0;
        verticaux_seuls.iter().chain(cadres.iter()).any(|v| {
            v.gauche <= trait_.droite + 2.0
                && v.droite >= trait_.gauche - 2.0
                && v.haut <= y + 2.0
                && v.bas >= y - 2.0
        })
    };
    for trait_ in traits_seuls
        .iter()
        .filter(|t| t.largeur() >= 25.0 && !touche_un_vertical(t))
    {
        let y = (trait_.haut + trait_.bas) / 2.0;
        let souligne_du_texte = lignes.iter().any(|ligne| {
            ligne.base >= y - 1.3 * ligne.taille
                && ligne.base <= y + 0.3 * ligne.taille
                && ligne.signes.iter().any(|c| {
                    let milieu = (c.debut + c.fin) / 2.0;
                    milieu > trait_.gauche + 2.0 && milieu < trait_.droite - 2.0
                })
        });
        if souligne_du_texte {
            continue;
        }
        let bas = trait_.haut - 0.5;
        let mut boite = Boite {
            gauche: trait_.gauche,
            haut: bas - HAUTEUR_MIN,
            droite: trait_.droite,
            bas,
        };
        let a_gauche = libelle_a_gauche(&lignes, &boite);
        let taille = ligne_dans_la_bande(&lignes, boite.haut, boite.bas + 4.0)
            .map_or(TAILLE_ORDINAIRE, |ligne| ligne.taille);
        let libelle = match a_gauche {
            Some(libelle) => Some(libelle),
            None if trait_.largeur() < 0.45 * page.largeur => {
                match libelle_au_bord(&lignes, trait_, true) {
                    Some(libelle) => Some(libelle),
                    None => continue,
                }
            }
            None => continue,
        };
        // Une ligne de signature : la place d'une signature au-dessus d'elle.
        let voulue = if libelle
            .as_deref()
            .is_some_and(|l| l.to_lowercase().contains("signature"))
        {
            HAUTEUR_SIGNATURE
        } else {
            hauteur_de_ligne(taille)
        };
        boite.haut = bas - hauteur_sur_la_ligne(&lignes, &boite, bas, voulue);
        garder(
            &mut retenus,
            occupees,
            Candidat {
                boite,
                sorte: SorteProposee::Texte,
                multiligne: false,
                libelle,
            },
        );
    }

    // Les cadres vides : une place à remplir (plusieurs lignes s'il est haut).
    for cadre in cadres
        .iter()
        .filter(|c| !case_a_cocher(c) && c.largeur() >= LARGEUR_MIN + 5.0)
        .filter(|c| (10.0..=300.0).contains(&c.hauteur()))
    {
        let dedans = cadre.rentree(1.5);
        if !vide(&lignes, cadre) {
            continue;
        }
        let libelle =
            libelle_a_gauche(&lignes, &dedans).or_else(|| libelle_au_bord(&lignes, cadre, false));
        garder(
            &mut retenus,
            occupees,
            Candidat {
                boite: dedans,
                sorte: SorteProposee::Texte,
                multiligne: dedans.hauteur() >= PLUSIEURS_LIGNES,
                libelle,
            },
        );
    }
    retenus
}

/// Les champs que les pages du PDF proposent, nommés chacun d'un nom qui n'est pas déjà pris (ni
/// par un champ du PDF, ni par un autre champ proposé) ; dans l'ordre de lecture de chaque page.
pub fn detecter(octets: Arc<Vec<u8>>, nom: &str) -> Result<Vec<ChampPropose>, Erreur> {
    let document = pdf::charger(&octets, nom)?;
    let existants = formulaires::formulaire(&document);
    let mut pris: HashSet<String> = existants.champs.iter().map(|c| c.nom.clone()).collect();
    let widgets: Vec<(usize, Boite)> = existants
        .champs
        .iter()
        .flat_map(|champ| &champ.widgets)
        .map(|w| {
            (
                w.page,
                Boite {
                    gauche: w.x,
                    haut: w.y,
                    droite: w.x + w.largeur,
                    bas: w.y + w.hauteur,
                },
            )
        })
        .collect();
    let pages = contenu::relever(octets, nom, None, Images::Aucune)?;
    let mut proposes = Vec::new();
    let (mut textes, mut cases) = (0, 0);
    for (rang, page) in pages.iter().enumerate() {
        let occupees: Vec<Boite> = widgets
            .iter()
            .filter(|(p, _)| *p == rang)
            .map(|(_, b)| *b)
            .collect();
        let mut trouves = candidats(page, &occupees);
        trouves.sort_by(|a, b| {
            let ligne = |c: &Candidat| (c.boite.bas / 6.0).round();
            ligne(a)
                .total_cmp(&ligne(b))
                .then(a.boite.gauche.total_cmp(&b.boite.gauche))
        });
        for candidat in trouves {
            let base = match (&candidat.libelle, candidat.sorte) {
                (Some(libelle), _) => libelle.clone(),
                (None, SorteProposee::Texte) => {
                    textes += 1;
                    format!("Texte {textes}")
                }
                (None, _) => {
                    cases += 1;
                    format!("Case {cases}")
                }
            };
            let signature =
                candidat.sorte == SorteProposee::Texte && base.to_lowercase().contains("signature");
            let mut nom = base.clone();
            let mut numero = 2;
            while pris.contains(&nom) {
                nom = format!("{base} {numero}");
                numero += 1;
            }
            pris.insert(nom.clone());
            proposes.push(ChampPropose {
                page: rang,
                x: candidat.boite.gauche,
                y: candidat.boite.haut,
                largeur: candidat.boite.largeur(),
                hauteur: candidat.boite.hauteur(),
                sorte: if signature {
                    SorteProposee::Signature
                } else {
                    candidat.sorte
                },
                nom,
                multiligne: candidat.multiligne && !signature,
            });
        }
    }
    Ok(proposes)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc as Partage;

    use super::*;
    use crate::contenu::Police;

    /// Ce qu'on dessine sur la page d'essai, en points depuis le haut de la page A4.
    enum Dessin<'a> {
        /// Un texte en Helvetica 10, sa ligne de base à `y`.
        Texte(f64, f64, &'a str),
        /// Un trait horizontal de `x0` à `x1`.
        Trait(f64, f64, f64),
        /// Un trait vertical de `y0` à `y1`.
        Vertical(f64, f64, f64),
        /// Un cadre tracé : coin en haut à gauche, largeur, hauteur.
        Cadre(f64, f64, f64, f64),
    }

    fn pdf(dessins: &[Dessin<'_>]) -> Vec<u8> {
        use lopdf::{Document, Object, Stream, dictionary};
        let mut contenu = String::from("0.5 w\n");
        for dessin in dessins {
            contenu.push_str(&match *dessin {
                Dessin::Texte(x, y, texte) => format!(
                    "BT /F1 10 Tf 1 0 0 1 {x} {} Tm {} Tj ET\n",
                    842.0 - y,
                    crate::police::chaine(texte)
                ),
                Dessin::Trait(x0, y, x1) => format!("{x0} {y} m {x1} {y} l S\n", y = 842.0 - y),
                Dessin::Vertical(x, y0, y1) => {
                    format!("{x} {} m {x} {} l S\n", 842.0 - y0, 842.0 - y1)
                }
                Dessin::Cadre(x, y, l, h) => format!("{x} {} {l} {h} re S\n", 842.0 - y - h),
            });
        }
        let mut document = Document::with_version("1.7");
        let arbre = document.new_object_id();
        let police = document.add_object(crate::police::police(false));
        let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
        let page = document
            .add_object(dictionary! { "Type" => "Page", "Parent" => arbre, "Contents" => flux });
        document.objects.insert(
            arbre,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => police } },
            }),
        );
        let catalogue = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => arbre });
        document.trailer.set("Root", catalogue);
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    fn proposes(dessins: &[Dessin<'_>]) -> Vec<ChampPropose> {
        detecter(Partage::new(pdf(dessins)), "Fiche.pdf").unwrap()
    }

    fn noms(champs: &[ChampPropose]) -> Vec<(&str, SorteProposee)> {
        champs.iter().map(|c| (c.nom.as_str(), c.sorte)).collect()
    }

    #[test]
    fn propose_les_lignes_a_remplir() {
        let champs = proposes(&[
            Dessin::Texte(72.0, 100.0, "Nom : ____________________"),
            Dessin::Texte(72.0, 130.0, "Prénom ..............................."),
            Dessin::Texte(72.0, 160.0, "Date de naissance : ____/____/________"),
            Dessin::Texte(72.0, 190.0, "Adresse :"),
            Dessin::Trait(130.0, 192.0, 400.0),
            // Un titre souligné, et un filet sur toute la largeur : rien à remplir.
            Dessin::Texte(72.0, 230.0, "Titre souligné"),
            Dessin::Trait(72.0, 232.0, 140.0),
            Dessin::Trait(72.0, 270.0, 523.0),
            // Une ligne de signature, son nom dessous.
            Dessin::Trait(300.0, 330.0, 450.0),
            Dessin::Texte(320.0, 342.0, "Signature du salarié"),
        ]);
        assert_eq!(
            noms(&champs),
            [
                ("Nom", SorteProposee::Texte),
                ("Prénom", SorteProposee::Texte),
                ("Date de naissance", SorteProposee::Texte),
                ("Adresse", SorteProposee::Texte),
                ("Signature du salarié", SorteProposee::Signature),
            ]
        );
        // Le champ couvre les « _ », posé sur leur ligne ; la date ne fait qu'un champ.
        let nom = &champs[0];
        assert!(nom.x > 95.0 && nom.x < 105.0, "{nom:?}");
        assert!((nom.y + nom.hauteur - 102.0).abs() < 0.5, "{nom:?}");
        assert!((12.0..=22.0).contains(&nom.hauteur), "{nom:?}");
        // Sur le trait de l'adresse, d'un bout à l'autre.
        let adresse = &champs[3];
        assert_eq!((adresse.x, adresse.largeur), (130.0, 270.0));
        assert!(
            (adresse.y + adresse.hauteur - 191.5).abs() < 0.01,
            "{adresse:?}"
        );
    }

    #[test]
    fn propose_les_cases_vides_d_un_tableau() {
        let mut dessins = Vec::new();
        for y in [400.0, 420.0, 440.0, 460.0] {
            dessins.push(Dessin::Trait(72.0, y, 472.0));
        }
        for x in [72.0, 200.0, 472.0] {
            dessins.push(Dessin::Vertical(x, 400.0, 460.0));
        }
        dessins.push(Dessin::Texte(80.0, 414.0, "Nom"));
        dessins.push(Dessin::Texte(80.0, 434.0, "Ville"));
        dessins.push(Dessin::Texte(80.0, 454.0, "Téléphone"));
        dessins.push(Dessin::Texte(210.0, 454.0, "06 12 34 56 78"));
        let champs = proposes(&dessins);
        // Les cases vides de la seconde colonne, nommées d'après la première ; pas celle déjà
        // remplie, ni les traits du tableau.
        assert_eq!(
            noms(&champs),
            [
                ("Nom", SorteProposee::Texte),
                ("Ville", SorteProposee::Texte)
            ]
        );
        assert_eq!(
            (
                champs[0].x,
                champs[0].y,
                champs[0].largeur,
                champs[0].hauteur
            ),
            (201.5, 401.5, 269.0, 17.0)
        );
    }

    #[test]
    fn propose_les_cadres_et_les_cases_a_cocher() {
        let champs = proposes(&[
            Dessin::Texte(72.0, 500.0, "Observations"),
            Dessin::Cadre(72.0, 506.0, 400.0, 80.0),
            Dessin::Cadre(72.0, 600.0, 10.0, 10.0),
            Dessin::Texte(86.0, 609.0, "Oui"),
            Dessin::Cadre(130.0, 600.0, 10.0, 10.0),
            Dessin::Texte(144.0, 609.0, "Non"),
            // Un cadre autour d'un texte : rien à remplir.
            Dessin::Cadre(300.0, 600.0, 200.0, 20.0),
            Dessin::Texte(305.0, 614.0, "Déjà rempli"),
        ]);
        assert_eq!(
            noms(&champs),
            [
                ("Observations", SorteProposee::Texte),
                ("Oui", SorteProposee::Case),
                ("Non", SorteProposee::Case),
            ]
        );
        assert!(champs[0].multiligne);
        assert_eq!(
            (
                champs[1].x,
                champs[1].y,
                champs[1].largeur,
                champs[1].hauteur
            ),
            (72.0, 600.0, 10.0, 10.0)
        );
    }

    #[test]
    fn ne_propose_rien_sur_les_champs_qui_existent() {
        let octets = crate::essais::pdf_formulaire();
        let document = pdf::charger(&octets, "Demande de congés.pdf").unwrap();
        let widgets: Vec<Boite> = formulaires::formulaire(&document)
            .champs
            .iter()
            .flat_map(|c| &c.widgets)
            .map(|w| Boite {
                gauche: w.x,
                haut: w.y,
                droite: w.x + w.largeur,
                bas: w.y + w.hauteur,
            })
            .collect();
        let champs = detecter(Partage::new(octets), "Demande de congés.pdf").unwrap();
        for champ in &champs {
            let boite = Boite {
                gauche: champ.x,
                haut: champ.y,
                droite: champ.x + champ.largeur,
                bas: champ.y + champ.hauteur,
            };
            assert!(
                widgets.iter().all(|w| w.part_commune(&boite) <= 0.3),
                "{champ:?}"
            );
        }
    }

    #[test]
    fn reconnait_les_cases_dessinees_par_un_caractere() {
        let caractere = |texte: &str, famille: &str| Caractere {
            texte: texte.into(),
            sens: 0,
            debut: 0.0,
            fin: 10.0,
            ligne: 10.0,
            taille: 10.0,
            police: Partage::new(Police {
                famille: famille.into(),
                gras: false,
                italique: false,
            }),
            couleur: [0, 0, 0],
            invisible: false,
        };
        assert!(case_dessinee(&caractere("☐", "MS Gothic")));
        assert!(case_dessinee(&caractere("❏", "ZapfDingbats")));
        assert!(case_dessinee(&caractere("q", "Wingdings")));
        assert!(!case_dessinee(&caractere("q", "Arial")));
        assert!(!case_dessinee(&caractere("☑", "MS Gothic")));
    }

    #[test]
    fn nomme_un_champ_d_apres_son_libelle() {
        assert_eq!(nom_du_libelle("Nom :").as_deref(), Some("Nom"));
        assert_eq!(
            nom_du_libelle(" - Date  de naissance * :").as_deref(),
            Some("Date de naissance")
        );
        assert_eq!(
            nom_du_libelle("N° de dossier :").as_deref(),
            Some("N° de dossier")
        );
        assert_eq!(
            nom_du_libelle("Montant (en euros) :").as_deref(),
            Some("Montant (en euros)")
        );
        assert_eq!(nom_du_libelle("/"), None);
        let long =
            nom_du_libelle("Adresse complète du domicile principal du salarié concerné").unwrap();
        assert_eq!(long, "Adresse complète du domicile principal");
    }
}
