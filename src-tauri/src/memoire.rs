//! Contenu des derniers PDF ouverts, gardé en mémoire : les vignettes d'un même fichier ne le
//! relisent pas sur le disque à chaque page. Un fichier modifié depuis est relu.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use crate::calques::Visibilite;
use crate::erreur::Erreur;
use crate::fichiers::{self, Nature};

/// Nombre de fichiers gardés en mémoire, du plus récent au plus ancien. Un PDF déverrouillé (ouvert
/// avec son mot de passe, dans un onglet du lecteur) passe après les autres : il n'est oublié
/// qu'au-delà du double, pour ne pas redemander son mot de passe en revenant à son onglet.
const FICHIERS_GARDES: usize = 8;

struct Entree {
    chemin: String,
    modifie: Option<SystemTime>,
    taille: u64,
    octets: Arc<Vec<u8>>,
    /// Contenu déchiffré avec le mot de passe donné dans le lecteur, jamais écrit sur le disque.
    deverrouille: bool,
    /// Contenu d'avant les retouches du lecteur (commentaires du PDF supprimés ou changés) : les
    /// retouches se refont toujours depuis lui, et il revient quand elles sont toutes défaites.
    origine: Option<Arc<Vec<u8>>>,
    /// Contenu lu, quand le texte de ses pages numérisées a été reconnu en mémoire (`reconnaitre`) :
    /// il revient quand l'onglet se ferme.
    avant_reconnaissance: Option<Arc<Vec<u8>>>,
    /// L'affichage des calques choisi dans le lecteur, et la copie qu'il donne du contenu actuel.
    calques: Option<CalquesChoisis>,
}

/// L'affichage des calques choisi dans le lecteur : la visibilité de chacun, et la copie du
/// contenu qui l'applique (faite pour un contenu donné : refaite si celui-ci change).
struct CalquesChoisis {
    choix: Vec<Visibilite>,
    copie: Option<Copie>,
}

/// La copie affichée d'un contenu : le contenu dont elle est faite, et elle.
struct Copie {
    pour: Arc<Vec<u8>>,
    octets: Arc<Vec<u8>>,
}

/// Ce qui fait la copie affichée : le contenu et la visibilité des calques choisie.
pub type Appliquer<'a> = &'a dyn Fn(&[u8], &[Visibilite]) -> Result<Vec<u8>, Erreur>;

fn entrees() -> &'static Mutex<Vec<Entree>> {
    static ENTREES: OnceLock<Mutex<Vec<Entree>>> = OnceLock::new();
    ENTREES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Contenu d'un PDF choisi par l'utilisateur (contrôlé comme une lecture ordinaire).
pub fn pdf(chemin: &str) -> Result<Arc<Vec<u8>>, Erreur> {
    let infos = std::fs::metadata(chemin)
        .map_err(|erreur| Erreur::simple(format!("Impossible de lire « {chemin} » : {erreur}")))?;
    let (modifie, taille) = (infos.modified().ok(), infos.len());
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    if let Some(position) = entrees
        .iter()
        .position(|e| e.chemin == chemin && e.modifie == modifie && e.taille == taille)
    {
        let entree = entrees.remove(position);
        let octets = entree.octets.clone();
        entrees.insert(0, entree);
        return Ok(octets);
    }
    let octets = Arc::new(fichiers::lire(chemin, Nature::Pdf)?);
    entrees.retain(|e| e.chemin != chemin);
    entrees.insert(
        0,
        Entree {
            chemin: chemin.to_string(),
            modifie,
            taille,
            octets: octets.clone(),
            deverrouille: false,
            origine: None,
            avant_reconnaissance: None,
            calques: None,
        },
    );
    limiter(&mut entrees);
    Ok(octets)
}

/// Oublie les fichiers en trop : les plus anciens PDF ordinaires d'abord (voir `FICHIERS_GARDES`) ;
/// un PDF retouché dans le lecteur passe, comme un PDF déverrouillé, après les autres.
fn limiter(entrees: &mut Vec<Entree>) {
    while entrees.len() > FICHIERS_GARDES {
        match entrees.iter().rposition(|e| {
            !e.deverrouille && e.origine.is_none() && e.avant_reconnaissance.is_none()
        }) {
            Some(position) => drop(entrees.remove(position)),
            None if entrees.len() > 2 * FICHIERS_GARDES => drop(entrees.pop()),
            None => break,
        }
    }
}

