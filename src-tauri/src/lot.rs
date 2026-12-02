//! Traitement par lot (1.0.0) : le même travail sur plusieurs PDF, choisis un à un ou pris dans un
//! dossier : compresser, protéger par un mot de passe ou le retirer, numéroter et marquer, archiver
//! en PDF/A. Chaque PDF est écrit dans le dossier choisi sous son nom suivi de celui du travail
//! (« Contrat - compressé.pdf »), sans rien écraser ; celui qui échoue n'arrête pas les autres. Les
//! numéros Bates se suivent d'un PDF au suivant. Chaque lot passe par `volume::autorise`.

use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::compression::{self, ReglagesCompression};
use crate::erreur::{Echec, Erreur};
use crate::fichiers::{self, Nature};
use crate::marques::{self, OptionsMarques};
use crate::office::Conversions;
use crate::operations::{image_du_filigrane, nom_de, sans_extension};
use crate::pdfa::{self, Examen, OptionsPdfa};
use crate::securite::{self, OptionsProtection};
use crate::{pdf, volume};

/// L'avancement d'un lot : PDF faits, PDF en tout.
pub type Avancement<'a> = &'a dyn Fn(usize, usize);

/// Le travail `travail` sur chaque PDF de `fichiers` : il reçoit le nom du PDF, son contenu et le
/// fichier à écrire dans `dossier` (« nom<suffixe>.pdf », sans rien écraser), et rend ce qu'il faut
/// en dire. Un PDF qui échoue est noté, et le suivant commence.
fn par_lot<T>(
    operation: &str,
    fichiers: &[String],
    dossier: &str,
    suffixe: &str,
    avancement: Avancement,
    mut travail: impl FnMut(&str, Vec<u8>, &str) -> Result<T, Erreur>,
) -> Result<(Conversions, Vec<(usize, T)>), Erreur> {
    volume::autorise(operation, fichiers.len())?;
    std::fs::create_dir_all(dossier).map_err(|erreur| {
        Erreur::simple(format!("Impossible d'écrire dans « {dossier} » : {erreur}"))
    })?;
    let cibles = fichiers::cibles(fichiers, Path::new(dossier), suffixe);
    let mut conversions = Conversions::default();
    let mut details = Vec::new();
    for (rang, (source, cible)) in fichiers.iter().zip(cibles).enumerate() {
        avancement(rang, fichiers.len());
        let cible = cible.to_string_lossy().into_owned();
        let fait = fichiers::lire(source, Nature::Pdf)
            .and_then(|octets| travail(&nom_de(source), octets, &cible));
        match fait {
            Ok(detail) => {
                conversions.crees.push(cible);
                details.push((rang, detail));
            }
            Err(erreur) => conversions.echecs.push(Echec {
                rang,
                message: erreur.message,
            }),
        }
    }
    avancement(fichiers.len(), fichiers.len());
    Ok((conversions, details))
}

/// Horodate chaque PDF (« … - horodaté.pdf ») ; `valider` : avec la validation à long terme de
/// l'horodatage.
pub fn horodater(
    fichiers: &[String],
    valider: bool,
    dossier: &str,
    avancement: Avancement,
) -> Result<Conversions, Erreur> {
    horodater_avec(
        fichiers,
        valider,
        dossier,
        avancement,
        crate::ltv::Services::internet(),
    )
}

fn horodater_avec(
    fichiers: &[String],
    valider: bool,
    dossier: &str,
    avancement: Avancement,
    services: crate::ltv::Services<'_>,
) -> Result<Conversions, Erreur> {
    let maintenant = crate::signer::maintenant();
    let (conversions, _) = par_lot(
        "Horodater",
        fichiers,
        dossier,
        " - horodaté",
        avancement,
        |nom, octets, cible| {
            let horodate =
                crate::ltv::horodater_octets(&octets, nom, valider, services, maintenant)?;
            fichiers::enregistrer(cible, &horodate)
        },
    )?;
    Ok(conversions)
}

