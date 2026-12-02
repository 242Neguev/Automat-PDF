//! Enchaîner des outils (1.6.0) : plusieurs outils, l'un après l'autre, sur chaque PDF d'un lot,
//! comme on les ferait à la main : reconnaître le texte des pages numérisées, numéroter et marquer,
//! retirer les informations cachées, compresser, archiver en PDF/A, puis horodater ou protéger par
//! un mot de passe. Les étapes se font toujours dans cet ordre, le seul où aucune ne défait le
//! travail d'une précédente : le texte se lit sur les images avant qu'elles soient réduites ; un
//! PDF/A le reste s'il n'est plus réécrit ; un horodatage vaut pour le PDF fini ; un PDF protégé ne
//! se modifie plus.
//!
//! Chaque PDF n'est écrit qu'une fois, à la fin : dans le dossier choisi, sous son nom suivi de
//! celui de la chaîne (« Contrat - traité.pdf »), sans rien écraser ; ou sous le nom choisi s'il
//! est seul. Celui qui échoue à une étape n'est pas écrit (l'étape est nommée), et le suivant
//! commence. Un PDF signé n'est pas réécrit : seul l'horodatage, qui s'ajoute à la suite, lui est
//! permis. Les numéros Bates se suivent d'un PDF au suivant. Rien ne part sur Internet, sauf
//! l'horodatage s'il est demandé.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::compression::{self, ReglagesCompression};
use crate::erreur::{Echec, Erreur};
use crate::fichiers::{self, Nature};
use crate::informations_cachees::{self, Choix};
use crate::lot::ReglePages;
use crate::marques::{self, OptionsMarques};
use crate::operations::{image_du_filigrane, nom_de, sans_extension};
use crate::pdfa::{self, Examen, OptionsPdfa};
use crate::securite::{self, OptionsProtection};
use crate::{images, ltv, ocr, pdf, signatures, volume};

/// Une étape de la chaîne et ses réglages, ceux de l'outil du même nom.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "outil", rename_all = "camelCase")]
pub enum Etape {
    /// Reconnaître le texte des pages numérisées (celles qui n'en ont pas).
    Ocr,
    /// En-tête, pied de page, numéros de page ou Bates, tampon, filigrane, sur les pages que donne
    /// la règle (les réglages, bien plus grands que ceux des autres outils, à part).
    Marques {
        options: Box<OptionsMarques>,
        regle: ReglePages,
    },
    /// Retirer les informations cachées choisies.
    InformationsCachees {
        choix: Choix,
    },
    Compresser {
        reglages: ReglagesCompression,
    },
    /// Archiver en PDF/A.
    Pdfa {
        options: OptionsPdfa,
    },
    /// Horodater (par Internet) ; `valider` : avec la validation à long terme.
    Horodater {
        valider: bool,
    },
    /// Protéger par un mot de passe.
    MotDePasse {
        options: OptionsProtection,
    },
}

impl Etape {
    /// Sa place dans la chaîne : les étapes se font dans cet ordre.
    fn place(&self) -> u8 {
        match self {
            Etape::Ocr => 0,
            Etape::Marques { .. } => 1,
            Etape::InformationsCachees { .. } => 2,
            Etape::Compresser { .. } => 3,
            Etape::Pdfa { .. } => 4,
            Etape::Horodater { .. } => 5,
            Etape::MotDePasse { .. } => 6,
        }
    }

    /// Son nom, celui de l'outil.
    fn titre(&self) -> &'static str {
        match self {
            Etape::Ocr => "Reconnaître le texte",
            Etape::Marques { .. } => "Numéros et filigrane",
            Etape::InformationsCachees { .. } => "Informations cachées",
            Etape::Compresser { .. } => "Compresser",
            Etape::Pdfa { .. } => "Archiver en PDF/A",
            Etape::Horodater { .. } => "Horodater",
            Etape::MotDePasse { .. } => "Mot de passe",
        }
    }
}