/// Déverrouille un PDF qui demande son mot de passe d'ouverture : son contenu déchiffré remplace,
/// en mémoire seulement, le contenu chiffré, et le lecteur le lit ensuite comme un PDF ordinaire.
/// Rien n'est écrit sur le disque. Un fichier modifié depuis, ou sorti de la mémoire
/// (`FICHIERS_GARDES`), est relu chiffré et redemande son mot de passe.
pub fn deverrouiller(chemin: &str, mot_de_passe: &str, nom: &str) -> Result<(), Erreur> {
    let lu = pdf(chemin)?;
    let deja = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner())
        .iter()
        .any(|e| e.chemin == chemin && e.deverrouille && Arc::ptr_eq(&e.octets, &lu));
    if deja {
        return Ok(());
    }
    let clair = Arc::new(crate::securite::deverrouiller(&lu, nom, mot_de_passe)?);
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    if let Some(entree) = entrees
        .iter_mut()
        .find(|e| e.chemin == chemin && Arc::ptr_eq(&e.octets, &lu))
    {
        entree.octets = clair;
        entree.deverrouille = true;
    }
    Ok(())
}

/// Oublie ce que le lecteur a fait d'un PDF quand son onglet se ferme : son contenu déchiffré
/// (comme à sa première ouverture, il redemandera son mot de passe), le texte reconnu de ses pages
/// numérisées et ses retouches.
pub fn reverrouiller(chemin: &str) {
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    entrees.retain(|e| !(e.chemin == chemin && e.deverrouille));
    for entree in entrees.iter_mut().filter(|e| e.chemin == chemin) {
        entree.calques = None;
        if let Some(lu) = entree.avant_reconnaissance.take() {
            entree.octets = lu;
            entree.origine = None;
        } else if let Some(origine) = entree.origine.take() {
            entree.octets = origine;
        }
    }
}

/// Le texte des pages numérisées d'un PDF, reconnu en mémoire seulement : `reconnaitre` reçoit son
/// contenu (sans les retouches du lecteur) et rend le même avec son texte. Ce contenu sert ensuite
/// de base : la recherche, la copie, Séparer par personne et les retouches le lisent (les retouches
/// en cours sont à refaire : le lecteur les renvoie). Rien n'est écrit sur le disque ; le contenu
/// lu revient quand l'onglet se ferme.
pub fn reconnaitre(
    chemin: &str,
    reconnaitre: impl FnOnce(Arc<Vec<u8>>) -> Result<Vec<u8>, Erreur>,
) -> Result<(), Erreur> {
    let base = origine(chemin)?;
    let avec_texte = Arc::new(reconnaitre(base.clone())?);
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    if let Some(entree) = entrees.iter_mut().find(|e| e.chemin == chemin) {
        entree.avant_reconnaissance.get_or_insert(base);
        if entree.origine.is_some() {
            entree.origine = Some(avec_texte.clone());
        }
        entree.octets = avec_texte;
    }
    Ok(())
}

/// Le contenu d'un PDF tel qu'il était avant les retouches du lecteur (sinon, tel quel).
pub fn origine(chemin: &str) -> Result<Arc<Vec<u8>>, Erreur> {
    let actuel = pdf(chemin)?;
    let entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    Ok(entrees
        .iter()
        .find(|e| e.chemin == chemin && Arc::ptr_eq(&e.octets, &actuel))
        .and_then(|e| e.origine.clone())
        .unwrap_or(actuel))
}

/// Choisit l'affichage des calques d'un PDF dans le lecteur (`None` : celui du PDF) : la copie
/// qui l'applique est faite tout de suite, pour le contenu actuel. Le contenu lui-même ne change
/// pas : les outils et les PDF enregistrés ne voient pas ce choix.
pub fn choisir_calques(
    chemin: &str,
    choix: Option<Vec<Visibilite>>,
    appliquer: Appliquer<'_>,
) -> Result<(), Erreur> {
    let actuel = pdf(chemin)?;
    let calques = match choix {
        Some(choix) => {
            let copie = Arc::new(appliquer(&actuel, &choix)?);
            Some(CalquesChoisis {
                choix,
                copie: Some(Copie {
                    pour: actuel.clone(),
                    octets: copie,
                }),
            })
        }
        None => None,
    };
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    if let Some(entree) = entrees
        .iter_mut()
        .find(|e| e.chemin == chemin && Arc::ptr_eq(&e.octets, &actuel))
    {
        entree.calques = calques;
    }
    Ok(())
}

/// Le contenu d'un PDF tel que le lecteur l'affiche : avec l'affichage des calques choisi (sa
/// copie, refaite par `appliquer` si le contenu a changé depuis : retouches, texte reconnu).
pub fn affiche(chemin: &str, appliquer: Appliquer<'_>) -> Result<Arc<Vec<u8>>, Erreur> {
    let actuel = pdf(chemin)?;
    let choix = {
        let entrees = entrees()
            .lock()
            .unwrap_or_else(|empoisonne| empoisonne.into_inner());
        let Some(calques) = entrees
            .iter()
            .find(|e| e.chemin == chemin && Arc::ptr_eq(&e.octets, &actuel))
            .and_then(|e| e.calques.as_ref())
        else {
            return Ok(actuel);
        };
        if let Some(copie) = &calques.copie
            && Arc::ptr_eq(&copie.pour, &actuel)
        {
            return Ok(copie.octets.clone());
        }
        calques.choix.clone()
    };
    let copie = Arc::new(appliquer(&actuel, &choix)?);
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    if let Some(calques) = entrees
        .iter_mut()
        .find(|e| e.chemin == chemin && Arc::ptr_eq(&e.octets, &actuel))
        .and_then(|e| e.calques.as_mut())
        && calques.choix == choix
    {
        calques.copie = Some(Copie {
            pour: actuel,
            octets: copie.clone(),
        });
    }
    Ok(copie)
}

