//! Rechercher dans les PDF d'un dossier (outil « Rechercher dans des PDF ») : les PDF d'un dossier,
//! sous-dossiers compris, puis, PDF par PDF, les passages où se trouve un mot, un nom ou un numéro.
//! On cherche comme dans le lecteur (`normaliser`, src/donnees/recherche-texte.ts) : sans tenir
//! compte des majuscules, des accents ni des espaces en trop ; chaque passage garde le rang que le
//! lecteur donne à son occurrence, pour y mener. Le texte des pages, lu une fois, reste en mémoire :
//! une autre recherche dans le même dossier est immédiate.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use serde::Serialize;
use unicode_normalization::UnicodeNormalization;

use crate::erreur::Erreur;
use crate::fichiers::{self, Nature};
use crate::{pdf, texte};

/// PDF cherchés au plus dans un dossier.
const FICHIERS_MAX: usize = 10_000;
/// Passages donnés au plus pour un PDF (tous sont comptés).
const PASSAGES_MAX: usize = 50;
/// Caractères de contexte avant et après un passage trouvé.
const CONTEXTE_AVANT: usize = 60;
const CONTEXTE_APRES: usize = 90;
/// Texte gardé en mémoire au plus (octets) : au-delà, tout est oublié et relu à la demande.
const MEMOIRE_MAX: usize = 200_000_000;

/// Les PDF d'un dossier, rangés par chemin ; `en_plus` : il y en avait davantage, non donnés.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ListePdf {
    pub fichiers: Vec<String>,
    pub en_plus: bool,
}

/// Un passage trouvé : sa page (à partir de 0), le rang de l'occurrence dans la page (comme le
/// lecteur les compte : toutes, mots entiers ou non), et le texte autour, coupé ou non.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    pub page: usize,
    pub rang: usize,
    pub avant: String,
    pub texte: String,
    pub apres: String,
    pub debut_coupe: bool,
    pub fin_coupee: bool,
}

/// Ce que la recherche a trouvé dans un PDF.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrouvesPdf {
    pub pages: usize,
    /// Aucune page n'a de texte (un PDF numérisé) : rien n'y a été cherché.
    pub sans_texte: bool,
    /// Passages trouvés en tout ; les `PASSAGES_MAX` premiers sont donnés.
    pub nombre: usize,
    pub passages: Vec<Passage>,
}

/// Les PDF du dossier `dossier` (et de ses sous-dossiers si `sous_dossiers`), rangés par chemin
/// sans tenir compte des majuscules. Fichiers et dossiers cachés laissés de côté ; un lien vers un
/// dossier n'est pas suivi (pas de boucle).
pub fn lister(dossier: &str, sous_dossiers: bool) -> Result<ListePdf, Erreur> {
    let racine = Path::new(dossier);
    if !racine.is_dir() {
        return Err(Erreur::simple(format!(
            "« {dossier} » n'est pas un dossier."
        )));
    }
    std::fs::read_dir(racine).map_err(|erreur| {
        Erreur::simple(format!("Impossible d'ouvrir « {dossier} » : {erreur}"))
    })?;
    let mut fichiers = Vec::new();
    let mut en_plus = false;
    let mut a_ouvrir: Vec<PathBuf> = vec![racine.to_path_buf()];
    'dossiers: while let Some(courant) = a_ouvrir.pop() {
        // Un sous-dossier illisible (droits) est laissé de côté.
        let Ok(entrees) = std::fs::read_dir(&courant) else {
            continue;
        };
        for entree in entrees.flatten() {
            let nom = entree.file_name();
            let nom = nom.to_string_lossy();
            if nom.starts_with('.') || nom.starts_with("~$") {
                continue;
            }
            let Ok(sorte) = entree.file_type() else {
                continue;
            };
            let chemin = entree.path();
            if sorte.is_dir() {
                if sous_dossiers {
                    a_ouvrir.push(chemin);
                }
            } else if sorte.is_file()
                && chemin
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
            {
                if fichiers.len() == FICHIERS_MAX {
                    en_plus = true;
                    break 'dossiers;
                }
                fichiers.push(chemin.to_string_lossy().into_owned());
            }
        }
    }
    fichiers.sort_by_cached_key(|chemin| chemin.to_lowercase());
    Ok(ListePdf { fichiers, en_plus })
}