/// La chaîne se fait-elle : au moins un outil, chacun une fois et dans l'ordre ; un mot de passe
/// choisi, et pas avec un PDF/A ni un horodatage.
fn verifier(etapes: &[Etape]) -> Result<(), Erreur> {
    if etapes.is_empty() {
        return Err(Erreur::simple("Choisissez au moins un outil à enchaîner."));
    }
    if etapes
        .windows(2)
        .any(|paire| paire[0].place() >= paire[1].place())
    {
        return Err(Erreur::simple(
            "Les outils de la chaîne ne sont pas dans l'ordre, ou l'un d'eux y est deux fois.",
        ));
    }
    let avec = |outil: fn(&Etape) -> bool| etapes.iter().any(outil);
    if let Some(Etape::MotDePasse { options }) = etapes.last() {
        if options.mot_de_passe.is_empty() {
            return Err(Erreur::simple("Choisissez un mot de passe."));
        }
        if avec(|etape| matches!(etape, Etape::Pdfa { .. })) {
            return Err(Erreur::simple(
                "Un PDF/A ne peut pas être protégé par un mot de passe : la norme l'interdit. Choisissez l'un ou l'autre.",
            ));
        }
        if avec(|etape| matches!(etape, Etape::Horodater { .. })) {
            return Err(Erreur::simple(
                "Un PDF horodaté puis protégé par un mot de passe perdrait son horodatage : le chiffrement réécrit tout le fichier. Choisissez l'un ou l'autre.",
            ));
        }
    }
    Ok(())
}

/// Où écrire les PDF : un seul, sous le nom choisi ; ou chacun dans un dossier, sous son nom suivi
/// de `suffixe` (« Contrat - traité.pdf »).
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "sorte", rename_all = "camelCase")]
pub enum Sortie {
    Fichier { chemin: String },
    Dossier { dossier: String, suffixe: String },
}

/// Où en est la chaîne : PDF faits et PDF en tout ; l'étape en cours du PDF suivant (son rang
/// dans la chaîne) ; pour la reconnaissance du texte, les pages lues et à lire.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Avancee {
    pub fait: usize,
    pub total: usize,
    pub etape: usize,
    pub page: usize,
    pub pages: usize,
}

/// Ce qu'une étape a fait d'un PDF.
#[derive(Debug, Serialize)]
#[serde(tag = "outil", rename_all = "camelCase")]
pub enum Fait {
    /// Pages sans texte lues (aucune : le PDF avait déjà son texte, il est resté tel quel), celles
    /// où du texte a été reconnu, et les mots.
    Ocr(ocr::Bilan),
    /// Pages marquées.
    Marques {
        pages: usize,
    },
    /// Pages (à partir de 0) où une partie d'un calque masqué est restée.
    #[serde(rename_all = "camelCase")]
    InformationsCachees {
        calques_restants: Vec<usize>,
    },
    Compresser(compression::Bilan),
    Pdfa(Examen),
    Horodater,
    MotDePasse,
}

/// Ce que la chaîne a fait d'un PDF écrit (son rang dans la liste) : sa taille avant et après
/// (octets), et ce qu'en a fait chaque étape, dans l'ordre.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rapport {
    pub rang: usize,
    pub avant: u64,
    pub apres: u64,
    pub faits: Vec<Fait>,
}

/// Ce qu'a fait la chaîne : les PDF écrits, ceux en échec (l'étape qui a échoué est nommée), ce
/// qu'elle a fait de chacun, et le premier et le dernier numéro Bates posés.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LotChaine {
    pub crees: Vec<String>,
    pub echecs: Vec<Echec>,
    pub rapports: Vec<Rapport>,
    pub bates: Option<(u32, u32)>,
}

/// Les étapes, dans l'ordre, sur chaque PDF de `fichiers`, écrit à la fin selon `sortie`.
pub fn enchainer(
    fichiers: &[String],
    etapes: &[Etape],
    sortie: &Sortie,
    avancement: &(dyn Fn(Avancee) + Sync),
) -> Result<LotChaine, Erreur> {
    enchainer_avec(
        fichiers,
        etapes,
        sortie,
        avancement,
        ltv::Services::internet(),
    )
}