/// Retouche, en mémoire seulement, le contenu d'un PDF : `retoucher` reçoit son contenu
/// d'origine et rend le contenu retouché, ou rien quand il n'y a plus de retouche (l'origine
/// revient). Rien n'est écrit sur le disque.
pub fn retoucher(
    chemin: &str,
    retoucher: impl FnOnce(&[u8]) -> Result<Option<Vec<u8>>, Erreur>,
) -> Result<(), Erreur> {
    let origine = origine(chemin)?;
    let retouche = retoucher(&origine)?;
    let mut entrees = entrees()
        .lock()
        .unwrap_or_else(|empoisonne| empoisonne.into_inner());
    if let Some(entree) = entrees.iter_mut().find(|e| e.chemin == chemin) {
        match retouche {
            Some(octets) => {
                entree.origine.get_or_insert(origine);
                entree.octets = Arc::new(octets);
            }
            None => {
                if let Some(origine) = entree.origine.take() {
                    entree.octets = origine;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::erreur::MOT_DE_PASSE;
    use crate::essais::pdf_herite;
    use crate::securite::{OptionsProtection, proteger};

    #[test]
    fn deverrouille_en_memoire_un_pdf_protege_par_un_mot_de_passe() {
        let document = lopdf::Document::load_mem(&pdf_herite(2, "Confidentiel")).unwrap();
        let options = OptionsProtection {
            mot_de_passe: "Mars 2026".into(),
            proprietaire: String::new(),
            impression: true,
            copie: true,
            modification: true,
        };
        let protege = proteger(document, &options).unwrap();
        let dossier =
            std::env::temp_dir().join(format!("automat-pdf-memoire-{}", std::process::id()));
        std::fs::create_dir_all(&dossier).unwrap();
        let fichier = dossier.join("Bulletin protégé.pdf");
        std::fs::write(&fichier, &protege).unwrap();
        let chemin = fichier.to_str().unwrap();
        let nom = "Bulletin protégé.pdf";

        // Sans son mot de passe, le lecteur ne l'ouvre pas, et l'interface sait pourquoi.
        let erreur = crate::rendu::ouvrir(pdf(chemin).unwrap(), nom)
            .err()
            .unwrap();
        assert_eq!(erreur.motif, Some(MOT_DE_PASSE));

        assert_eq!(
            deverrouiller(chemin, "faux", nom).unwrap_err().message,
            "Mot de passe incorrect."
        );
        deverrouiller(chemin, "Mars 2026", nom).unwrap();
        assert_eq!(
            crate::rendu::ouvrir(pdf(chemin).unwrap(), nom)
                .unwrap()
                .pages()
                .len(),
            2
        );
        deverrouiller(chemin, "Mars 2026", nom).unwrap();
        // Son onglet fermé : il redemande son mot de passe.
        reverrouiller(chemin);
        assert_eq!(
            crate::rendu::ouvrir(pdf(chemin).unwrap(), nom)
                .err()
                .unwrap()
                .motif,
            Some(MOT_DE_PASSE)
        );
        // Le fichier, lui, reste protégé.
        assert_eq!(std::fs::read(chemin).unwrap(), protege);
        std::fs::remove_dir_all(&dossier).ok();
    }

    #[test]
    fn retouche_en_memoire_puis_revient_a_l_origine() {
        let chemin =
            crate::essais::fichier_temporaire("memoire-retouches", "Reçu.pdf", b"%PDF origine");
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF origine");
        retoucher(&chemin, |origine| {
            assert_eq!(origine, b"%PDF origine");
            Ok(Some(b"%PDF retouche 1".to_vec()))
        })
        .unwrap();
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF retouche 1");
        // Une nouvelle retouche repart de l'origine, pas de la précédente.
        retoucher(&chemin, |origine| {
            assert_eq!(origine, b"%PDF origine");
            Ok(Some(b"%PDF retouche 2".to_vec()))
        })
        .unwrap();
        assert_eq!(origine(&chemin).unwrap().as_slice(), b"%PDF origine");
        // Plus de retouche : l'origine revient ; l'onglet fermé l'efface aussi.
        retoucher(&chemin, |_| Ok(None)).unwrap();
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF origine");
        retoucher(&chemin, |_| Ok(Some(b"%PDF retouche 3".to_vec()))).unwrap();
        reverrouiller(&chemin);
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF origine");
        // Le fichier, lui, n'a jamais changé.
        assert_eq!(std::fs::read(&chemin).unwrap(), b"%PDF origine");
    }

    #[test]
    fn affiche_les_calques_choisis_sans_changer_le_contenu() {
        let chemin = crate::essais::fichier_temporaire("memoire-calques", "Plan.pdf", b"%PDF plan");
        let appliquer: Appliquer<'_> =
            &|octets, choix| Ok([octets, format!(" sans {}", choix.len()).as_bytes()].concat());
        let masquer = || {
            Some(vec![Visibilite {
                repere: "4 0".into(),
                visible: false,
            }])
        };
        assert_eq!(
            affiche(&chemin, appliquer).unwrap().as_slice(),
            b"%PDF plan"
        );
        choisir_calques(&chemin, masquer(), appliquer).unwrap();
        assert_eq!(
            affiche(&chemin, appliquer).unwrap().as_slice(),
            b"%PDF plan sans 1"
        );
        // Le contenu, lui, ne change pas : les outils et les PDF enregistrés ne voient pas le choix.
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF plan");
        // Une retouche : la copie affichée est refaite depuis le contenu retouché.
        retoucher(&chemin, |_| Ok(Some(b"%PDF retouche".to_vec()))).unwrap();
        assert_eq!(
            affiche(&chemin, appliquer).unwrap().as_slice(),
            b"%PDF retouche sans 1"
        );
        // Retour à l'affichage du PDF ; l'onglet fermé oublie aussi le choix.
        choisir_calques(&chemin, None, appliquer).unwrap();
        assert_eq!(
            affiche(&chemin, appliquer).unwrap().as_slice(),
            b"%PDF retouche"
        );
        choisir_calques(&chemin, masquer(), appliquer).unwrap();
        reverrouiller(&chemin);
        assert_eq!(
            affiche(&chemin, appliquer).unwrap().as_slice(),
            b"%PDF plan"
        );
    }

    #[test]
    fn reconnait_le_texte_en_memoire_puis_rend_le_fichier_a_la_fermeture() {
        let chemin =
            crate::essais::fichier_temporaire("memoire-reconnaissance", "Scan.pdf", b"%PDF scan");
        reconnaitre(&chemin, |lu| {
            assert_eq!(lu.as_slice(), b"%PDF scan");
            Ok(b"%PDF scan avec texte".to_vec())
        })
        .unwrap();
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF scan avec texte");
        // Les retouches repartent du contenu avec texte ; défaites, il revient.
        retoucher(&chemin, |base| {
            assert_eq!(base, b"%PDF scan avec texte");
            Ok(Some(b"%PDF avec texte et retouche".to_vec()))
        })
        .unwrap();
        assert_eq!(
            origine(&chemin).unwrap().as_slice(),
            b"%PDF scan avec texte"
        );
        retoucher(&chemin, |_| Ok(None)).unwrap();
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF scan avec texte");
        // L'onglet fermé : le contenu lu revient. Le fichier n'a jamais changé.
        reverrouiller(&chemin);
        assert_eq!(pdf(&chemin).unwrap().as_slice(), b"%PDF scan");
        assert_eq!(std::fs::read(&chemin).unwrap(), b"%PDF scan");
    }

    #[test]
    fn garde_les_pdf_deverrouilles_plus_longtemps_que_les_autres() {
        let entree = |chemin: String, deverrouille: bool| Entree {
            chemin,
            modifie: None,
            taille: 0,
            octets: Arc::new(Vec::new()),
            deverrouille,
            origine: None,
            avant_reconnaissance: None,
            calques: None,
        };
        // Le PDF déverrouillé est le plus ancien : les PDF ordinaires les plus anciens partent avant lui.
        let mut entrees: Vec<Entree> = (0..9)
            .map(|i| entree(format!("ordinaire {i}"), false))
            .collect();
        entrees.push(entree("protégé".into(), true));
        limiter(&mut entrees);
        let gardes: Vec<&str> = entrees.iter().map(|e| e.chemin.as_str()).collect();
        assert_eq!(gardes.len(), FICHIERS_GARDES);
        assert_eq!(gardes[0], "ordinaire 0");
        assert_eq!(gardes.last(), Some(&"protégé"));
        // Seulement des PDF déverrouillés : gardés jusqu'au double, les plus récents.
        let mut entrees: Vec<Entree> = (0..20)
            .map(|i| entree(format!("protégé {i}"), true))
            .collect();
        limiter(&mut entrees);
        assert_eq!(entrees.len(), 2 * FICHIERS_GARDES);
        assert_eq!(entrees.last().unwrap().chemin, "protégé 15");
    }
}