/// Signe chaque PDF avec le même certificat, de la même façon (« … - signé.pdf », ou « … -
/// certifié.pdf ») : à la même place, ou dans le champ de signature de même nom (des bulletins de
/// paie, des attestations).
pub fn signer(
    fichiers: &[String],
    certificat: &crate::signer::CertificatChoisi,
    options: &crate::signer::OptionsSignature,
    dossier: &str,
    avancement: Avancement,
) -> Result<Conversions, Erreur> {
    let signataire = crate::signer::charger(certificat)?;
    let (conversions, _) = par_lot(
        "Signer avec un certificat",
        fichiers,
        dossier,
        if options.certification.is_some() {
            " - certifié"
        } else {
            " - signé"
        },
        avancement,
        |nom, octets, cible| {
            let signe = crate::signer::signer_avec(&octets, nom, &signataire, options)?;
            fichiers::enregistrer(cible, &signe)
        },
    )?;
    Ok(conversions)
}

/// Ce qu'a fait la compression d'un lot : les PDF écrits, ceux en échec, et la taille des PDF
/// compressés, avant et après (octets).
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotCompression {
    pub crees: Vec<String>,
    pub echecs: Vec<Echec>,
    pub avant: u64,
    pub apres: u64,
}

/// Compresse chaque PDF au niveau choisi (« … - compressé.pdf »).
pub fn compresser(
    fichiers: &[String],
    reglages: ReglagesCompression,
    dossier: &str,
    avancement: Avancement,
) -> Result<LotCompression, Erreur> {
    let (conversions, tailles) = par_lot(
        "Compresser",
        fichiers,
        dossier,
        " - compressé",
        avancement,
        |nom, octets, cible| {
            let (ecrit, bilan) = compression::compresser(&octets, nom, reglages)?;
            fichiers::enregistrer(cible, &ecrit)?;
            Ok((bilan.avant, bilan.apres))
        },
    )?;
    Ok(LotCompression {
        crees: conversions.crees,
        echecs: conversions.echecs,
        avant: tailles.iter().map(|(_, (avant, _))| avant).sum(),
        apres: tailles.iter().map(|(_, (_, apres))| apres).sum(),
    })
}

/// Protège chaque PDF par le même mot de passe, avec les mêmes droits (« … - protégé.pdf »).
pub fn proteger(
    fichiers: &[String],
    options: &OptionsProtection,
    dossier: &str,
    avancement: Avancement,
) -> Result<Conversions, Erreur> {
    if options.mot_de_passe.is_empty() {
        return Err(Erreur::simple("Choisissez un mot de passe."));
    }
    let (conversions, _) = par_lot(
        "Mot de passe",
        fichiers,
        dossier,
        " - protégé",
        avancement,
        |nom, octets, cible| {
            let document = pdf::charger(&octets, nom)?;
            fichiers::enregistrer(cible, &securite::proteger(document, options)?)
        },
    )?;
    Ok(conversions)
}

/// Retire le mot de passe de chaque PDF qui s'ouvre avec `mot_de_passe` (« … - sans mot de
/// passe.pdf ») ; un autre mot de passe, ou un PDF qui n'en a pas, est noté.
pub fn deverrouiller(
    fichiers: &[String],
    mot_de_passe: &str,
    dossier: &str,
    avancement: Avancement,
) -> Result<Conversions, Erreur> {
    let (conversions, _) = par_lot(
        "Mot de passe",
        fichiers,
        dossier,
        " - sans mot de passe",
        avancement,
        |nom, octets, cible| {
            fichiers::enregistrer(cible, &securite::deverrouiller(&octets, nom, mot_de_passe)?)
        },
    )?;
    Ok(conversions)
}

/// Les pages à marquer dans chaque PDF d'un lot, qui n'ont pas tous le même nombre de pages.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "sorte", rename_all = "kebab-case")]
pub enum ReglePages {
    Toutes,
    SaufPremiere,
    /// « 1-3, 5, 8- » : les pages de chaque PDF qui s'y trouvent.
    Plages {
        texte: String,
    },
}