/// Un texte ramené à sa forme la plus simple, comme dans le lecteur : décomposé, sans accents,
/// apostrophes confondues, en minuscules, une seule espace entre les mots (aucune au début ni à la
/// fin). Rend aussi, pour chaque caractère obtenu, le rang du caractère d'origine.
fn normaliser(texte: &str) -> (Vec<char>, Vec<usize>) {
    let mut simple = Vec::with_capacity(texte.len());
    let mut origines = Vec::with_capacity(texte.len());
    let mut blanc: Option<usize> = None;
    for (rang, c) in texte.chars().enumerate() {
        if c.is_whitespace() || c == '\u{FEFF}' {
            blanc.get_or_insert(rang);
            continue;
        }
        if let Some(debut) = blanc.take()
            && !simple.is_empty()
        {
            simple.push(' ');
            origines.push(debut);
        }
        for d in std::iter::once(c).nfd() {
            if ('\u{0300}'..='\u{036F}').contains(&d) {
                continue;
            }
            let d = if matches!(d, '\u{2019}' | '\u{2018}' | '`') {
                '\''
            } else {
                d
            };
            for minuscule in d.to_lowercase() {
                simple.push(minuscule);
                origines.push(rang);
            }
        }
    }
    (simple, origines)
}

/// Les débuts des occurrences de `cherche` dans `texte`, de gauche à droite, sans chevauchement
/// (comme `compter` dans le lecteur).
fn occurrences(texte: &[char], cherche: &[char]) -> Vec<usize> {
    let mut debuts = Vec::new();
    if cherche.is_empty() {
        return debuts;
    }
    let mut i = 0;
    while i + cherche.len() <= texte.len() {
        if texte[i..i + cherche.len()] == *cherche {
            debuts.push(i);
            i += cherche.len();
        } else {
            i += 1;
        }
    }
    debuts
}

/// Le texte d'origine des caractères donnés, chaque suite de blancs (retours à la ligne,
/// tabulations des colonnes) ramenée à une espace, aux bords comme ailleurs : le contexte d'après
/// un passage reste séparé de lui.
fn propre(caracteres: &[char]) -> String {
    let mut texte = String::with_capacity(caracteres.len());
    let mut blanc = false;
    for &c in caracteres {
        if c.is_whitespace() {
            blanc = true;
        } else {
            if blanc {
                texte.push(' ');
            }
            blanc = false;
            texte.push(c);
        }
    }
    if blanc {
        texte.push(' ');
    }
    texte
}

/// Un passage trouvé, avec son contexte : celui d'avant commence au début d'un mot, celui d'après
/// finit à la fin d'un mot (sauf au début ou à la fin de la page).
fn passage(caracteres: &[char], page: usize, rang: usize, debut: usize, fin: usize) -> Passage {
    let mut avant = debut.saturating_sub(CONTEXTE_AVANT);
    if avant > 0 {
        while avant < debut && !caracteres[avant - 1].is_whitespace() {
            avant += 1;
        }
    }
    let mut apres = (fin + CONTEXTE_APRES).min(caracteres.len());
    if apres < caracteres.len() {
        while apres > fin && !caracteres[apres].is_whitespace() {
            apres -= 1;
        }
    }
    Passage {
        page,
        rang,
        avant: propre(&caracteres[avant..debut]).trim_start().to_string(),
        texte: propre(&caracteres[debut..fin]),
        apres: propre(&caracteres[fin..apres]).trim_end().to_string(),
        debut_coupe: avant > 0,
        fin_coupee: apres < caracteres.len(),
    }
}