fn enchainer_avec(
    fichiers: &[String],
    etapes: &[Etape],
    sortie: &Sortie,
    avancement: &(dyn Fn(Avancee) + Sync),
    services: ltv::Services<'_>,
) -> Result<LotChaine, Erreur> {
    verifier(etapes)?;
    volume::autorise("Enchaîner des outils", fichiers.len())?;
    if etapes.iter().any(|etape| matches!(etape, Etape::Ocr)) {
        ocr::disponible()?;
    }
    let cibles = match sortie {
        Sortie::Fichier { chemin } if fichiers.len() == 1 => vec![PathBuf::from(chemin)],
        Sortie::Fichier { .. } => {
            return Err(Erreur::simple(
                "Plusieurs PDF s'écrivent dans un dossier, pas sous un seul nom.",
            ));
        }
        Sortie::Dossier { dossier, suffixe } => {
            std::fs::create_dir_all(dossier).map_err(|erreur| {
                Erreur::simple(format!("Impossible d'écrire dans « {dossier} » : {erreur}"))
            })?;
            fichiers::cibles(fichiers, Path::new(dossier), suffixe)
        }
    };
    let marques = etapes.iter().find_map(|etape| match etape {
        Etape::Marques { options, .. } => Some(options.as_ref()),
        _ => None,
    });
    let premier_bates = marques
        .and_then(|options| options.en_tete.as_ref())
        .and_then(|en_tete| en_tete.bates.as_ref())
        .map(|bates| bates.premier);
    let mut chaine = Chaine {
        etapes,
        // L'image d'un filigrane, lue une fois pour tous les PDF.
        image: match marques {
            Some(options) => image_du_filigrane(options)?,
            None => None,
        },
        services,
        maintenant: crate::signer::maintenant(),
        bates: premier_bates.unwrap_or(1),
    };
    let total = fichiers.len();
    let mut lot = LotChaine::default();
    for (rang, (source, cible)) in fichiers.iter().zip(cibles).enumerate() {
        avancement(Avancee {
            fait: rang,
            total,
            ..Avancee::default()
        });
        let cible = cible.to_string_lossy().into_owned();
        let fait = fichiers::lire(source, Nature::Pdf).and_then(|octets| {
            let avant = octets.len() as u64;
            let (ecrit, faits, marquees) =
                chaine.traiter(octets, &nom_de(source), &|etape, page, pages| {
                    avancement(Avancee {
                        fait: rang,
                        total,
                        etape,
                        page,
                        pages,
                    })
                })?;
            fichiers::enregistrer(&cible, &ecrit)?;
            let rapport = Rapport {
                rang,
                avant,
                apres: ecrit.len() as u64,
                faits,
            };
            Ok((rapport, marquees))
        });
        match fait {
            Ok((rapport, marquees)) => {
                // Les numéros Bates vont aux PDF écrits : celui qui échoue n'en prend aucun.
                chaine.bates = chaine
                    .bates
                    .saturating_add(u32::try_from(marquees).unwrap_or(u32::MAX));
                lot.crees.push(cible);
                lot.rapports.push(rapport);
            }
            Err(erreur) => lot.echecs.push(Echec {
                rang,
                message: erreur.message,
            }),
        }
    }
    avancement(Avancee {
        fait: total,
        total,
        ..Avancee::default()
    });
    lot.bates = premier_bates
        .filter(|&premier| chaine.bates > premier)
        .map(|premier| (premier, chaine.bates - 1));
    Ok(lot)
}

/// Une chaîne prête à faire : ses étapes, et ce qu'elles partagent d'un PDF à l'autre.
struct Chaine<'a> {
    etapes: &'a [Etape],
    /// L'image du filigrane, lue une fois.
    image: Option<images::ImagePdf>,
    services: ltv::Services<'a>,
    /// L'heure de l'horodatage, pour la validation à long terme.
    maintenant: i64,
    /// Le numéro Bates du prochain PDF.
    bates: u32,
}