impl ReglePages {
    /// Les pages (à partir de 0) d'un PDF de `nombre` pages ; vide : toutes.
    pub(crate) fn pages(&self, nombre: usize) -> Result<Vec<usize>, Erreur> {
        match self {
            ReglePages::Toutes => Ok(Vec::new()),
            ReglePages::SaufPremiere if nombre > 1 => Ok((1..nombre).collect()),
            ReglePages::SaufPremiere => Err(Erreur::simple(
                "Ce PDF n'a qu'une page : rien à marquer après la première.",
            )),
            ReglePages::Plages { texte } => plages(texte, nombre),
        }
    }
}

/// Les pages (à partir de 0) écrites « 1-3, 5, 8- » (« 8- » : jusqu'à la dernière, « -3 » : depuis
/// la première), celles de ce PDF seulement, dans l'ordre du document ; aucune : refusé.
fn plages(texte: &str, nombre: usize) -> Result<Vec<usize>, Erreur> {
    let mut pages = Vec::new();
    for morceau in texte
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|morceau| !morceau.is_empty())
    {
        let lire = |nombre: &str| nombre.parse::<usize>().ok();
        let (debut, fin) = match morceau.split_once('-') {
            Some((debut, fin)) => (
                if debut.is_empty() {
                    Some(1)
                } else {
                    lire(debut)
                },
                if fin.is_empty() {
                    Some(nombre)
                } else {
                    lire(fin)
                },
            ),
            None => (lire(morceau), lire(morceau)),
        };
        let (Some(debut), Some(fin)) = (debut, fin) else {
            return Err(Erreur::simple(format!(
                "« {morceau} » n'est pas un numéro de page ni une plage (ex. 2-5)."
            )));
        };
        pages.extend((debut.max(1)..=fin.min(nombre)).map(|page| page - 1));
    }
    pages.sort_unstable();
    pages.dedup();
    if pages.is_empty() {
        let s = if nombre > 1 { "s" } else { "" };
        return Err(Erreur::simple(format!(
            "Aucune des pages choisies n'est dans ce PDF ({nombre} page{s})."
        )));
    }
    Ok(pages)
}

/// Ce qu'a fait la numérotation d'un lot : les PDF écrits, ceux en échec, et le premier et le
/// dernier numéro Bates posés (aucun sans numérotation Bates, ou sans PDF écrit).
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotMarques {
    pub crees: Vec<String>,
    pub echecs: Vec<Echec>,
    pub bates: Option<(u32, u32)>,
}

/// En-tête, pied de page, tampon ou filigrane sur chaque PDF (« … - marqué.pdf »), sur les pages
/// que donne `regle` ; {{Page}} et {{Total}} recommencent à chaque PDF, les numéros Bates se
/// suivent d'un PDF au suivant (un PDF en échec n'en prend aucun).
pub fn marquer(
    fichiers: &[String],
    options: &OptionsMarques,
    regle: &ReglePages,
    dossier: &str,
    avancement: Avancement,
) -> Result<LotMarques, Erreur> {
    let image = image_du_filigrane(options)?;
    let mut options = options.clone();
    let premier_bates = options
        .en_tete
        .as_ref()
        .and_then(|en_tete| en_tete.bates.as_ref())
        .map(|bates| bates.premier);
    let mut suivant = premier_bates.unwrap_or(1);
    let (conversions, _) = par_lot(
        "Numéros et filigrane",
        fichiers,
        dossier,
        " - marqué",
        avancement,
        |nom, octets, cible| {
            let mut document = pdf::charger(&octets, nom)?;
            let nombre = document.get_pages().len();
            options.pages = regle.pages(nombre)?;
            if let Some(bates) = options
                .en_tete
                .as_mut()
                .and_then(|en_tete| en_tete.bates.as_mut())
            {
                bates.premier = suivant;
            }
            marques::marquer(&mut document, &options, sans_extension(nom), image.clone())?;
            fichiers::enregistrer(cible, &pdf::ecrire(document)?)?;
            let marquees = if options.pages.is_empty() {
                nombre
            } else {
                options.pages.len()
            };
            suivant = suivant.saturating_add(u32::try_from(marquees).unwrap_or(u32::MAX));
            Ok(())
        },
    )?;
    let bates = premier_bates
        .filter(|&premier| suivant > premier)
        .map(|premier| (premier, suivant - 1));
    Ok(LotMarques {
        crees: conversions.crees,
        echecs: conversions.echecs,
        bates,
    })
}