/// Les passages d'une page où se trouve `cherche` (déjà simplifié) ; `entiers` : le passage n'est
/// ni précédé ni suivi d'une lettre ou d'un chiffre. Chacun garde son rang parmi toutes les
/// occurrences de la page.
fn passages_de_la_page(texte: &str, page: usize, cherche: &[char], entiers: bool) -> Vec<Passage> {
    let (simple, origines) = normaliser(texte);
    let caracteres: Vec<char> = texte.chars().collect();
    let lettre = |rang: Option<usize>| {
        rang.and_then(|rang| simple.get(rang))
            .is_some_and(|c| c.is_alphanumeric())
    };
    occurrences(&simple, cherche)
        .into_iter()
        .enumerate()
        .filter(|&(_, debut)| {
            !entiers || (!lettre(debut.checked_sub(1)) && !lettre(Some(debut + cherche.len())))
        })
        .map(|(rang, debut)| {
            let fin = origines[debut + cherche.len() - 1] + 1;
            passage(&caracteres, page, rang, origines[debut], fin)
        })
        .collect()
}

/// Le texte de chaque page d'un PDF lu une fois, et ce qui dit qu'il n'a pas changé depuis.
struct Lu {
    modifie: Option<SystemTime>,
    taille: u64,
    textes: Arc<Vec<String>>,
}

/// Les textes lus, et leur poids total (octets).
fn memoire() -> &'static Mutex<(HashMap<String, Lu>, usize)> {
    static MEMOIRE: OnceLock<Mutex<(HashMap<String, Lu>, usize)>> = OnceLock::new();
    MEMOIRE.get_or_init(|| Mutex::new((HashMap::new(), 0)))
}

/// Le texte de chaque page d'un PDF : celui gardé en mémoire s'il n'a pas changé depuis, sinon lu.
fn textes(chemin: &str) -> Result<Arc<Vec<String>>, Erreur> {
    let infos = std::fs::metadata(chemin)
        .map_err(|erreur| Erreur::simple(format!("Impossible de lire « {chemin} » : {erreur}")))?;
    let (modifie, taille) = (infos.modified().ok(), infos.len());
    {
        let gardes = memoire()
            .lock()
            .unwrap_or_else(|empoisonne| empoisonne.into_inner());
        if let Some(lu) = gardes.0.get(chemin)
            && lu.modifie == modifie
            && lu.taille == taille
        {
            return Ok(lu.textes.clone());
        }
    }
    let nom = Path::new(chemin).file_name().map_or_else(
        || chemin.to_string(),
        |nom| nom.to_string_lossy().into_owned(),
    );
    let octets = Arc::new(fichiers::lire(chemin, Nature::Pdf)?);
    // Lu d'abord par lopdf : message clair pour un PDF protégé par mot de passe ou abîmé.
    pdf::nombre_de_pages(&octets, &nom)?;
    let textes = Arc::new(texte::textes(octets, &nom)?);
    let poids: usize = textes.iter().map(String::len).sum();
    let mut gardes = memoire()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    let (lus, total) = &mut *gardes;
    if let Some(ancien) = lus.remove(chemin) {
        *total -= ancien.textes.iter().map(String::len).sum::<usize>();
    }
    if *total + poids > MEMOIRE_MAX {
        lus.clear();
        *total = 0;
    }
    lus.insert(
        chemin.to_string(),
        Lu {
            modifie,
            taille,
            textes: textes.clone(),
        },
    );
    *total += poids;
    Ok(textes)
}

/// Les passages du PDF `chemin` où se trouve `requete` ; `entiers` : mots entiers seulement.
pub fn chercher(chemin: &str, requete: &str, entiers: bool) -> Result<TrouvesPdf, Erreur> {
    let (cherche, _) = normaliser(requete);
    let textes = textes(chemin)?;
    let sans_texte = textes.iter().all(|texte| texte.trim().is_empty());
    let mut nombre = 0;
    let mut passages = Vec::new();
    for (page, texte) in textes.iter().enumerate() {
        let trouves = passages_de_la_page(texte, page, &cherche, entiers);
        nombre += trouves.len();
        let place = PASSAGES_MAX.saturating_sub(passages.len());
        passages.extend(trouves.into_iter().take(place));
    }
    Ok(TrouvesPdf {
        pages: textes.len(),
        sans_texte,
        nombre,
        passages,
    })
}