impl Chaine<'_> {
    /// Les étapes, l'une après l'autre, sur le contenu d'un PDF : le PDF à écrire, ce qu'en a fait
    /// chaque étape, et les pages marquées. La première étape qui échoue arrête tout ; elle est
    /// nommée dans le message. `avancement(étape, pages lues, pages à lire)`.
    fn traiter(
        &self,
        mut octets: Vec<u8>,
        nom: &str,
        avancement: &(dyn Fn(usize, usize, usize) + Sync),
    ) -> Result<(Vec<u8>, Vec<Fait>, usize), Erreur> {
        // Réécrit, un PDF signé perdrait ses signatures ; l'horodatage s'ajoute à la suite.
        if self
            .etapes
            .iter()
            .any(|etape| !matches!(etape, Etape::Horodater { .. }))
        {
            let document = pdf::charger(&octets, nom)?;
            if signatures::a_des_signatures(&document, &octets) {
                return Err(Erreur::simple(
                    "Ce PDF est signé numériquement : la chaîne le réécrirait, et ses signatures ne vaudraient plus. Il est laissé tel quel.",
                ));
            }
        }
        let mut faits = Vec::with_capacity(self.etapes.len());
        let mut marquees = 0;
        for (rang, etape) in self.etapes.iter().enumerate() {
            avancement(rang, 0, 0);
            let (ecrit, fait) = self
                .faire(etape, octets, nom, &|page, pages| {
                    avancement(rang, page, pages)
                })
                .map_err(|erreur| Erreur {
                    message: format!("{} : {}", etape.titre(), erreur.message),
                    ..erreur
                })?;
            if let Fait::Marques { pages } = fait {
                marquees = pages;
            }
            octets = ecrit;
            faits.push(fait);
        }
        Ok((octets, faits, marquees))
    }

    /// Une étape sur le contenu d'un PDF : le PDF qu'elle rend, et ce qu'elle en a fait.
    fn faire(
        &self,
        etape: &Etape,
        octets: Vec<u8>,
        nom: &str,
        avancement: &(dyn Fn(usize, usize) + Sync),
    ) -> Result<(Vec<u8>, Fait), Erreur> {
        match etape {
            Etape::Ocr => {
                let octets = Arc::new(octets);
                let (ecrit, bilan) = ocr::reconnaitre_pages_sans_texte(&octets, nom, avancement)?;
                // Rien à lire, ou rien de reconnu : le PDF reste tel quel.
                let ecrit = ecrit.unwrap_or_else(|| Arc::unwrap_or_clone(octets));
                Ok((ecrit, Fait::Ocr(bilan)))
            }
            Etape::Marques { options, regle } => {
                let mut document = pdf::charger(&octets, nom)?;
                let nombre = document.get_pages().len();
                let mut options = OptionsMarques::clone(options);
                options.pages = regle.pages(nombre)?;
                if let Some(bates) = options
                    .en_tete
                    .as_mut()
                    .and_then(|en_tete| en_tete.bates.as_mut())
                {
                    bates.premier = self.bates;
                }
                marques::marquer(
                    &mut document,
                    &options,
                    sans_extension(nom),
                    self.image.clone(),
                )?;
                let pages = if options.pages.is_empty() {
                    nombre
                } else {
                    options.pages.len()
                };
                Ok((pdf::ecrire(document)?, Fait::Marques { pages }))
            }
            Etape::InformationsCachees { choix } => {
                let (ecrit, retrait) = informations_cachees::retirer(&octets, nom, *choix)?;
                let calques_restants = retrait.calques_restants;
                Ok((ecrit, Fait::InformationsCachees { calques_restants }))
            }
            Etape::Compresser { reglages } => {
                let (ecrit, bilan) = compression::compresser(&octets, nom, *reglages)?;
                Ok((ecrit, Fait::Compresser(bilan)))
            }
            Etape::Pdfa { options } => {
                let (ecrit, examen) = pdfa::convertir(Arc::new(octets), nom, *options)?;
                Ok((ecrit, Fait::Pdfa(examen)))
            }
            Etape::Horodater { valider } => {
                let ecrit =
                    ltv::horodater_octets(&octets, nom, *valider, self.services, self.maintenant)?;
                Ok((ecrit, Fait::Horodater))
            }
            Etape::MotDePasse { options } => {
                let ecrit = securite::proteger(pdf::charger(&octets, nom)?, options)?;
                Ok((ecrit, Fait::MotDePasse))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::compression::Niveau;
    use crate::essais::{CleEssai, Identite, fichier_temporaire, jeton_horodatage, pdf_herite};
    use crate::marques::{OptionsBates, OptionsEnTete, Position, ZoneTexte};
    use crate::signatures::{Sorte, signatures};

    /// Un dossier de test vide.
    fn dossier(nom: &str) -> String {
        let dossier = std::env::temp_dir().join("automat-pdf-tests").join(nom);
        let _ = std::fs::remove_dir_all(&dossier);
        std::fs::create_dir_all(&dossier).unwrap();
        dossier.to_string_lossy().into_owned()
    }

    fn dans(dossier: &str) -> Sortie {
        Sortie::Dossier {
            dossier: dossier.into(),
            suffixe: " - traité".into(),
        }
    }

    fn noms(chemins: &[String]) -> Vec<String> {
        chemins.iter().map(|chemin| nom_de(chemin)).collect()
    }

    /// Le texte de chaque page d'un PDF.
    fn textes(octets: Vec<u8>) -> Vec<String> {
        crate::texte::textes(Arc::new(octets), "lu.pdf").unwrap()
    }

    /// Les numéros Bates en bas à droite, le nom du fichier et le numéro de page en haut à gauche.
    fn numeroter(premier: u32) -> Etape {
        Etape::Marques {
            options: Box::new(OptionsMarques {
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
                    date: "02/12/2026".into(),
                    bates: Some(OptionsBates {
                        prefixe: "PIECE-".into(),
                        chiffres: 4,
                        suffixe: String::new(),
                        premier,
                    }),
                }),
                tampon: None,
                pages: Vec::new(),
            }),
            regle: ReglePages::Toutes,
        }
    }

    fn proteger(mot_de_passe: &str) -> Etape {
        Etape::MotDePasse {
            options: OptionsProtection {
                mot_de_passe: mot_de_passe.into(),
                proprietaire: String::new(),
                impression: true,
                copie: false,
                modification: false,
            },
        }
    }

    fn compresser() -> Etape {
        Etape::Compresser {
            reglages: Niveau::Moyenne.reglages(),
        }
    }

    /// Un horodatage d'essai, sans Internet, par une autorité d'essai ; `refuse` : le rang de
    /// l'appel (à partir de 0) que l'autorité ne sert pas.
    fn horodatage_d_essai(refuse: Option<usize>, etapes: impl FnOnce(ltv::Services<'_>)) {
        let racine = Identite::autorite(CleEssai::p256("racine chaîne"), "Racine d'essai");
        let autorite = Identite::emise_par(
            &racine,
            CleEssai::p256("horodatage chaîne"),
            "Horodatage d'essai",
            None,
            11,
        );
        let appels = AtomicUsize::new(0);
        let horodater = |morceaux: &[&[u8]]| {
            if Some(appels.fetch_add(1, Ordering::Relaxed)) == refuse {
                return Err(Erreur::simple("L'autorité d'horodatage ne répond pas."));
            }
            Ok(jeton_horodatage(&autorite, morceaux, 1_796_000_000))
        };
        let telecharger = |_: &str, _: Option<&[u8]>| -> Result<Vec<u8>, String> {
            Err("pas d'Internet dans cet essai".into())
        };
        etapes(ltv::Services {
            telecharger: &telecharger,
            horodater: &horodater,
        });
    }

    #[test]
    fn fait_chaque_etape_dans_l_ordre_et_n_ecrit_chaque_pdf_qu_une_fois() {
        let sortie = dossier("chaine-ordre");
        let sources = [
            fichier_temporaire("chaine-ordre-sources", "Contrat.pdf", &pdf_herite(2, "A")),
            fichier_temporaire("chaine-ordre-sources", "abime.pdf", b"pas un PDF"),
            fichier_temporaire("chaine-ordre-sources", "Devis.pdf", &pdf_herite(1, "B")),
        ];
        // Un fichier du même nom est déjà dans le dossier : il reste tel quel.
        std::fs::write(Path::new(&sortie).join("Devis - traité.pdf"), b"ancien").unwrap();
        let etapes = [
            numeroter(41),
            Etape::InformationsCachees {
                choix: Choix {
                    informations: true,
                    ..Choix::default()
                },
            },
            compresser(),
            proteger("Essai 2026"),
        ];
        let suivi = Mutex::new(Vec::new());
        let lot = enchainer(&sources, &etapes, &dans(&sortie), &|avancee| {
            suivi.lock().unwrap().push(avancee)
        })
        .unwrap();
        assert_eq!(
            noms(&lot.crees),
            ["Contrat - traité.pdf", "Devis - traité (2).pdf"]
        );
        assert_eq!(
            std::fs::read(Path::new(&sortie).join("Devis - traité.pdf")).unwrap(),
            b"ancien"
        );
        assert_eq!(lot.echecs.len(), 1);
        assert_eq!(lot.echecs[0].rang, 1);
        // 41 et 42 pour le contrat, 43 pour le devis : le PDF abîmé n'en a pris aucun.
        assert_eq!(lot.bates, Some((41, 43)));
        // Chaque PDF est protégé : il s'ouvre avec son mot de passe, et pas sans.
        let ouvrir = |chemin: &str, mot_de_passe: &str| {
            securite::deverrouiller(&std::fs::read(chemin).unwrap(), "lu.pdf", mot_de_passe)
        };
        assert!(ouvrir(&lot.crees[0], "mauvais").is_err());
        let contrat = textes(ouvrir(&lot.crees[0], "Essai 2026").unwrap());
        let devis = textes(ouvrir(&lot.crees[1], "Essai 2026").unwrap());
        assert!(contrat[1].contains("PIECE-0042"), "{contrat:?}");
        assert!(contrat[1].contains("Contrat 2/2"), "{contrat:?}");
        assert!(devis[0].contains("PIECE-0043"), "{devis:?}");
        // Ce que chaque étape a fait, dans l'ordre de la chaîne.
        assert_eq!(
            lot.rapports
                .iter()
                .map(|rapport| rapport.rang)
                .collect::<Vec<_>>(),
            [0, 2]
        );
        let contrat = &lot.rapports[0];
        assert!(matches!(contrat.faits[0], Fait::Marques { pages: 2 }));
        assert!(matches!(contrat.faits[1], Fait::InformationsCachees { .. }));
        assert!(matches!(contrat.faits[2], Fait::Compresser(_)));
        assert!(matches!(contrat.faits[3], Fait::MotDePasse));
        assert_eq!(
            contrat.apres,
            std::fs::metadata(&lot.crees[0]).unwrap().len()
        );
        // L'avancement : chaque PDF, chaque étape du PDF, puis la fin.
        let suivi = suivi.into_inner().unwrap();
        let au_debut = |fait| Avancee {
            fait,
            total: 3,
            ..Avancee::default()
        };
        assert_eq!(suivi.first(), Some(&au_debut(0)));
        assert_eq!(suivi.last(), Some(&au_debut(3)));
        assert!(suivi.contains(&Avancee {
            fait: 2,
            total: 3,
            etape: 3,
            page: 0,
            pages: 0
        }));
    }

    #[test]
    fn refuse_une_chaine_dans_le_desordre_ou_qui_se_contredit() {
        let erreur = |etapes: &[Etape]| verifier(etapes).unwrap_err().message;
        assert!(erreur(&[]).contains("au moins un outil"));
        assert!(erreur(&[compresser(), numeroter(1)]).contains("pas dans l'ordre"));
        assert!(erreur(&[compresser(), compresser()]).contains("deux fois"));
        assert!(erreur(&[proteger("")]).contains("mot de passe"));
        let pdfa = Etape::Pdfa {
            options: OptionsPdfa::default(),
        };
        let horodater = Etape::Horodater { valider: false };
        assert!(erreur(&[pdfa.clone(), proteger("Essai")]).contains("PDF/A"));
        assert!(erreur(&[horodater.clone(), proteger("Essai")]).contains("horodatage"));
        verifier(&[
            Etape::Ocr,
            numeroter(1),
            Etape::InformationsCachees {
                choix: Choix::default(),
            },
            compresser(),
            pdfa,
            horodater,
        ])
        .unwrap();
        // Plusieurs PDF ne s'écrivent pas sous un seul nom.
        let deux = [
            fichier_temporaire("chaine-refus", "Un.pdf", &pdf_herite(1, "Un")),
            fichier_temporaire("chaine-refus", "Deux.pdf", &pdf_herite(1, "Deux")),
        ];
        let un_nom = Sortie::Fichier {
            chemin: dossier("chaine-refus-sortie") + "/Un - traité.pdf",
        };
        assert!(enchainer(&deux, &[compresser()], &un_nom, &|_| {}).is_err());
        // Un seul, si : sous le nom choisi.
        let lot = enchainer(&deux[..1], &[compresser()], &un_nom, &|_| {}).unwrap();
        assert_eq!(noms(&lot.crees), ["Un - traité.pdf"]);
        // La chaîne telle que l'interface l'envoie.
        let reglages = serde_json::to_value(Niveau::Forte.reglages()).unwrap();
        let lue: Vec<Etape> = serde_json::from_value(serde_json::json!([
            { "outil": "ocr" },
            { "outil": "marques", "options": { "enTete": null, "tampon": null, "pages": [] }, "regle": { "sorte": "sauf-premiere" } },
            { "outil": "informationsCachees", "choix": { "informations": true, "piecesJointes": true, "scripts": true, "calquesMasques": false, "donneesPrivees": true, "commentaires": false, "liensInternet": false, "signets": false } },
            { "outil": "compresser", "reglages": reglages },
            { "outil": "horodater", "valider": true },
        ]))
        .unwrap();
        assert_eq!(
            lue.iter().map(Etape::titre).collect::<Vec<_>>(),
            [
                "Reconnaître le texte",
                "Numéros et filigrane",
                "Informations cachées",
                "Compresser",
                "Horodater"
            ]
        );
        let sortie: Sortie = serde_json::from_value(
            serde_json::json!({ "sorte": "dossier", "dossier": "/tmp", "suffixe": " - archivé" }),
        )
        .unwrap();
        assert!(matches!(sortie, Sortie::Dossier { .. }));
    }

    #[test]
    fn un_pdf_signe_n_est_qu_horodate() {
        horodatage_d_essai(None, |services| {
            let sortie = dossier("chaine-signe");
            let source =
                fichier_temporaire("chaine-signe-source", "Devis.pdf", &pdf_herite(1, "Devis"));
            let horodater = [Etape::Horodater { valider: false }];
            let premier = enchainer_avec(
                std::slice::from_ref(&source),
                &horodater,
                &dans(&sortie),
                &|_| {},
                services,
            )
            .unwrap();
            assert!(matches!(premier.rapports[0].faits[..], [Fait::Horodater]));
            // Le voilà horodaté : le compresser le réécrirait, il est laissé tel quel.
            let refuse = enchainer_avec(
                &premier.crees,
                &[compresser(), Etape::Horodater { valider: false }],
                &dans(&sortie),
                &|_| {},
                services,
            )
            .unwrap();
            assert!(refuse.crees.is_empty());
            assert!(
                refuse.echecs[0].message.contains("signé numériquement"),
                "{:?}",
                refuse.echecs
            );
            // Un second horodatage s'ajoute à la suite, sans toucher au premier.
            let second = enchainer_avec(
                &premier.crees,
                &horodater,
                &dans(&sortie),
                &|_| {},
                services,
            )
            .unwrap();
            let lues = signatures(&std::fs::read(&second.crees[0]).unwrap(), "lu.pdf");
            assert_eq!(lues.len(), 2);
            assert!(lues.iter().all(|lue| lue.sorte == Sorte::Horodatage));
        });
    }

    #[test]
    fn un_pdf_en_echec_a_la_derniere_etape_ne_prend_pas_de_numeros_bates() {
        // L'autorité ne sert pas le deuxième PDF : il n'est pas écrit, ses numéros vont au suivant.
        horodatage_d_essai(Some(1), |services| {
            let sortie = dossier("chaine-bates");
            let sources = [
                fichier_temporaire("chaine-bates-sources", "Pièce A.pdf", &pdf_herite(1, "A")),
                fichier_temporaire("chaine-bates-sources", "Pièce B.pdf", &pdf_herite(2, "B")),
                fichier_temporaire("chaine-bates-sources", "Pièce C.pdf", &pdf_herite(1, "C")),
            ];
            let etapes = [numeroter(1), Etape::Horodater { valider: false }];
            let lot = enchainer_avec(&sources, &etapes, &dans(&sortie), &|_| {}, services).unwrap();
            assert_eq!(
                noms(&lot.crees),
                ["Pièce A - traité.pdf", "Pièce C - traité.pdf"]
            );
            assert_eq!(lot.echecs[0].rang, 1);
            assert_eq!(
                lot.echecs[0].message,
                "Horodater : L'autorité d'horodatage ne répond pas."
            );
            assert_eq!(lot.bates, Some((1, 2)));
            let c = std::fs::read(&lot.crees[1]).unwrap();
            assert!(textes(c.clone())[0].contains("PIECE-0002"));
            assert_eq!(signatures(&c, "lu.pdf").len(), 1);
        });
    }

    /// Vision, pour de vrai : le scan devient cherchable, le PDF qui avait son texte reste tel
    /// quel ; puis les deux sont archivés en PDF/A.
    #[cfg(target_os = "macos")]
    #[test]
    fn reconnait_le_texte_des_scans_puis_archive_en_pdfa() {
        let sortie = dossier("chaine-ocr");
        let sources = [
            fichier_temporaire(
                "chaine-ocr-sources",
                "Scan.pdf",
                &crate::essais::scan("Facture 2026"),
            ),
            fichier_temporaire(
                "chaine-ocr-sources",
                "Texte.pdf",
                &pdf_herite(1, "Déjà du texte"),
            ),
        ];
        let etapes = [
            Etape::Ocr,
            Etape::Pdfa {
                options: OptionsPdfa::default(),
            },
        ];
        let suivi = Mutex::new(Vec::new());
        let lot = enchainer(&sources, &etapes, &dans(&sortie), &|avancee| {
            suivi.lock().unwrap().push(avancee)
        })
        .unwrap();
        assert_eq!(lot.crees.len(), 2, "{:?}", lot.echecs);
        let [Fait::Ocr(scan), Fait::Pdfa(_)] = &lot.rapports[0].faits[..] else {
            panic!("{:?}", lot.rapports[0].faits);
        };
        assert_eq!((scan.pages_lues, scan.pages_reconnues), (1, 1));
        let [Fait::Ocr(texte), Fait::Pdfa(_)] = &lot.rapports[1].faits[..] else {
            panic!("{:?}", lot.rapports[1].faits);
        };
        assert_eq!(texte.pages_lues, 0);
        let lu = std::fs::read(&lot.crees[0]).unwrap();
        assert!(textes(lu.clone())[0].contains("Facture 2026"));
        for chemin in &lot.crees {
            let document = pdf::charger(&std::fs::read(chemin).unwrap(), "lu.pdf").unwrap();
            assert_eq!(pdfa::declaration(&document).as_deref(), Some("PDF/A-2b"));
        }
        // La page lue est annoncée.
        assert!(suivi.into_inner().unwrap().contains(&Avancee {
            fait: 0,
            total: 2,
            etape: 0,
            page: 1,
            pages: 1
        }));
    }
}