/// Ce que l'archivage a changé dans un PDF du lot (son rang dans la liste).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamenLot {
    pub rang: usize,
    pub examen: Examen,
}

/// Ce qu'a fait l'archivage d'un lot : les PDF écrits, ceux en échec, et ce qui a changé dans
/// chacun (pages passées en image, signature qui ne vaut plus…).
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotPdfa {
    pub crees: Vec<String>,
    pub echecs: Vec<Echec>,
    pub examens: Vec<ExamenLot>,
}

/// Une copie de chaque PDF au format PDF/A (« … - PDF-A.pdf »).
pub fn pdfa(
    fichiers: &[String],
    options: OptionsPdfa,
    dossier: &str,
    avancement: Avancement,
) -> Result<LotPdfa, Erreur> {
    let (conversions, examens) = par_lot(
        "Archiver en PDF/A",
        fichiers,
        dossier,
        " - PDF-A",
        avancement,
        |nom, octets, cible| {
            let (ecrit, examen) = pdfa::convertir(Arc::new(octets), nom, options)?;
            fichiers::enregistrer(cible, &ecrit)?;
            Ok(examen)
        },
    )?;
    Ok(LotPdfa {
        crees: conversions.crees,
        echecs: conversions.echecs,
        examens: examens
            .into_iter()
            .map(|(rang, examen)| ExamenLot { rang, examen })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;

    use super::*;
    use crate::essais::{fichier_temporaire, pdf_herite};
    use crate::marques::{OptionsBates, OptionsEnTete, Position, ZoneTexte};

    /// Un dossier de test vide.
    fn dossier(nom: &str) -> PathBuf {
        let dossier = std::env::temp_dir().join("automat-pdf-tests").join(nom);
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        dossier
    }

    fn noms(chemins: &[String]) -> Vec<String> {
        chemins.iter().map(|chemin| nom_de(chemin)).collect()
    }

    /// Le texte de chaque page d'un PDF écrit.
    fn textes(chemin: &str) -> Vec<String> {
        crate::texte::textes(Arc::new(std::fs::read(chemin).unwrap()), "lu.pdf").unwrap()
    }

    #[test]
    fn traite_chaque_pdf_sans_rien_ecraser_et_note_ceux_qui_echouent() {
        let sortie = dossier("lot-noms");
        let sources = [
            fichier_temporaire("lot-noms-a", "Contrat.pdf", &pdf_herite(2, "A")),
            fichier_temporaire("lot-noms-b", "Contrat.pdf", &pdf_herite(1, "B")),
            fichier_temporaire("lot-noms-a", "abime.pdf", b"pas un PDF"),
            fichier_temporaire("lot-noms-a", "Devis.pdf", &pdf_herite(1, "C")),
        ];
        // Un fichier du même nom est déjà dans le dossier de sortie : il reste tel quel.
        std::fs::write(sortie.join("Contrat - compressé.pdf"), b"ancien").unwrap();
        let etapes = RefCell::new(Vec::new());
        let lot = compresser(
            &sources,
            crate::compression::Niveau::Moyenne.reglages(),
            &sortie.to_string_lossy(),
            &|fait, total| etapes.borrow_mut().push((fait, total)),
        )
        .unwrap();
        assert_eq!(
            noms(&lot.crees),
            [
                "Contrat - compressé (2).pdf",
                "Contrat - compressé (3).pdf",
                "Devis - compressé.pdf"
            ]
        );
        assert_eq!(lot.echecs.len(), 1);
        assert_eq!(lot.echecs[0].rang, 2);
        assert_eq!(
            std::fs::read(sortie.join("Contrat - compressé.pdf")).unwrap(),
            b"ancien"
        );
        assert_eq!(*etapes.borrow(), [(0, 4), (1, 4), (2, 4), (3, 4), (4, 4)]);
        assert!(lot.avant > 0 && lot.apres > 0);
        assert!(lot.crees.iter().all(|chemin| Path::new(chemin).exists()));
    }

    #[test]
    fn protege_puis_retire_le_mot_de_passe_de_plusieurs_pdf() {
        let sortie = dossier("lot-mot-de-passe");
        let sources = [
            fichier_temporaire("lot-mdp", "Bulletin 1.pdf", &pdf_herite(1, "Un")),
            fichier_temporaire("lot-mdp", "Bulletin 2.pdf", &pdf_herite(1, "Deux")),
        ];
        let options = OptionsProtection {
            mot_de_passe: "octobre".into(),
            proprietaire: String::new(),
            impression: true,
            copie: false,
            modification: false,
        };
        let protege = proteger(&sources, &options, &sortie.to_string_lossy(), &|_, _| {}).unwrap();
        assert_eq!(protege.crees.len(), 2);
        // Le bon mot de passe libère les deux ; un mauvais, aucun ; un PDF sans mot de passe est noté.
        let libres = dossier("lot-mot-de-passe-libres");
        let mut a_liberer = protege.crees.clone();
        a_liberer.push(sources[0].clone());
        let fait =
            deverrouiller(&a_liberer, "octobre", &libres.to_string_lossy(), &|_, _| {}).unwrap();
        assert_eq!(
            noms(&fait.crees),
            [
                "Bulletin 1 - protégé - sans mot de passe.pdf",
                "Bulletin 2 - protégé - sans mot de passe.pdf"
            ]
        );
        assert_eq!(fait.echecs.len(), 1);
        assert!(
            fait.echecs[0].message.contains("n'est pas protégé"),
            "{:?}",
            fait.echecs
        );
        let refus = deverrouiller(
            &protege.crees,
            "mars",
            &libres.to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert!(refus.crees.is_empty());
        assert!(
            refus
                .echecs
                .iter()
                .all(|echec| echec.message == "Mot de passe incorrect.")
        );
        let vide = OptionsProtection {
            mot_de_passe: String::new(),
            ..options
        };
        assert!(proteger(&sources, &vide, &sortie.to_string_lossy(), &|_, _| {}).is_err());
    }

    #[test]
    fn horodate_plusieurs_pdf_et_note_ceux_qui_echouent() {
        use crate::essais::{CleEssai, Identite, jeton_horodatage};
        use crate::signatures::{Sorte, signatures};
        let sortie = dossier("lot-horodater");
        let racine = Identite::autorite(CleEssai::p256("racine horodatage lot"), "Racine d'essai");
        let autorite = Identite::emise_par(
            &racine,
            CleEssai::p256("horodatage lot"),
            "Horodatage d'essai",
            None,
            9,
        );
        let horodater =
            |morceaux: &[&[u8]]| Ok(jeton_horodatage(&autorite, morceaux, 1_796_000_000));
        let telecharger = |_: &str, _: Option<&[u8]>| -> Result<Vec<u8>, String> {
            Err("pas d'Internet dans cet essai".into())
        };
        let services = crate::ltv::Services {
            telecharger: &telecharger,
            horodater: &horodater,
        };
        let sources = [
            fichier_temporaire("lot-horodater", "Devis.pdf", &pdf_herite(1, "Devis")),
            fichier_temporaire("lot-horodater", "abime.pdf", b"pas un PDF"),
            fichier_temporaire("lot-horodater", "Plan.pdf", &pdf_herite(2, "Plan")),
        ];
        let lot = horodater_avec(
            &sources,
            false,
            &sortie.to_string_lossy(),
            &|_, _| {},
            services,
        )
        .unwrap();
        assert_eq!(
            noms(&lot.crees),
            ["Devis - horodaté.pdf", "Plan - horodaté.pdf"]
        );
        assert_eq!(lot.echecs.len(), 1);
        for chemin in &lot.crees {
            let lues = signatures(&std::fs::read(chemin).unwrap(), "lu.pdf");
            assert_eq!(lues.len(), 1);
            assert_eq!(lues[0].sorte, Sorte::Horodatage);
            assert!(lues[0].entiere);
        }
        // Avec la validation à long terme, l'autorité d'essai (sa racine introuvable, sans adresse)
        // ne peut pas être validée : chaque PDF le dit, rien n'est écrit pour lui.
        let valides = dossier("lot-horodater-valides");
        let lot = horodater_avec(
            &sources[..1],
            true,
            &valides.to_string_lossy(),
            &|_, _| {},
            services,
        )
        .unwrap();
        assert!(lot.crees.is_empty());
        assert!(
            lot.echecs[0].message.contains("validation à long terme"),
            "{:?}",
            lot.echecs
        );
    }

    #[test]
    fn certifie_plusieurs_pdf_et_refuse_ceux_deja_signes() {
        use crate::signatures::{Sorte, signatures};
        use crate::signer::{CertificatChoisi, OptionsSignature};
        let sortie = dossier("lot-certifier");
        let certificat = CertificatChoisi::Fichier {
            chemin: format!(
                "{}/essais/certificats/rsa-chaine-3des.p12",
                env!("CARGO_MANIFEST_DIR")
            ),
            mot_de_passe: "Essai 2026".into(),
        };
        let mut options = OptionsSignature {
            motif: "Version définitive".into(),
            ..OptionsSignature::default()
        };
        // D'abord signé sans certifier : « … - signé.pdf ».
        let source = fichier_temporaire("lot-certifier", "Bulletin 1.pdf", &pdf_herite(1, "Un"));
        let signe = signer(
            std::slice::from_ref(&source),
            &certificat,
            &options,
            &sortie.to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(noms(&signe.crees), ["Bulletin 1 - signé.pdf"]);
        // Puis certifié : le PDF déjà signé ne peut plus l'être, l'autre l'est.
        options.certification = Some(2);
        let sources = [
            fichier_temporaire("lot-certifier", "Bulletin 2.pdf", &pdf_herite(1, "Deux")),
            signe.crees[0].clone(),
        ];
        let lot = signer(
            &sources,
            &certificat,
            &options,
            &sortie.to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(noms(&lot.crees), ["Bulletin 2 - certifié.pdf"]);
        assert_eq!(lot.echecs.len(), 1);
        assert!(
            lot.echecs[0].message.contains("déjà une signature"),
            "{:?}",
            lot.echecs
        );
        let lues = signatures(&std::fs::read(&lot.crees[0]).unwrap(), "lu.pdf");
        assert_eq!(lues.len(), 1);
        assert_eq!(lues[0].sorte, Sorte::Certification);
        assert_eq!(lues[0].permissions, Some(2));
    }

    #[test]
    fn les_numeros_bates_se_suivent_d_un_pdf_au_suivant() {
        let sortie = dossier("lot-bates");
        let sources = [
            fichier_temporaire("lot-bates-sources", "Pièce 1.pdf", &pdf_herite(2, "Texte")),
            fichier_temporaire("lot-bates-sources", "abime.pdf", b"pas un PDF"),
            fichier_temporaire("lot-bates-sources", "Pièce 2.pdf", &pdf_herite(3, "Texte")),
        ];
        let options = OptionsMarques {
            en_tete: Some(OptionsEnTete {
                zones: vec![
                    ZoneTexte {
                        position: Position::BasDroite,
                        texte: "{{Bates}}".into(),
                    },
                    ZoneTexte {
                        position: Position::HautGauche,
                        texte: "{{Fichier}} {{Page}}/{{Total}}".into(),
                    },
                ],
                taille: 9.0,
                premier: 1,
                marge_mm: 10.0,
                date: "30/11/2026".into(),
                bates: Some(OptionsBates {
                    prefixe: "DOSSIER-".into(),
                    chiffres: 6,
                    suffixe: String::new(),
                    premier: 41,
                }),
            }),
            tampon: None,
            pages: vec![99],
        };
        let lot = marquer(
            &sources,
            &options,
            &ReglePages::Toutes,
            &sortie.to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(lot.crees.len(), 2);
        assert_eq!(lot.echecs.len(), 1);
        // 41 et 42 pour la pièce 1, 43 à 45 pour la pièce 2 : le PDF abîmé n'en a pris aucun.
        assert_eq!(lot.bates, Some((41, 45)));
        let premiere = textes(&lot.crees[0]);
        let seconde = textes(&lot.crees[1]);
        assert!(premiere[1].contains("DOSSIER-000042"), "{premiere:?}");
        assert!(seconde[0].contains("DOSSIER-000043"), "{seconde:?}");
        assert!(seconde[2].contains("DOSSIER-000045"), "{seconde:?}");
        // {{Page}}, {{Total}} et {{Fichier}} sont ceux de chaque PDF.
        assert!(seconde[2].contains("Pièce 2 3/3"), "{seconde:?}");
        // Sauf la première page : la pièce 1 en prend une, la pièce 2 deux.
        let suite = marquer(
            &[sources[0].clone(), sources[2].clone()],
            &options,
            &ReglePages::SaufPremiere,
            &dossier("lot-bates-sauf").to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(suite.bates, Some((41, 43)));
        // Sans numéros Bates : rien à dire.
        let sans = OptionsMarques {
            en_tete: options.en_tete.clone().map(|en_tete| OptionsEnTete {
                bates: None,
                ..en_tete
            }),
            ..options
        };
        let lot = marquer(
            &sources[..1],
            &sans,
            &ReglePages::Toutes,
            &dossier("lot-bates-sans").to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(lot.bates, None);
    }

    #[test]
    fn lit_les_pages_a_marquer_pour_chaque_pdf() {
        assert_eq!(plages("1-3, 5; 8-", 9).unwrap(), [0, 1, 2, 4, 7, 8]);
        assert_eq!(plages("-2 2", 5).unwrap(), [0, 1]);
        // Les pages au-delà de ce PDF sont laissées de côté ; s'il n'en reste aucune, c'est refusé.
        assert_eq!(plages("4-10", 5).unwrap(), [3, 4]);
        assert!(plages("12-", 5).unwrap_err().message.contains("5 pages"));
        assert!(plages("deux", 5).unwrap_err().message.contains("« deux »"));
        assert_eq!(ReglePages::Toutes.pages(3).unwrap(), Vec::<usize>::new());
        assert_eq!(ReglePages::SaufPremiere.pages(3).unwrap(), [1, 2]);
        assert!(ReglePages::SaufPremiere.pages(1).is_err());
        let regle: ReglePages = serde_json::from_str(r#"{"sorte":"plages","texte":"2-"}"#).unwrap();
        assert_eq!(regle.pages(4).unwrap(), [1, 2, 3]);
        let regle: ReglePages = serde_json::from_str(r#"{"sorte":"sauf-premiere"}"#).unwrap();
        assert_eq!(regle, ReglePages::SaufPremiere);
    }

    #[test]
    fn archive_plusieurs_pdf_et_dit_ce_qui_a_change_dans_chacun() {
        let sortie = dossier("lot-pdfa");
        let sources = [
            fichier_temporaire("lot-pdfa-sources", "Rapport.pdf", &pdf_herite(2, "Rapport")),
            fichier_temporaire("lot-pdfa-sources", "abime.pdf", b"pas un PDF"),
            fichier_temporaire("lot-pdfa-sources", "Note.pdf", &pdf_herite(1, "Note")),
        ];
        let lot = pdfa(
            &sources,
            OptionsPdfa::default(),
            &sortie.to_string_lossy(),
            &|_, _| {},
        )
        .unwrap();
        assert_eq!(
            noms(&lot.crees),
            ["Rapport - PDF-A.pdf", "Note - PDF-A.pdf"]
        );
        assert_eq!(lot.echecs.len(), 1);
        assert_eq!(
            lot.examens
                .iter()
                .map(|examen| examen.rang)
                .collect::<Vec<_>>(),
            [0, 2]
        );
        assert!(
            lot.examens
                .iter()
                .all(|examen| examen.examen.norme == "PDF/A-2b")
        );
    }
}