#[cfg(test)]
mod tests {
    use lopdf::Stream;

    use super::*;
    use crate::essais::{fichier_temporaire, pdf_herite, scan};

    /// Un PDF dont chaque page a les lignes données (Helvetica 12, une ligne tous les 16 points).
    fn pdf_pages(pages: &[&[&str]]) -> Vec<u8> {
        let mut document = pdf::charger(&pdf_herite(pages.len(), "x"), "p.pdf").unwrap();
        let ids = document.get_pages();
        for (rang, lignes) in pages.iter().enumerate() {
            let mut contenu = String::new();
            for (n, ligne) in lignes.iter().enumerate() {
                let y = 700 - 16 * n;
                contenu.push_str(&format!("BT /F1 12 Tf 1 0 0 1 72 {y} Tm ({ligne}) Tj ET\n"));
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

    #[test]
    fn simplifie_comme_le_lecteur() {
        let (simple, origines) = normaliser("  Net \u{E0}\n  PAYER\u{2019}s ");
        assert_eq!(simple.iter().collect::<String>(), "net a payer's");
        // Chaque caractère simplifié renvoie au sien ; l'espace, au premier blanc de sa suite.
        assert_eq!(origines[..5], [2, 3, 4, 5, 6]);
        let (lettre_et_accent, _) = normaliser("cre\u{301}e");
        assert_eq!(lettre_et_accent.iter().collect::<String>(), "cree");
        assert_eq!(occurrences(&['a', 'a', 'a', 'a'], &['a', 'a']), [0, 2]);
        assert!(occurrences(&['a'], &[]).is_empty());
    }

    #[test]
    fn trouve_les_passages_avec_leur_contexte_et_leur_rang() {
        let texte = "Le loyer mensuel est fix\u{E9} \u{E0} 850 000 FCFA.\nLoyer et charges : voir l'article 6.\tLOYERS impay\u{E9}s";
        let (cherche, _) = normaliser("loyer");
        let tous = passages_de_la_page(texte, 2, &cherche, false);
        assert_eq!(tous.len(), 3);
        assert_eq!(
            (tous[0].avant.as_str(), tous[0].texte.as_str()),
            ("Le ", "loyer")
        );
        assert_eq!(tous[1].texte, "Loyer");
        assert_eq!(tous[2].texte, "LOYER");
        assert_eq!(tous[2].apres, "S impay\u{E9}s");
        assert!(tous.iter().all(|passage| passage.page == 2));
        assert_eq!(tous.iter().map(|p| p.rang).collect::<Vec<_>>(), [0, 1, 2]);
        // Les blancs (retour à la ligne, tabulation) deviennent des espaces.
        assert!(tous[1].avant.ends_with("FCFA. "), "{:?}", tous[1]);
        // Mots entiers : « LOYERS » n'en est pas un ; le rang reste celui du lecteur.
        let entiers = passages_de_la_page(texte, 2, &cherche, true);
        assert_eq!(entiers.iter().map(|p| p.rang).collect::<Vec<_>>(), [0, 1]);
        // Une expression sur deux mots, accents et majuscules oubliés.
        let (expression, _) = normaliser("FIXÉ   a 850");
        let trouve = passages_de_la_page(texte, 0, &expression, false);
        assert_eq!(trouve.len(), 1);
        assert_eq!(trouve[0].texte, "fix\u{E9} \u{E0} 850");
    }

    #[test]
    fn coupe_le_contexte_a_la_limite_d_un_mot() {
        let mot = "abcdefghij ";
        let texte = format!("{}cible{}", mot.repeat(10), mot.repeat(15));
        let (cherche, _) = normaliser("cible");
        let passage = &passages_de_la_page(&texte, 0, &cherche, false)[0];
        assert!(passage.debut_coupe && passage.fin_coupee);
        assert!(passage.avant.starts_with("abcdefghij"), "{passage:?}");
        assert!(passage.apres.ends_with("abcdefghij"), "{passage:?}");
        assert!(passage.avant.chars().count() <= CONTEXTE_AVANT);
        let court = passages_de_la_page("une cible ici", 0, &cherche, false);
        assert!(!court[0].debut_coupe && !court[0].fin_coupee);
        assert_eq!(
            (court[0].avant.as_str(), court[0].apres.as_str()),
            ("une ", " ici")
        );
    }

    #[test]
    fn liste_les_pdf_du_dossier_et_de_ses_sous_dossiers() {
        let racine = std::env::temp_dir()
            .join("automat-pdf-tests")
            .join("recherche-liste");
        let _ = std::fs::remove_dir_all(&racine);
        let pdf = pdf_herite(1, "x");
        fichier_temporaire("recherche-liste", "b.pdf", &pdf);
        fichier_temporaire("recherche-liste", "A.PDF", &pdf);
        fichier_temporaire("recherche-liste", "notes.txt", b"rien");
        fichier_temporaire("recherche-liste", ".cache.pdf", &pdf);
        fichier_temporaire("recherche-liste/Archives", "c.pdf", &pdf);
        fichier_temporaire("recherche-liste/.cache", "d.pdf", &pdf);
        let dossier = racine.to_string_lossy();
        let noms = |liste: ListePdf| -> Vec<String> {
            liste
                .fichiers
                .iter()
                .map(|chemin| {
                    Path::new(chemin)
                        .strip_prefix(&racine)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/")
                })
                .collect()
        };
        assert_eq!(noms(lister(&dossier, false).unwrap()), ["A.PDF", "b.pdf"]);
        assert_eq!(
            noms(lister(&dossier, true).unwrap()),
            ["A.PDF", "Archives/c.pdf", "b.pdf"]
        );
        let erreur = lister(&racine.join("b.pdf").to_string_lossy(), true).unwrap_err();
        assert!(
            erreur.message.contains("n'est pas un dossier"),
            "{}",
            erreur.message
        );
    }

    #[test]
    fn cherche_dans_un_pdf_et_garde_son_texte_en_memoire() {
        let chemin = fichier_temporaire(
            "recherche-pdf",
            "bail.pdf",
            &pdf_pages(&[
                &["Contrat de bail", "Le loyer est de 850 000."],
                &["Article 4. Loyer", "Le loyer est revise chaque annee."],
            ]),
        );
        let trouves = chercher(&chemin, "loyer", false).unwrap();
        assert_eq!(
            (trouves.pages, trouves.nombre, trouves.sans_texte),
            (2, 3, false)
        );
        let places: Vec<(usize, usize)> =
            trouves.passages.iter().map(|p| (p.page, p.rang)).collect();
        assert_eq!(places, [(0, 0), (1, 0), (1, 1)]);
        // Le texte est gardé : la même lecture sert la recherche suivante.
        let premier = textes(&chemin).unwrap();
        assert!(Arc::ptr_eq(&premier, &textes(&chemin).unwrap()));
        assert_eq!(chercher(&chemin, "850 000", true).unwrap().nombre, 1);
        assert_eq!(chercher(&chemin, "inconnu", false).unwrap().nombre, 0);
        // Le fichier change : il est relu.
        std::fs::write(&chemin, pdf_pages(&[&["Un autre texte, sans le mot."]])).unwrap();
        assert_eq!(chercher(&chemin, "loyer", false).unwrap().nombre, 0);
        // Un scan n'a pas de texte ; un fichier qui n'est pas un PDF est refusé.
        let numerise = fichier_temporaire("recherche-pdf", "scan.pdf", &scan("Loyer"));
        let lu = chercher(&numerise, "loyer", false).unwrap();
        assert!(lu.sans_texte && lu.nombre == 0);
        let abime = fichier_temporaire("recherche-pdf", "abime.pdf", b"pas un PDF");
        assert!(chercher(&abime, "loyer", false).is_err());
    }
}
