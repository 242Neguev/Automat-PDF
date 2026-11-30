//! Validation à long terme (1.1.0) : PAdES B-LT (ETSI EN 319 142-1, 5.4 ; ISO 32000-2, 12.8.4.3).
//!
//! Une signature se vérifie tant que son certificat est valable. Pour qu'elle se vérifie encore
//! des années après, le PDF garde, dans une révision ajoutée à la suite (ses signatures restent
//! intactes), le dictionnaire /DSS de son catalogue :
//! - /Certs : les certificats des chaînes, du signataire jusqu'à son autorité racine, et de
//!   l'autorité qui a horodaté la signature ;
//! - /OCSPs, /CRLs : la preuve que chacun n'était pas révoqué, demandée par Internet à l'autorité
//!   qui l'a émis : une réponse OCSP (RFC 6960), sinon sa liste de révocation (RFC 5280) ;
//! - /VRI : pour chaque signature (clé : l'empreinte SHA-1 de sa valeur /Contents, en
//!   hexadécimal majuscule), les données qui la concernent, comme l'attend Acrobat.
//!
//! Chaque preuve est vérifiée avant d'être gardée : signée par l'autorité (ou par le répondant
//! qu'elle a délégué), pour le bon certificat, pas périmée. Une demande OCSP ne dit que le numéro
//! du certificat, et l'empreinte du nom et de la clé de son autorité.
//!
//! Le lecteur juge ensuite, sans Internet, ce que ces données disent de chaque signature
//! (`juger`).
//!
//! **L'archivage** (PAdES B-LTA) : un horodatage du document (`signer::horodater_document`)
//! protège ensuite ces données, et reçoit à son tour les siennes ; un nouvel horodatage, avant
//! l'expiration du certificat de l'autorité, prolongera la preuve. **Horodater un PDF** sans le
//! signer prouve qu'il existait, tel quel, à cette date.

use std::io::Read;
use std::time::Duration;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use serde::Serialize;
use sha1::{Digest, Sha1};

use crate::cms::{self, Certificat, Empreinte, Tlv};
use crate::der;
use crate::erreur::Erreur;
use crate::fichiers::{self, Nature};
use crate::geometrie::resoudre;
use crate::pdf;

const OCSP_BASIQUE: &str = "1.3.6.1.5.5.7.48.1.1";
const SIGNATURE_OCSP: &str = "1.3.6.1.5.5.7.3.9";
const SHA1: &str = "1.3.14.3.2.26";
/// Demandes par Internet au plus pour un PDF ; taille au plus d'une réponse (une liste de
/// révocation peut peser quelques mégaoctets) ; longueur au plus d'une chaîne ; données lues au
/// plus dans un /DSS, par sorte.
const DEMANDES_MAX: usize = 32;
const TAILLE_MAX: u64 = 32 << 20;
const CHAINE_MAX: usize = 8;
const DONNEES_MAX: usize = 512;
/// Une preuve dont la prochaine mise à jour est passée est périmée ; une heure de tolérance,
/// pour les horloges qui avancent ou retardent (secondes).
const TOLERANCE: i64 = 3_600;

// ------------------------------------------------------------------------------- Internet

/// Va chercher une donnée de validation : `demande`, une demande OCSP envoyée à l'adresse
/// (POST) ; sans demande, un téléchargement (certificat d'une autorité, liste de révocation).
pub(crate) type Telecharger<'a> = &'a dyn Fn(&str, Option<&[u8]>) -> Result<Vec<u8>, String>;

/// Ce que la validation à long terme demande par Internet : les données de validation, et
/// l'horodatage du document qui les protège.
#[derive(Clone, Copy)]
pub(crate) struct Services<'a> {
    pub telecharger: Telecharger<'a>,
    pub horodater: crate::signer::HorodateurDocument<'a>,
}

impl Services<'static> {
    /// Par Internet : les autorités des certificats, et l'autorité d'horodatage (DigiCert).
    pub fn internet() -> Self {
        Self {
            telecharger: &telecharger,
            horodater: &horodater_par_internet,
        }
    }
}

/// Le jeton d'horodatage d'un document, demandé à l'autorité d'horodatage.
fn horodater_par_internet(morceaux: &[&[u8]]) -> Result<Vec<u8>, Erreur> {
    crate::signer::horodater_morceaux(crate::signer::AUTORITE_HORODATAGE, morceaux)
}

/// La façon d'aller chercher les données de validation : par Internet.
pub(crate) fn telecharger(adresse: &str, demande: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("Automat-PDF/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let requete = match demande {
        Some(corps) => client
            .post(adresse)
            .header(reqwest::header::CONTENT_TYPE, "application/ocsp-request")
            .body(corps.to_vec()),
        None => client.get(adresse),
    };
    let reponse = requete.send().map_err(|e| e.to_string())?;
    if !reponse.status().is_success() {
        return Err(format!("réponse {}", reponse.status()));
    }
    let mut octets = Vec::new();
    reponse
        .take(TAILLE_MAX + 1)
        .read_to_end(&mut octets)
        .map_err(|e| e.to_string())?;
    if octets.len() as u64 > TAILLE_MAX {
        return Err("réponse trop grande".into());
    }
    Ok(octets)
}

fn sha1(octets: &[u8]) -> Vec<u8> {
    Sha1::digest(octets).to_vec()
}

fn lu(der: &[u8]) -> Option<Certificat<'_>> {
    cms::premier(der).and_then(cms::certificat)
}

/// Le nom d'un certificat, pour l'utilisateur.
fn nom(certificat: &Certificat) -> String {
    certificat.sujet.lisible().unwrap_or_else(|| "?".into())
}

// ------------------------------------------------------------------------------- OCSP

/// La demande OCSP (RFC 6960) de l'état de `certificat`, émis par `emetteur` : l'empreinte
/// SHA-1 du nom et de la clé de l'autorité, et le numéro du certificat ; rien d'autre.
pub(crate) fn demande_ocsp(certificat: &Certificat, emetteur: &Certificat) -> Vec<u8> {
    let identifiant = der::sequence(&[
        &der::sequence(&[&der::oid(SHA1), &der::nul()]),
        &der::octets(&sha1(certificat.emetteur_der)),
        &der::octets(&sha1(emetteur.cle().octets)),
        &der::entier(certificat.serie),
    ]);
    // OCSPRequest { TBSRequest { requestList { Request { CertID } } } }
    der::sequence(&[&der::sequence(&[&der::sequence(&[&der::sequence(&[
        &identifiant,
    ])])])])
}

/// Ce qu'une preuve dit d'un certificat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Etat {
    Bon,
    /// Révoqué, à cette date quand elle est dite.
    Revoque(Option<i64>),
    Inconnu,
}

/// Ce que dit une réponse OCSP ou une liste de révocation, lue et vérifiée, d'un certificat.
#[derive(Debug, Clone)]
pub(crate) struct Avis {
    pub etat: Etat,
    /// Sa date (thisUpdate), et celle de la suivante (nextUpdate).
    pub date: Option<i64>,
    pub suivante: Option<i64>,
    /// Le certificat du répondant OCSP délégué qui l'a signée, quand ce n'est pas l'autorité.
    pub repondant: Option<Vec<u8>>,
}

/// L'identifiant OCSP (CertID) désigne-t-il `certificat`, émis par `emetteur` ?
fn designe(identifiant: &Tlv, certificat: &Certificat, emetteur: &Certificat) -> bool {
    let mut parties = identifiant.enfants();
    let Some(empreinte) = parties
        .next()
        .and_then(|a| a.enfants().next())
        .and_then(|o| cms::oid(&o))
        .and_then(|o| Empreinte::de(&o))
    else {
        return false;
    };
    let (Some(nom), Some(cle), Some(serie)) = (parties.next(), parties.next(), parties.next())
    else {
        return false;
    };
    nom.contenu == empreinte.calculer(&[certificat.emetteur_der]).as_slice()
        && cle.contenu == empreinte.calculer(&[emetteur.cle().octets]).as_slice()
        && cms::entier_positif(&serie) == Some(certificat.serie)
}

/// Lit la réponse OCSP `octets` et ce qu'elle dit de `certificat`, émis par `emetteur` : elle
/// doit être signée par l'autorité, ou par un répondant qu'elle a délégué pour cela.
pub(crate) fn lire_ocsp(
    octets: &[u8],
    certificat: &Certificat,
    emetteur: &Certificat,
) -> Result<Avis, String> {
    let illisible = || "réponse OCSP illisible".to_string();
    let reponse = cms::premier(octets)
        .filter(|t| t.est(16))
        .ok_or_else(illisible)?;
    let mut parties = reponse.enfants();
    let etat = parties.next().filter(|t| t.est(10)).ok_or_else(illisible)?;
    match etat.contenu {
        [0] => {}
        [3] => return Err("l'autorité demande de réessayer plus tard".into()),
        [6] => return Err("l'autorité refuse de répondre".into()),
        autre => {
            return Err(format!(
                "l'autorité refuse la demande (code {})",
                autre.first().copied().unwrap_or(0)
            ));
        }
    }
    let contenu = parties
        .next()
        .filter(|t| t.contexte(0))
        .and_then(|t| t.enfants().next())
        .ok_or_else(illisible)?;
    let mut sorte = contenu.enfants();
    if sorte.next().and_then(|o| cms::oid(&o)).as_deref() != Some(OCSP_BASIQUE) {
        return Err("réponse OCSP d'une sorte inconnue".into());
    }
    let basique = sorte
        .next()
        .filter(|t| t.est(4))
        .and_then(|t| cms::premier(t.contenu))
        .ok_or_else(illisible)?;
    let mut champs = basique.enfants();
    let (Some(donnees), Some(algorithme), Some(signature)) =
        (champs.next(), champs.next(), champs.next())
    else {
        return Err(illisible());
    };
    if !signature.est(3) || signature.contenu.is_empty() {
        return Err(illisible());
    }
    let joints: Vec<Certificat> = champs
        .find(|c| c.contexte(0))
        .and_then(|c| c.enfants().next())
        .map(|liste| {
            liste
                .enfants()
                .take(8)
                .filter_map(cms::certificat)
                .collect()
        })
        .unwrap_or_default();
    // Signée par l'autorité, ou par un répondant délégué : émis par elle, pour signer des
    // réponses OCSP.
    let valeur = &signature.contenu[1..];
    let repondant = if cms::signe_par(&emetteur.cle(), algorithme.brut, donnees.brut, valeur) {
        None
    } else {
        let delegue = joints
            .iter()
            .find(|j| {
                cms::signe_par(&j.cle(), algorithme.brut, donnees.brut, valeur)
                    && cms::emis_par(j, emetteur)
                    && j.usages_etendus
                        .as_ref()
                        .is_some_and(|u| u.iter().any(|o| o == SIGNATURE_OCSP))
            })
            .ok_or_else(|| "réponse OCSP qui n'est pas signée par l'autorité".to_string())?;
        Some(delegue.der.to_vec())
    };
    // ResponseData : [0] la version, le répondant, la date, les réponses, [1] les extensions.
    let mut elements = donnees.enfants().skip_while(|t| t.contexte(0));
    let (_repondant, _produite) = (elements.next(), elements.next());
    let reponses = elements
        .next()
        .filter(|t| t.est(16))
        .ok_or_else(illisible)?;
    for unique in reponses.enfants().take(64) {
        let mut parties = unique.enfants();
        let Some(identifiant) = parties.next() else {
            continue;
        };
        if !designe(&identifiant, certificat, emetteur) {
            continue;
        }
        let etat = match parties.next() {
            Some(t) if t.contexte(0) => Etat::Bon,
            Some(t) if t.contexte(1) => {
                Etat::Revoque(t.enfants().next().and_then(|d| cms::temps(&d)))
            }
            Some(t) if t.contexte(2) => Etat::Inconnu,
            _ => return Err(illisible()),
        };
        let date = parties.next().and_then(|d| cms::temps(&d));
        let suivante = parties
            .next()
            .filter(|t| t.contexte(0))
            .and_then(|t| t.enfants().next())
            .and_then(|d| cms::temps(&d));
        return Ok(Avis {
            etat,
            date,
            suivante,
            repondant,
        });
    }
    Err("réponse OCSP pour un autre certificat".into())
}

// ------------------------------------------------------------------------------- Listes de révocation

/// Lit la liste de révocation `octets`, qui doit être signée par `emetteur`, et ce qu'elle dit
/// de `certificat`.
pub(crate) fn lire_liste(
    octets: &[u8],
    certificat: &Certificat,
    emetteur: &Certificat,
) -> Result<Avis, String> {
    let illisible = || "liste de révocation illisible".to_string();
    let liste = cms::premier(octets)
        .filter(|t| t.est(16))
        .ok_or_else(illisible)?;
    let mut parties = liste.enfants();
    let (Some(tbs), Some(algorithme), Some(signature)) =
        (parties.next(), parties.next(), parties.next())
    else {
        return Err(illisible());
    };
    if !signature.est(3) || signature.contenu.is_empty() {
        return Err(illisible());
    }
    if !cms::signe_par(
        &emetteur.cle(),
        algorithme.brut,
        tbs.brut,
        &signature.contenu[1..],
    ) {
        return Err("liste de révocation qui n'est pas signée par l'autorité".into());
    }
    // TBSCertList : la version (facultative), l'algorithme, l'émetteur, la date, la suivante
    // (facultative), les certificats révoqués (facultatifs), [0] les extensions.
    let mut champs = tbs.enfants().peekable();
    if champs.peek().is_some_and(|t| t.est(2)) {
        champs.next();
    }
    let _algorithme = champs.next();
    let emise_par = champs.next().ok_or_else(illisible)?;
    if emise_par.brut != certificat.emetteur_der && cms::nom(&emise_par) != certificat.emetteur {
        return Err("liste de révocation d'une autre autorité".into());
    }
    let date = champs.next().and_then(|d| cms::temps(&d));
    let mut suivante = None;
    let mut revoques = None;
    for champ in champs {
        if champ.est(23) || champ.est(24) {
            suivante = cms::temps(&champ);
        } else if champ.est(16) {
            revoques = Some(champ);
        }
    }
    let etat = revoques
        .into_iter()
        .flat_map(|liste| liste.enfants())
        .find_map(|entree| {
            let mut parties = entree.enfants();
            let serie = parties.next()?;
            (cms::entier_positif(&serie) == Some(certificat.serie))
                .then(|| Etat::Revoque(parties.next().and_then(|d| cms::temps(&d))))
        })
        .unwrap_or(Etat::Bon);
    Ok(Avis {
        etat,
        date,
        suivante,
        repondant: None,
    })
}

// ------------------------------------------------------------------------------- Chaînes et preuves

/// Les données de validation : celles d'un /DSS, ou celles qui s'y ajoutent.
#[derive(Debug, Clone, Default)]
pub(crate) struct Donnees {
    pub certificats: Vec<Vec<u8>>,
    pub ocsp: Vec<Vec<u8>>,
    pub listes: Vec<Vec<u8>>,
}

impl Donnees {
    pub fn est_vide(&self) -> bool {
        self.certificats.is_empty() && self.ocsp.is_empty() && self.listes.is_empty()
    }
}

/// Ajoute `octets` à `liste` s'il n'y est pas.
fn garder(liste: &mut Vec<Vec<u8>>, octets: &[u8]) {
    if !liste.iter().any(|o| o == octets) {
        liste.push(octets.to_vec());
    }
}

/// Pourquoi un certificat n'a pas de preuve.
#[derive(Debug, Clone)]
enum Raison {
    Revoque(Option<i64>),
    /// Son certificat ne dit pas où vérifier sa révocation.
    SansAdresse,
    /// Rien dans le PDF (jugement sans Internet).
    Absente,
    /// L'autorité n'a pas donné de preuve utilisable (le détail).
    Injoignable(String),
}

/// La preuve trouvée pour un certificat.
enum Preuve {
    Ocsp(Vec<u8>, Avis),
    Liste(Vec<u8>, Avis),
    /// Un répondant OCSP délégué, dont la révocation ne se contrôle pas.
    Inutile,
}

/// Ce que l'on sait d'une signature : les certificats de ses chaînes, ses preuves, et ce qui
/// manque.
#[derive(Debug, Clone, Default)]
struct Couverture {
    certificats: Vec<Vec<u8>>,
    ocsp: Vec<Vec<u8>>,
    listes: Vec<Vec<u8>>,
    manques: Vec<String>,
    /// La preuve pour le certificat du signataire : sa sorte et sa date.
    preuve: Option<(&'static str, Option<i64>)>,
    /// Le certificat du signataire est révoqué (à cette date, si elle est dite).
    revoque: Option<Option<i64>>,
}

/// La recherche des chaînes et des preuves : les certificats et les preuves connus (ceux des
/// signatures, du /DSS, et ceux obtenus), et Internet, s'il est permis.
struct Recherche<'a> {
    reserve: Vec<Vec<u8>>,
    ocsp: Vec<Vec<u8>>,
    listes: Vec<Vec<u8>>,
    telecharger: Option<Telecharger<'a>>,
    demandes: usize,
    maintenant: i64,
}

/// Les certificats d'une réponse : un certificat (DER), ou une suite PKCS #7 (.p7c).
fn certificats_de(octets: &[u8]) -> Vec<Vec<u8>> {
    if let Some(suite) = cms::cms(octets) {
        return suite.certificats.iter().map(|c| c.der.to_vec()).collect();
    }
    lu(octets).map(|c| vec![c.der.to_vec()]).unwrap_or_default()
}

impl Recherche<'_> {
    fn obtenir(&mut self, adresse: &str, demande: Option<&[u8]>) -> Result<Vec<u8>, String> {
        let Some(telecharger) = self.telecharger else {
            return Err("pas d'Internet".into());
        };
        if self.demandes >= DEMANDES_MAX {
            return Err("trop de demandes".into());
        }
        self.demandes += 1;
        telecharger(adresse, demande)
    }

    /// Le certificat de l'autorité qui a émis `enfant`, parmi ceux connus.
    fn emetteur_connu(&self, enfant: &Certificat) -> Option<Vec<u8>> {
        self.reserve
            .iter()
            .filter(|der| der.as_slice() != enfant.der)
            .find(|der| lu(der).is_some_and(|parent| cms::emis_par(enfant, &parent)))
            .cloned()
    }

    /// La chaîne de `tete` : lui, son autorité, la sienne, jusqu'à une racine (émise par
    /// elle-même) ; une autorité inconnue est téléchargée à l'adresse que donne le certificat.
    fn chaine(&mut self, tete: &[u8], manques: &mut Vec<String>) -> Vec<Vec<u8>> {
        let mut chaine = vec![tete.to_vec()];
        while chaine.len() < CHAINE_MAX {
            let courant_der = chaine[chaine.len() - 1].clone();
            let Some(courant) = lu(&courant_der) else {
                break;
            };
            if cms::emis_par(&courant, &courant) {
                break;
            }
            let mut parent = self.emetteur_connu(&courant);
            if parent.is_none() {
                for adresse in courant.emetteurs.clone() {
                    if let Ok(octets) = self.obtenir(&adresse, None) {
                        for der in certificats_de(&octets) {
                            garder(&mut self.reserve, &der);
                        }
                        parent = self.emetteur_connu(&courant);
                        if parent.is_some() {
                            break;
                        }
                    }
                }
            }
            match parent {
                Some(parent) if !chaine.contains(&parent) => chaine.push(parent),
                Some(_) => break,
                None => {
                    manques.push(format!(
                        "l'autorité qui a émis le certificat de « {} » est introuvable",
                        nom(&courant)
                    ));
                    break;
                }
            }
        }
        chaine
    }

    /// Une preuve encore valable (pas périmée) ?
    fn a_jour(&self, avis: &Avis) -> bool {
        avis.suivante
            .is_none_or(|suivante| suivante + TOLERANCE >= self.maintenant)
            && avis
                .date
                .is_none_or(|date| date <= self.maintenant + TOLERANCE)
    }

    /// La preuve que `certificat`, émis par `emetteur`, n'est pas révoqué : une réponse OCSP,
    /// sinon une liste de révocation ; d'abord parmi celles connues (du PDF ou déjà obtenues),
    /// puis demandée à l'autorité.
    fn preuve(&mut self, certificat: &Certificat, emetteur: &Certificat) -> Result<Preuve, Raison> {
        if certificat.sans_controle {
            return Ok(Preuve::Inutile);
        }
        for octets in &self.ocsp {
            if let Ok(avis) = lire_ocsp(octets, certificat, emetteur) {
                match avis.etat {
                    Etat::Bon => return Ok(Preuve::Ocsp(octets.clone(), avis)),
                    Etat::Revoque(date) => return Err(Raison::Revoque(date)),
                    Etat::Inconnu => {}
                }
            }
        }
        for octets in &self.listes {
            if let Ok(avis) = lire_liste(octets, certificat, emetteur) {
                match avis.etat {
                    Etat::Bon => return Ok(Preuve::Liste(octets.clone(), avis)),
                    Etat::Revoque(date) => return Err(Raison::Revoque(date)),
                    Etat::Inconnu => {}
                }
            }
        }
        if self.telecharger.is_none() {
            return Err(Raison::Absente);
        }
        if certificat.ocsp.is_empty() && certificat.listes.is_empty() {
            return Err(Raison::SansAdresse);
        }
        let mut echecs = Vec::new();
        let demande = demande_ocsp(certificat, emetteur);
        for adresse in certificat.ocsp.clone() {
            let lue = self
                .obtenir(&adresse, Some(&demande))
                .and_then(|octets| Ok((lire_ocsp(&octets, certificat, emetteur)?, octets)));
            match lue {
                Ok((avis, _)) if !self.a_jour(&avis) => echecs.push("réponse OCSP périmée".into()),
                Ok((avis, octets)) => match avis.etat {
                    Etat::Bon => {
                        garder(&mut self.ocsp, &octets);
                        return Ok(Preuve::Ocsp(octets, avis));
                    }
                    Etat::Revoque(date) => return Err(Raison::Revoque(date)),
                    Etat::Inconnu => echecs.push("certificat inconnu de l'autorité".into()),
                },
                Err(echec) => echecs.push(echec),
            }
        }
        for adresse in certificat.listes.clone() {
            let lue = self
                .obtenir(&adresse, None)
                .and_then(|octets| Ok((lire_liste(&octets, certificat, emetteur)?, octets)));
            match lue {
                Ok((avis, _)) if !self.a_jour(&avis) => {
                    echecs.push("liste de révocation périmée".into());
                }
                Ok((avis, octets)) => match avis.etat {
                    Etat::Bon => {
                        garder(&mut self.listes, &octets);
                        return Ok(Preuve::Liste(octets, avis));
                    }
                    Etat::Revoque(date) => return Err(Raison::Revoque(date)),
                    Etat::Inconnu => {}
                },
                Err(echec) => echecs.push(echec),
            }
        }
        echecs.dedup();
        Err(Raison::Injoignable(echecs.join(" ; ")))
    }

    /// Les chaînes et les preuves d'une signature, à partir de ses certificats de tête (le
    /// signataire, puis l'autorité d'horodatage).
    fn couvrir(&mut self, tetes: &[Vec<u8>]) -> Couverture {
        let mut couverture = Couverture::default();
        for (rang_tete, tete) in tetes.iter().enumerate() {
            let chaine = self.chaine(tete, &mut couverture.manques);
            for (rang, der) in chaine.iter().enumerate() {
                garder(&mut couverture.certificats, der);
                let (Some(certificat), Some(emetteur)) =
                    (lu(der), chaine.get(rang + 1).and_then(|e| lu(e)))
                else {
                    // La racine : rien à prouver (une autorité introuvable est déjà notée).
                    continue;
                };
                let signataire = rang_tete == 0 && rang == 0;
                match self.preuve(&certificat, &emetteur) {
                    Ok(Preuve::Ocsp(octets, avis)) => {
                        garder(&mut couverture.ocsp, &octets);
                        if let Some(repondant) = &avis.repondant {
                            garder(&mut couverture.certificats, repondant);
                        }
                        if signataire {
                            couverture.preuve = Some(("OCSP", avis.date));
                        }
                    }
                    Ok(Preuve::Liste(octets, avis)) => {
                        garder(&mut couverture.listes, &octets);
                        if signataire {
                            couverture.preuve = Some(("CRL", avis.date));
                        }
                    }
                    Ok(Preuve::Inutile) => {}
                    Err(raison) => {
                        let qui = nom(&certificat);
                        couverture.manques.push(match &raison {
                            Raison::Revoque(Some(date)) => format!(
                                "le certificat de « {qui} » a été révoqué le {}",
                                date_lisible(*date)
                            ),
                            Raison::Revoque(None) => {
                                format!("le certificat de « {qui} » a été révoqué")
                            }
                            Raison::SansAdresse => format!(
                                "le certificat de « {qui} » ne dit pas où vérifier s'il est révoqué"
                            ),
                            Raison::Absente => format!(
                                "la preuve que le certificat de « {qui} » n'était pas révoqué n'est \
                                 pas dans le PDF"
                            ),
                            Raison::Injoignable(detail) => format!(
                                "l'autorité du certificat de « {qui} » n'a pas donné la preuve \
                                 qu'il n'est pas révoqué ({detail})"
                            ),
                        });
                        if let (Raison::Revoque(date), true) = (raison, signataire) {
                            couverture.revoque = Some(date);
                        }
                    }
                }
            }
        }
        couverture
    }
}

/// Une date pour l'utilisateur : « 30/11/2026 ».
fn date_lisible(secondes: i64) -> String {
    let iso = cms::iso(secondes);
    match (iso.get(0..4), iso.get(5..7), iso.get(8..10)) {
        (Some(annee), Some(mois), Some(jour)) => format!("{jour}/{mois}/{annee}"),
        _ => iso,
    }
}

// ------------------------------------------------------------------------------- Signatures du PDF

/// Une signature du PDF, telle que la validation à long terme la voit.
struct SignatureVue {
    /// Sa clé dans /VRI : l'empreinte SHA-1 de sa valeur /Contents (telle qu'écrite, avec ses
    /// zéros de remplissage ; le jeton seul pour un horodatage du document, comme iText), en
    /// hexadécimal majuscule.
    cle_vri: String,
    /// La fin de ce qu'elle signe : la plus loin est la dernière faite.
    fin: i64,
    /// Ses certificats de tête (le signataire, puis l'autorité d'horodatage), et ceux qu'elle
    /// joint.
    tetes: Vec<Vec<u8>>,
    joints: Vec<Vec<u8>>,
}

/// Les certificats de tête et les certificats joints d'une signature (`contenu` : sa valeur
/// /Contents) ; `du_document` : un horodatage du document (un jeton RFC 3161).
pub(crate) fn certificats_de_signature(
    contenu: &[u8],
    du_document: bool,
) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    if du_document {
        let jeton = cms::horodatage(contenu, &[]);
        let tetes = jeton.certificats.first().cloned().into_iter().collect();
        return (tetes, jeton.certificats);
    }
    let Some(lue) = cms::cms(contenu) else {
        return (Vec::new(), Vec::new());
    };
    let verification = cms::verifier(&lue, None);
    let mut joints: Vec<Vec<u8>> = lue.certificats.iter().map(|c| c.der.to_vec()).collect();
    let mut tetes: Vec<Vec<u8>> = verification
        .certificat
        .map(|rang| lue.certificats[rang].der.to_vec())
        .into_iter()
        .collect();
    if let Some(jeton) = verification.jeton {
        let horodatage = cms::horodatage(jeton, &[verification.valeur]);
        if let Some(autorite) = horodatage.certificats.first() {
            tetes.push(autorite.clone());
        }
        joints.extend(horodatage.certificats);
    }
    (tetes, joints)
}

/// Les signatures du PDF, dans l'ordre où elles ont été faites.
fn signatures_vues(document: &Document) -> Vec<SignatureVue> {
    let mut vues: Vec<SignatureVue> = crate::formulaires::champs_signes(document)
        .into_iter()
        .take(64)
        .filter_map(|(_, valeur, _)| {
            let dictionnaire = valeur.as_dict().ok()?;
            let nom = |cle: &[u8]| {
                dictionnaire
                    .get(cle)
                    .ok()
                    .and_then(|o| resoudre(document, o).as_name().ok())
                    .map(<[u8]>::to_vec)
            };
            let du_document = nom(b"Type").as_deref() == Some(b"DocTimeStamp")
                || nom(b"SubFilter").as_deref() == Some(b"ETSI.RFC3161");
            let contenu = dictionnaire
                .get(b"Contents")
                .ok()
                .and_then(|o| resoudre(document, o).as_str().ok())?
                .to_vec();
            let fin = dictionnaire
                .get(b"ByteRange")
                .ok()
                .and_then(|o| resoudre(document, o).as_array().ok())
                .and_then(|plages| {
                    let nombre = |rang: usize| plages.get(rang).and_then(|o| o.as_i64().ok());
                    Some(nombre(2)? + nombre(3)?)
                })
                .unwrap_or(0);
            let (tetes, joints) = certificats_de_signature(&contenu, du_document);
            let signe = if du_document {
                cms::premier(&contenu).map_or(&contenu[..], |jeton| jeton.brut)
            } else {
                &contenu[..]
            };
            let cle_vri = sha1(signe).iter().map(|o| format!("{o:02X}")).collect();
            (!tetes.is_empty()).then_some(SignatureVue {
                cle_vri,
                fin,
                tetes,
                joints,
            })
        })
        .collect();
    vues.sort_by_key(|v| v.fin);
    vues
}

// ------------------------------------------------------------------------------- /DSS

/// Le /DSS du PDF, ses flux avec leur objet (pour les garder tels quels).
#[derive(Default)]
struct Existant {
    id: Option<ObjectId>,
    certificats: Vec<(Vec<u8>, ObjectId)>,
    ocsp: Vec<(Vec<u8>, ObjectId)>,
    listes: Vec<(Vec<u8>, ObjectId)>,
    vri: Dictionary,
}

impl Existant {
    fn donnees(&self) -> Donnees {
        let octets = |liste: &[(Vec<u8>, ObjectId)]| liste.iter().map(|(o, _)| o.clone()).collect();
        Donnees {
            certificats: octets(&self.certificats),
            ocsp: octets(&self.ocsp),
            listes: octets(&self.listes),
        }
    }
}

/// Le contenu d'un flux.
fn contenu_du_flux(flux: &Stream) -> Vec<u8> {
    if flux.dict.has(b"Filter") {
        flux.decompressed_content().unwrap_or_default()
    } else {
        flux.content.clone()
    }
}

fn lire_existant(document: &Document) -> Existant {
    let mut existant = Existant::default();
    let Some(entree) = document.catalog().ok().and_then(|c| c.get(b"DSS").ok()) else {
        return existant;
    };
    existant.id = entree.as_reference().ok();
    let Ok(dss) = resoudre(document, entree).as_dict() else {
        return existant;
    };
    let liste = |cle: &[u8]| -> Vec<(Vec<u8>, ObjectId)> {
        dss.get(cle)
            .ok()
            .and_then(|o| resoudre(document, o).as_array().ok())
            .map(|objets| {
                objets
                    .iter()
                    .take(DONNEES_MAX)
                    .filter_map(|o| {
                        let id = o.as_reference().ok()?;
                        let flux = document.get_object(id).ok()?.as_stream().ok()?;
                        Some((contenu_du_flux(flux), id))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    existant.certificats = liste(b"Certs");
    existant.ocsp = liste(b"OCSPs");
    existant.listes = liste(b"CRLs");
    existant.vri = dss
        .get(b"VRI")
        .ok()
        .and_then(|o| resoudre(document, o).as_dict().ok())
        .cloned()
        .unwrap_or_default();
    existant
}

/// Les données de validation du /DSS d'un PDF (vide s'il n'en a pas).
pub(crate) fn lire_dss(document: &Document) -> Donnees {
    lire_existant(document).donnees()
}

/// L'objet d'un flux de données : celui qui le porte déjà, sinon un nouveau.
fn flux(
    document: &mut Document,
    existants: &[(Vec<u8>, ObjectId)],
    nouveaux: &mut Vec<(Vec<u8>, ObjectId)>,
    octets: &[u8],
) -> ObjectId {
    if let Some((_, id)) = existants
        .iter()
        .chain(nouveaux.iter())
        .find(|(o, _)| o == octets)
    {
        return *id;
    }
    let id = document.add_object(Stream::new(dictionary! {}, octets.to_vec()));
    nouveaux.push((octets.to_vec(), id));
    id
}

// ------------------------------------------------------------------------------- Ajouter

/// Les signatures à valider : toutes, ou la dernière faite (celle qui vient d'être signée).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cible {
    Toutes,
    Derniere,
}

/// Ce que la validation à long terme a fait.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Validation {
    /// Signatures validées, et celles dont toutes les preuves sont maintenant dans le PDF.
    pub signatures: usize,
    pub completes: usize,
    /// Données ajoutées : certificats, réponses OCSP, listes de révocation.
    pub certificats: usize,
    pub ocsp: usize,
    pub listes: usize,
    /// Ce qui n'a pas pu être obtenu, pour l'utilisateur.
    pub manques: Vec<String>,
    /// Le document a été horodaté ensuite, ce qui protège ces données (archivage).
    pub horodate: bool,
}

/// Ajoute au PDF `octets` les données de validation à long terme de ses signatures (`cible`),
/// obtenues par `telecharger`, dans une révision ajoutée à la suite. Pour la dernière signature
/// (celle que l'on vient de faire), tout doit être obtenu ; pour toutes, ce qui peut l'être.
pub(crate) fn ajouter(
    octets: &[u8],
    nom_du_pdf: &str,
    cible: Cible,
    telecharger: Telecharger<'_>,
    maintenant: i64,
) -> Result<(Vec<u8>, Validation), Erreur> {
    let base = pdf::charger(octets, nom_du_pdf)?;
    if base.encryption_state.is_some() {
        return Err(Erreur::simple(format!(
            "« {nom_du_pdf} » est chiffré : la validation à long terme ne peut pas y être ajoutée."
        )));
    }
    let mut vues = signatures_vues(&base);
    if vues.is_empty() {
        return Err(Erreur::simple(format!(
            "« {nom_du_pdf} » n'a pas de signature numérique à valider."
        )));
    }
    if cible == Cible::Derniere {
        vues = vues.split_off(vues.len() - 1);
    }
    let existant = lire_existant(&base);
    let deja = existant.donnees();
    let mut recherche = Recherche {
        reserve: deja.certificats.clone(),
        ocsp: deja.ocsp.clone(),
        listes: deja.listes.clone(),
        telecharger: Some(telecharger),
        demandes: 0,
        maintenant,
    };
    for vue in &vues {
        for der in &vue.joints {
            garder(&mut recherche.reserve, der);
        }
    }
    let couvertures: Vec<Couverture> = vues.iter().map(|v| recherche.couvrir(&v.tetes)).collect();

    let mut bilan = Validation {
        signatures: vues.len(),
        completes: couvertures.iter().filter(|c| c.manques.is_empty()).count(),
        ..Validation::default()
    };
    for couverture in &couvertures {
        for manque in &couverture.manques {
            if !bilan.manques.contains(manque) {
                bilan.manques.push(manque.clone());
            }
        }
    }
    let manque = || {
        Erreur::simple(format!(
            "La validation à long terme n'a pas pu être faite : {}.",
            bilan.manques.join(" ; ")
        ))
    };
    if cible == Cible::Derniere && bilan.completes == 0 {
        return Err(manque());
    }
    let utiles = |choisir: fn(&Couverture) -> &Vec<Vec<u8>>, deja: &[Vec<u8>]| {
        let mut nouveaux: Vec<Vec<u8>> = Vec::new();
        for octets in couvertures.iter().flat_map(choisir) {
            if !deja.contains(octets) {
                garder(&mut nouveaux, octets);
            }
        }
        nouveaux
    };
    let nouveaux = Donnees {
        certificats: utiles(|c| &c.certificats, &deja.certificats),
        ocsp: utiles(|c| &c.ocsp, &deja.ocsp),
        listes: utiles(|c| &c.listes, &deja.listes),
    };
    bilan.certificats = nouveaux.certificats.len();
    bilan.ocsp = nouveaux.ocsp.len();
    bilan.listes = nouveaux.listes.len();
    if nouveaux.ocsp.is_empty() && nouveaux.listes.is_empty() && bilan.completes == 0 {
        return Err(manque());
    }

    // Le /DSS : les flux déjà là gardent leur objet, les nouveaux s'ajoutent ; une entrée /VRI
    // par signature, avec ses données.
    let mut document = base.clone();
    let (mut certificats, mut ocsp, mut listes) = (Vec::new(), Vec::new(), Vec::new());
    let mut vri = existant.vri.clone();
    for (vue, couverture) in vues.iter().zip(&couvertures) {
        let mut entree = Dictionary::new();
        for (cle, donnees, existants, nouveaux) in [
            (
                &b"Cert"[..],
                &couverture.certificats,
                &existant.certificats,
                &mut certificats,
            ),
            (&b"OCSP"[..], &couverture.ocsp, &existant.ocsp, &mut ocsp),
            (
                &b"CRL"[..],
                &couverture.listes,
                &existant.listes,
                &mut listes,
            ),
        ] {
            let references: Vec<Object> = donnees
                .iter()
                .map(|octets| Object::Reference(flux(&mut document, existants, nouveaux, octets)))
                .collect();
            if !references.is_empty() {
                entree.set(cle, references);
            }
        }
        vri.set(vue.cle_vri.clone().into_bytes(), Object::Dictionary(entree));
    }
    let tous = |existants: &[(Vec<u8>, ObjectId)], nouveaux: &[(Vec<u8>, ObjectId)]| -> Object {
        Object::Array(
            existants
                .iter()
                .chain(nouveaux)
                .map(|(_, id)| Object::Reference(*id))
                .collect(),
        )
    };
    let mut dss = dictionary! { "Type" => "DSS" };
    for (cle, existants, nouveaux) in [
        (&b"Certs"[..], &existant.certificats, &certificats),
        (&b"OCSPs"[..], &existant.ocsp, &ocsp),
        (&b"CRLs"[..], &existant.listes, &listes),
    ] {
        if !existants.is_empty() || !nouveaux.is_empty() {
            dss.set(cle, tous(existants, nouveaux));
        }
    }
    dss.set("VRI", Object::Dictionary(vri));
    let racine = document
        .trailer
        .get(b"Root")
        .and_then(Object::as_reference)
        .map_err(|_| Erreur::simple("Le catalogue du PDF est illisible."))?;
    match existant.id {
        Some(id) => {
            document.objects.insert(id, Object::Dictionary(dss));
        }
        None => {
            let id = document.add_object(dss);
            document
                .get_dictionary_mut(racine)
                .map_err(|_| Erreur::simple("Le catalogue du PDF est illisible."))?
                .set("DSS", Object::Reference(id));
        }
    }
    annoncer_esic(&mut document, racine)?;
    Ok((pdf::ecrire_a_la_suite(octets, &base, document)?, bilan))
}

/// Le catalogue annonce l'extension ETSI qui ajoute le /DSS (ESIC, niveau 1 : PAdES), à côté des
/// autres extensions qu'il a déjà (celles d'Adobe).
fn annoncer_esic(document: &mut Document, racine: ObjectId) -> Result<(), Erreur> {
    let illisible = || Erreur::simple("Le catalogue du PDF est illisible.");
    let esic = Object::Dictionary(dictionary! {
        "BaseVersion" => Object::Name(b"1.7".to_vec()),
        "ExtensionLevel" => 1,
    });
    let extensions = document
        .get_dictionary(racine)
        .map_err(|_| illisible())?
        .get(b"Extensions")
        .ok()
        .cloned();
    match extensions {
        Some(Object::Reference(id)) => {
            if let Ok(dictionnaire) = document.get_dictionary_mut(id)
                && !dictionnaire.has(b"ESIC")
            {
                dictionnaire.set("ESIC", esic);
            }
        }
        Some(Object::Dictionary(mut dictionnaire)) => {
            if !dictionnaire.has(b"ESIC") {
                dictionnaire.set("ESIC", esic);
                document
                    .get_dictionary_mut(racine)
                    .map_err(|_| illisible())?
                    .set("Extensions", dictionnaire);
            }
        }
        _ => {
            document
                .get_dictionary_mut(racine)
                .map_err(|_| illisible())?
                .set("Extensions", dictionary! { "ESIC" => esic });
        }
    }
    Ok(())
}

/// Horodate le document, puis ajoute la validation à long terme de cet horodatage (la chaîne de
/// l'autorité et ses preuves) : l'archivage, quand le PDF a déjà ses données de validation.
pub(crate) fn horodater_et_valider(
    octets: &[u8],
    nom_du_pdf: &str,
    services: Services<'_>,
    maintenant: i64,
) -> Result<Vec<u8>, Erreur> {
    let horodate = crate::signer::horodater_document(octets, nom_du_pdf, services.horodater)?;
    Ok(ajouter(
        &horodate,
        nom_du_pdf,
        Cible::Derniere,
        services.telecharger,
        maintenant,
    )?
    .0)
}

/// La validation à long terme de toutes les signatures du PDF, puis l'horodatage du document qui
/// la protège (archivage, PAdES B-LTA).
pub(crate) fn valider_et_archiver(
    octets: &[u8],
    nom_du_pdf: &str,
    services: Services<'_>,
    maintenant: i64,
) -> Result<(Vec<u8>, Validation), Erreur> {
    let (valide, mut bilan) = ajouter(
        octets,
        nom_du_pdf,
        Cible::Toutes,
        services.telecharger,
        maintenant,
    )?;
    let archive = horodater_et_valider(&valide, nom_du_pdf, services, maintenant)?;
    bilan.horodate = true;
    Ok((archive, bilan))
}

/// Ajoute la validation à long terme des signatures du PDF `chemin`, et l'horodatage du document
/// qui la protège ; le PDF est enregistré dans `sortie`.
pub fn ajouter_au_fichier(chemin: &str, sortie: &str) -> Result<Validation, Erreur> {
    let octets = fichiers::lire(chemin, Nature::Pdf)?;
    let (archive, bilan) = valider_et_archiver(
        &octets,
        &crate::operations::nom_de(chemin),
        Services::internet(),
        crate::signer::maintenant(),
    )?;
    fichiers::enregistrer(sortie, &archive)?;
    Ok(bilan)
}

/// Horodate un PDF, sans le signer : il existait, tel quel, à cette date ; `valider` : avec la
/// validation à long terme de l'horodatage.
pub(crate) fn horodater_octets(
    octets: &[u8],
    nom_du_pdf: &str,
    valider: bool,
    services: Services<'_>,
    maintenant: i64,
) -> Result<Vec<u8>, Erreur> {
    if valider {
        horodater_et_valider(octets, nom_du_pdf, services, maintenant)
    } else {
        crate::signer::horodater_document(octets, nom_du_pdf, services.horodater)
    }
}

/// Horodate le PDF `chemin` (outil « Horodater un PDF ») et l'enregistre dans `sortie`.
pub fn horodater_fichier(chemin: &str, sortie: &str, valider: bool) -> Result<(), Erreur> {
    let octets = fichiers::lire(chemin, Nature::Pdf)?;
    let horodate = horodater_octets(
        &octets,
        &crate::operations::nom_de(chemin),
        valider,
        Services::internet(),
        crate::signer::maintenant(),
    )?;
    fichiers::enregistrer(sortie, &horodate)
}

// ------------------------------------------------------------------------------- Juger

/// Ce que les données de validation jointes au PDF disent d'une signature (sans Internet).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationLue {
    /// Toute la chaîne du signataire, et celle de l'autorité d'horodatage, ont leur preuve de
    /// non-révocation dans le PDF.
    pub complete: bool,
    /// La preuve pour le certificat du signataire : « OCSP » ou « CRL », et sa date (ISO 8601).
    pub source: Option<String>,
    pub date: Option<String>,
    /// D'après ces données, le certificat du signataire est révoqué (depuis cette date, si elle
    /// est dite : ISO 8601).
    pub revoque: bool,
    pub revocation: Option<String>,
}

/// Juge, avec les seules données du PDF (`dss`), une signature : ses certificats de tête et
/// ceux qu'elle joint. Rien si le PDF n'a pas de données de validation.
pub(crate) fn juger(dss: &Donnees, tetes: &[Vec<u8>], joints: &[Vec<u8>]) -> Option<ValidationLue> {
    if dss.est_vide() || tetes.is_empty() {
        return None;
    }
    let mut recherche = Recherche {
        reserve: dss.certificats.clone(),
        ocsp: dss.ocsp.clone(),
        listes: dss.listes.clone(),
        telecharger: None,
        demandes: 0,
        maintenant: i64::MAX / 2,
    };
    for der in joints {
        garder(&mut recherche.reserve, der);
    }
    let couverture = recherche.couvrir(tetes);
    Some(ValidationLue {
        complete: couverture.manques.is_empty(),
        source: couverture.preuve.map(|(source, _)| source.to_string()),
        date: couverture.preuve.and_then(|(_, date)| date).map(cms::iso),
        revoque: couverture.revoque.is_some(),
        revocation: couverture.revoque.flatten().map(cms::iso),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::essais::{
        CleEssai, EtatOcsp, Identite, PdfSigne, ServeurBinaire, extensions, jeton_horodatage,
        liste_revocation, pdf_signe, reponse_ocsp, serveur_binaire, sha256,
    };
    use crate::signatures::{Integrite, Modifications, Sorte, signatures};

    /// Le 1er décembre 2026, midi : le moment des essais.
    fn date() -> i64 {
        cms::moment([2026, 12, 1, 12, 0, 0], 0).unwrap()
    }

    /// Une infrastructure d'essai : une racine, une autorité intermédiaire (clé RSA), le
    /// signataire ; une racine et une autorité d'horodatage. Leurs certificats, réponses OCSP et
    /// listes de révocation sont servis par un serveur local, aux adresses que donnent leurs
    /// certificats.
    struct Infra {
        racine: Identite,
        intermediaire: Identite,
        jeanne: Identite,
        horodatage: Identite,
        serveur: ServeurBinaire,
        reponses: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    }

    impl Infra {
        fn servir(&self, chemin: &str, octets: Vec<u8>) {
            self.reponses.lock().unwrap().insert(chemin.into(), octets);
        }

        fn retirer(&self, chemin: &str) {
            self.reponses.lock().unwrap().remove(chemin);
        }

        /// Les requêtes reçues : méthode et chemin.
        fn requetes(&self) -> Vec<String> {
            self.serveur
                .requetes()
                .into_iter()
                .map(|(methode, chemin, _)| format!("{methode} {chemin}"))
                .collect()
        }

        /// Un contrat signé par Jeanne Martin, horodaté ; la signature joint le certificat de
        /// l'autorité intermédiaire, pas celui de la racine.
        fn contrat(&self) -> Vec<u8> {
            pdf_signe(&PdfSigne {
                signataire: &self.jeanne,
                autres: vec![&self.intermediaire.certificat],
                sous_filtre: "ETSI.CAdES.detached",
                date: date() - 3_600,
                horodatage: Some((&self.horodatage, date() - 3_600)),
                certification: None,
                horodatage_du_document: false,
            })
        }
    }

    fn infra() -> Infra {
        let reponses: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let servies = Arc::clone(&reponses);
        let serveur = serveur_binaire(move |_, chemin| match servies.lock().unwrap().get(chemin) {
            Some(octets) => (200, octets.clone()),
            None => (404, Vec::new()),
        });
        let a = |chemin: &str| format!("{}{chemin}", serveur.adresse);
        let racine = Identite::autorite(CleEssai::p256("racine ltv"), "Racine d'essai");
        let intermediaire = Identite::emise_avec(
            &racine,
            CleEssai::Rsa(CleEssai::rsa("Paul")),
            "Autorité intermédiaire d'essai",
            2,
            true,
            &[
                extensions::acces(None, Some(&a("/racine.cer"))),
                extensions::liste(&a("/racine.crl")),
            ],
        );
        let jeanne = Identite::emise_avec(
            &intermediaire,
            CleEssai::p256("jeanne ltv"),
            "Jeanne Martin",
            3,
            false,
            &[
                extensions::acces(Some(&a("/ocsp/jeanne")), Some(&a("/intermediaire.cer"))),
                extensions::liste(&a("/intermediaire.crl")),
            ],
        );
        let racine_horodatage = Identite::autorite(
            CleEssai::p256("racine horodatage ltv"),
            "Racine d'horodatage",
        );
        let horodatage = Identite::emise_avec(
            &racine_horodatage,
            CleEssai::p256("horodatage ltv"),
            "Horodatage d'essai",
            4,
            false,
            &[extensions::acces(
                Some(&a("/ocsp/horodatage")),
                Some(&a("/racine-horodatage.cer")),
            )],
        );
        let infra = Infra {
            racine,
            intermediaire,
            jeanne,
            horodatage,
            serveur,
            reponses,
        };
        infra.servir("/racine.cer", infra.racine.certificat.clone());
        infra.servir("/intermediaire.cer", infra.intermediaire.certificat.clone());
        infra.servir(
            "/racine-horodatage.cer",
            racine_horodatage.certificat.clone(),
        );
        infra.servir(
            "/racine.crl",
            liste_revocation(&infra.racine, &[], date() - 3_600, date() + 30 * 86_400),
        );
        infra.servir(
            "/intermediaire.crl",
            liste_revocation(&infra.intermediaire, &[], date() - 3_600, date() + 86_400),
        );
        infra.servir(
            "/ocsp/jeanne",
            reponse_ocsp(
                &infra.jeanne,
                &infra.intermediaire,
                &infra.intermediaire,
                &[],
                EtatOcsp::Bon,
                date() - 600,
            ),
        );
        infra.servir(
            "/ocsp/horodatage",
            reponse_ocsp(
                &infra.horodatage,
                &racine_horodatage,
                &racine_horodatage,
                &[],
                EtatOcsp::Bon,
                date() - 600,
            ),
        );
        infra
    }

    fn certificat(identite: &Identite) -> Certificat<'_> {
        lu(&identite.certificat).unwrap()
    }

    /// La valeur /Contents de chaque signature du PDF, telle qu'écrite, de la première faite à
    /// la dernière.
    fn signatures_brutes(octets: &[u8]) -> Vec<Vec<u8>> {
        let document = pdf::charger(octets, "lu.pdf").unwrap();
        let mut liste: Vec<(i64, Vec<u8>)> = crate::formulaires::champs_signes(&document)
            .into_iter()
            .map(|(_, valeur, _)| {
                let dictionnaire = valeur.as_dict().unwrap();
                let plages = dictionnaire.get(b"ByteRange").unwrap().as_array().unwrap();
                let fin = plages[2].as_i64().unwrap() + plages[3].as_i64().unwrap();
                let contenu = dictionnaire.get(b"Contents").unwrap().as_str().unwrap();
                (fin, contenu.to_vec())
            })
            .collect();
        liste.sort_by_key(|(fin, _)| *fin);
        liste.into_iter().map(|(_, contenu)| contenu).collect()
    }

    #[test]
    fn demande_l_etat_d_un_certificat_sans_rien_dire_d_autre() {
        let infra = infra();
        let (jeanne, intermediaire) = (certificat(&infra.jeanne), certificat(&infra.intermediaire));
        let demande = demande_ocsp(&jeanne, &intermediaire);
        // OCSPRequest > TBSRequest > requestList > Request > CertID, et rien d'autre.
        let mut niveau = cms::premier(&demande).unwrap();
        for _ in 0..4 {
            assert_eq!(niveau.enfants().count(), 1);
            niveau = niveau.enfants().next().unwrap();
        }
        let parties: Vec<Tlv> = niveau.enfants().collect();
        assert_eq!(parties.len(), 4);
        let algorithme = parties[0].enfants().next().unwrap();
        assert_eq!(cms::oid(&algorithme).as_deref(), Some(SHA1));
        assert_eq!(
            parties[1].contenu,
            sha1(&infra.intermediaire.nom).as_slice()
        );
        assert_eq!(
            parties[2].contenu,
            sha1(intermediaire.cle().octets).as_slice()
        );
        assert_eq!(cms::entier_positif(&parties[3]), Some(&[3u8][..]));
        // Une réponse de l'autorité se lit, pour ce certificat seulement.
        let reponse = reponse_ocsp(
            &infra.jeanne,
            &infra.intermediaire,
            &infra.intermediaire,
            &[],
            EtatOcsp::Bon,
            date(),
        );
        let avis = lire_ocsp(&reponse, &jeanne, &intermediaire).unwrap();
        assert_eq!(avis.etat, Etat::Bon);
        assert_eq!(avis.date, Some(date()));
        assert_eq!(avis.suivante, Some(date() + 7 * 86_400));
        let horodatage = certificat(&infra.horodatage);
        assert!(lire_ocsp(&reponse, &horodatage, &intermediaire).is_err());
    }

    #[test]
    fn ajoute_la_validation_a_long_terme_d_une_signature() {
        let infra = infra();
        let signe = infra.contrat();
        assert_eq!(signatures(&signe, "Contrat.pdf")[0].validation, None);
        let (valide, bilan) =
            ajouter(&signe, "Contrat.pdf", Cible::Toutes, &telecharger, date()).unwrap();
        assert_eq!(
            bilan,
            Validation {
                signatures: 1,
                completes: 1,
                certificats: 5,
                ocsp: 2,
                listes: 1,
                manques: Vec::new(),
                horodate: false,
            }
        );
        // Les demandes : la racine (téléchargée, la signature ne la joint pas), les preuves de
        // Jeanne Martin (OCSP) et de l'autorité intermédiaire (liste de la racine), puis la
        // chaîne de l'horodatage et sa preuve.
        let mut requetes = infra.requetes();
        requetes.sort();
        assert_eq!(
            requetes,
            [
                "GET /racine-horodatage.cer",
                "GET /racine.cer",
                "GET /racine.crl",
                "POST /ocsp/horodatage",
                "POST /ocsp/jeanne",
            ]
        );
        let demande = infra
            .serveur
            .requetes()
            .into_iter()
            .find(|(_, chemin, _)| chemin == "/ocsp/jeanne")
            .unwrap()
            .2;
        assert_eq!(
            demande,
            demande_ocsp(
                &certificat(&infra.jeanne),
                &certificat(&infra.intermediaire)
            )
        );
        // Le /DSS : les certificats, les preuves, et l'entrée /VRI de la signature (empreinte
        // SHA-1 de sa valeur /Contents).
        let document = pdf::charger(&valide, "Contrat.pdf").unwrap();
        let esic = document
            .catalog()
            .unwrap()
            .get(b"Extensions")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"ESIC")
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(esic.get(b"BaseVersion").unwrap().as_name().unwrap(), b"1.7");
        assert_eq!(esic.get(b"ExtensionLevel").unwrap().as_i64().unwrap(), 1);
        let existant = lire_existant(&document);
        assert_eq!(existant.certificats.len(), 5);
        assert_eq!(existant.ocsp.len(), 2);
        assert_eq!(existant.listes.len(), 1);
        let vue = &signatures_vues(&document)[0];
        let contenu = signatures_brutes(&valide)[0].clone();
        assert_eq!(
            vue.cle_vri,
            sha1(&contenu)
                .iter()
                .map(|o| format!("{o:02X}"))
                .collect::<String>()
        );
        let entree = existant
            .vri
            .get(vue.cle_vri.as_bytes())
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(entree.get(b"Cert").unwrap().as_array().unwrap().len(), 5);
        assert_eq!(entree.get(b"OCSP").unwrap().as_array().unwrap().len(), 2);
        assert_eq!(entree.get(b"CRL").unwrap().as_array().unwrap().len(), 1);
        // La signature reste intacte : seules des données de validation ont été ajoutées. Le
        // lecteur les juge complètes, avec la réponse OCSP pour le certificat du signataire.
        let lue = &signatures(&valide, "Contrat.pdf")[0];
        assert_eq!(lue.integrite, Integrite::Intacte);
        assert!(!lue.entiere);
        assert_eq!(
            lue.modifications,
            Modifications {
                signatures: true,
                ..Modifications::default()
            }
        );
        assert_eq!(
            lue.validation,
            Some(ValidationLue {
                complete: true,
                source: Some("OCSP".into()),
                date: Some(cms::iso(date() - 600)),
                revoque: false,
                revocation: None,
            })
        );
        // Une deuxième fois : tout est déjà là, rien n'est redemandé ni ajouté.
        let (encore, bilan) =
            ajouter(&valide, "Contrat.pdf", Cible::Toutes, &telecharger, date()).unwrap();
        assert_eq!(
            (bilan.completes, bilan.certificats, bilan.ocsp, bilan.listes),
            (1, 0, 0, 0)
        );
        assert_eq!(infra.requetes().len(), 5);
        let document = pdf::charger(&encore, "Contrat.pdf").unwrap();
        assert_eq!(lire_existant(&document).certificats.len(), 5);
        assert_eq!(
            signatures(&encore, "Contrat.pdf")[0]
                .validation
                .as_ref()
                .map(|v| v.complete),
            Some(true)
        );
    }

    #[test]
    fn prend_la_liste_de_revocation_quand_ocsp_ne_va_pas() {
        let infra = infra();
        // Une réponse OCSP signée par la racine, qui n'est pas l'autorité du certificat ni son
        // répondant : refusée ; la liste de révocation de l'autorité intermédiaire la remplace.
        infra.servir(
            "/ocsp/jeanne",
            reponse_ocsp(
                &infra.jeanne,
                &infra.intermediaire,
                &infra.racine,
                &[],
                EtatOcsp::Bon,
                date() - 600,
            ),
        );
        let (valide, bilan) = ajouter(
            &infra.contrat(),
            "Contrat.pdf",
            Cible::Derniere,
            &telecharger,
            date(),
        )
        .unwrap();
        assert_eq!((bilan.completes, bilan.ocsp, bilan.listes), (1, 1, 2));
        let validation = signatures(&valide, "Contrat.pdf")[0]
            .validation
            .clone()
            .unwrap();
        assert!(validation.complete);
        assert_eq!(validation.source.as_deref(), Some("CRL"));
    }

    #[test]
    fn accepte_la_reponse_d_un_repondant_delegue() {
        let infra = infra();
        let repondant = Identite::emise_avec(
            &infra.intermediaire,
            CleEssai::p256("répondant ltv"),
            "Répondant OCSP d'essai",
            5,
            false,
            &extensions::repondant_ocsp(),
        );
        infra.servir(
            "/ocsp/jeanne",
            reponse_ocsp(
                &infra.jeanne,
                &infra.intermediaire,
                &repondant,
                &[&repondant.certificat],
                EtatOcsp::Bon,
                date() - 600,
            ),
        );
        let (valide, bilan) = ajouter(
            &infra.contrat(),
            "Contrat.pdf",
            Cible::Toutes,
            &telecharger,
            date(),
        )
        .unwrap();
        // Le certificat du répondant rejoint les autres ; sa révocation ne se contrôle pas.
        assert_eq!((bilan.completes, bilan.certificats), (1, 6));
        let document = pdf::charger(&valide, "Contrat.pdf").unwrap();
        assert!(
            lire_existant(&document)
                .certificats
                .iter()
                .any(|(der, _)| *der == repondant.certificat)
        );
        // Un répondant sans l'usage de la signature OCSP n'est pas cru.
        let faux = Identite::emise_avec(
            &infra.intermediaire,
            CleEssai::p256("faux répondant ltv"),
            "Faux répondant",
            6,
            false,
            &[],
        );
        let reponse = reponse_ocsp(
            &infra.jeanne,
            &infra.intermediaire,
            &faux,
            &[&faux.certificat],
            EtatOcsp::Bon,
            date(),
        );
        let erreur = lire_ocsp(
            &reponse,
            &certificat(&infra.jeanne),
            &certificat(&infra.intermediaire),
        )
        .unwrap_err();
        assert!(erreur.contains("pas signée par l'autorité"), "{erreur}");
    }

    #[test]
    fn refuse_un_certificat_revoque_et_le_lecteur_le_dit() {
        let infra = infra();
        let revocation = date() - 86_400;
        let revoque = reponse_ocsp(
            &infra.jeanne,
            &infra.intermediaire,
            &infra.intermediaire,
            &[],
            EtatOcsp::Revoque(revocation),
            date() - 600,
        );
        infra.servir("/ocsp/jeanne", revoque.clone());
        let erreur = ajouter(
            &infra.contrat(),
            "Contrat.pdf",
            Cible::Derniere,
            &telecharger,
            date(),
        )
        .unwrap_err();
        assert!(
            erreur
                .message
                .contains("« Jeanne Martin » a été révoqué le 30/11/2026"),
            "{}",
            erreur.message
        );
        // Une liste de révocation le dit aussi.
        let liste = liste_revocation(
            &infra.intermediaire,
            &[(&infra.jeanne.serie, revocation)],
            date() - 600,
            date() + 86_400,
        );
        let avis = lire_liste(
            &liste,
            &certificat(&infra.jeanne),
            &certificat(&infra.intermediaire),
        )
        .unwrap();
        assert_eq!(avis.etat, Etat::Revoque(Some(revocation)));
        // Des données du PDF qui le disent révoqué : le lecteur le montre.
        let dss = Donnees {
            certificats: vec![infra.racine.certificat.clone()],
            ocsp: vec![revoque],
            listes: Vec::new(),
        };
        let validation = juger(
            &dss,
            std::slice::from_ref(&infra.jeanne.certificat),
            std::slice::from_ref(&infra.intermediaire.certificat),
        )
        .unwrap();
        assert!(validation.revoque && !validation.complete);
        assert_eq!(validation.revocation, Some(cms::iso(revocation)));
    }

    #[test]
    fn dit_ce_qui_manque() {
        let infra = infra();
        // L'autorité ne répond pas : ni OCSP, ni liste de révocation.
        infra.retirer("/ocsp/jeanne");
        infra.retirer("/intermediaire.crl");
        let erreur = ajouter(
            &infra.contrat(),
            "Contrat.pdf",
            Cible::Derniere,
            &telecharger,
            date(),
        )
        .unwrap_err();
        assert!(
            erreur.message.starts_with("La validation à long terme n'a pas pu être faite : l'autorité du certificat de « Jeanne Martin » n'a pas donné la preuve qu'il n'est pas révoqué (réponse 404"),
            "{}",
            erreur.message
        );
        // Une preuve périmée ne compte pas.
        infra.servir(
            "/ocsp/jeanne",
            reponse_ocsp(
                &infra.jeanne,
                &infra.intermediaire,
                &infra.intermediaire,
                &[],
                EtatOcsp::Bon,
                date() - 30 * 86_400,
            ),
        );
        let erreur = ajouter(
            &infra.contrat(),
            "Contrat.pdf",
            Cible::Derniere,
            &telecharger,
            date(),
        )
        .unwrap_err();
        assert!(
            erreur.message.contains("réponse OCSP périmée"),
            "{}",
            erreur.message
        );
        // Un certificat que l'autorité ne connaît pas.
        infra.servir(
            "/ocsp/jeanne",
            reponse_ocsp(
                &infra.jeanne,
                &infra.intermediaire,
                &infra.intermediaire,
                &[],
                EtatOcsp::Inconnu,
                date() - 600,
            ),
        );
        let erreur = ajouter(
            &infra.contrat(),
            "Contrat.pdf",
            Cible::Derniere,
            &telecharger,
            date(),
        )
        .unwrap_err();
        assert!(
            erreur.message.contains("certificat inconnu de l'autorité"),
            "{}",
            erreur.message
        );
        // Un certificat qui ne dit pas où vérifier sa révocation.
        let sans_adresse = Identite::emise_avec(
            &infra.intermediaire,
            CleEssai::p256("sans adresse ltv"),
            "Paul Durand",
            7,
            false,
            &[],
        );
        let signe = pdf_signe(&PdfSigne {
            signataire: &sans_adresse,
            autres: vec![&infra.intermediaire.certificat],
            sous_filtre: "ETSI.CAdES.detached",
            date: date(),
            horodatage: None,
            certification: None,
            horodatage_du_document: false,
        });
        let erreur =
            ajouter(&signe, "Contrat.pdf", Cible::Derniere, &telecharger, date()).unwrap_err();
        assert!(
            erreur.message.contains(
                "le certificat de « Paul Durand » ne dit pas où vérifier s'il est révoqué"
            ),
            "{}",
            erreur.message
        );
        // Un PDF sans signature.
        let erreur = ajouter(
            &crate::essais::pdf_herite(1, "Texte"),
            "Lettre.pdf",
            Cible::Toutes,
            &telecharger,
            date(),
        )
        .unwrap_err();
        assert!(
            erreur.message.contains("n'a pas de signature"),
            "{}",
            erreur.message
        );
    }

    #[test]
    fn signe_horodate_et_valide_d_un_coup() {
        let infra = infra();
        let cle = p256::ecdsa::SigningKey::from_slice(&sha256("jeanne ltv".as_bytes())).unwrap();
        let signataire = crate::signer::Signataire::essai_p256(
            cle,
            infra.jeanne.certificat.clone(),
            vec![infra.intermediaire.certificat.clone()],
        );
        let options = crate::signer::OptionsSignature {
            ltv: true,
            horodatage: true,
            ..crate::signer::OptionsSignature::default()
        };
        let horodater = |valeur: &[u8]| Ok(jeton_horodatage(&infra.horodatage, &[valeur], date()));
        let horodater_document =
            |morceaux: &[&[u8]]| Ok(jeton_horodatage(&infra.horodatage, morceaux, date()));
        let services = Services {
            telecharger: &telecharger,
            horodater: &horodater_document,
        };
        let valide = crate::signer::signer_et_valider(
            &crate::essais::pdf_herite(1, "Contrat"),
            "Contrat.pdf",
            &signataire,
            &options,
            date(),
            Some(&horodater),
            services,
        )
        .unwrap();
        // La signature, puis l'horodatage du document qui protège ses données de validation :
        // intacts, validés tous les deux.
        let lues = signatures(&valide, "Contrat.pdf");
        assert_eq!(
            lues.iter().map(|s| s.sorte).collect::<Vec<_>>(),
            [Sorte::Approbation, Sorte::Horodatage]
        );
        for lue in &lues {
            assert_eq!(lue.integrite, Integrite::Intacte, "{lue:?}");
            assert!(
                lue.validation.as_ref().is_some_and(|v| v.complete),
                "{lue:?}"
            );
        }
        // La validation à long terme demande l'horodatage.
        let erreur = crate::signer::signer_et_valider(
            &crate::essais::pdf_herite(1, "Contrat"),
            "Contrat.pdf",
            &signataire,
            &options,
            date(),
            None,
            services,
        )
        .unwrap_err();
        assert!(
            erreur.message.contains("demande l'horodatage"),
            "{}",
            erreur.message
        );
    }

    #[test]
    fn archive_la_validation_par_un_horodatage_du_document() {
        let infra = infra();
        let horodater =
            |morceaux: &[&[u8]]| Ok(jeton_horodatage(&infra.horodatage, morceaux, date()));
        let services = Services {
            telecharger: &telecharger,
            horodater: &horodater,
        };
        let (archive, bilan) =
            valider_et_archiver(&infra.contrat(), "Contrat.pdf", services, date()).unwrap();
        assert!(bilan.horodate);
        assert_eq!((bilan.completes, bilan.ocsp, bilan.listes), (1, 2, 1));
        // L'horodatage du document vient de la même autorité : ses preuves étaient déjà là,
        // rien n'a été redemandé.
        assert_eq!(infra.requetes().len(), 5);
        let lues = signatures(&archive, "Contrat.pdf");
        assert_eq!(lues.len(), 2);
        let (signature, horodatage) = (&lues[0], &lues[1]);
        assert_eq!(horodatage.sorte, Sorte::Horodatage);
        assert_eq!(horodatage.signataire.as_deref(), Some("Horodatage d'essai"));
        for lue in [signature, horodatage] {
            assert_eq!(lue.integrite, Integrite::Intacte, "{lue:?}");
            assert_eq!(
                lue.modifications,
                Modifications {
                    signatures: true,
                    ..Modifications::default()
                },
                "{lue:?}"
            );
            assert!(
                lue.validation.as_ref().is_some_and(|v| v.complete),
                "{lue:?}"
            );
        }
        // /VRI : une entrée par signature ; celle de l'horodatage, à l'empreinte de son jeton
        // seul (sans les zéros de remplissage).
        let document = pdf::charger(&archive, "Contrat.pdf").unwrap();
        let existant = lire_existant(&document);
        let brutes = signatures_brutes(&archive);
        let jeton = cms::premier(&brutes[1]).unwrap().brut;
        assert!(jeton.len() < brutes[1].len());
        let cle: String = sha1(jeton).iter().map(|o| format!("{o:02X}")).collect();
        assert!(existant.vri.get(cle.as_bytes()).is_ok());
        assert_eq!(existant.vri.len(), 2);
    }

    #[test]
    fn horodate_un_pdf_sans_le_signer() {
        let infra = infra();
        let horodater =
            |morceaux: &[&[u8]]| Ok(jeton_horodatage(&infra.horodatage, morceaux, date()));
        let services = Services {
            telecharger: &telecharger,
            horodater: &horodater,
        };
        let lettre = crate::essais::pdf_herite(2, "Lettre");
        // Seul : l'horodatage, qui porte sur tout le fichier.
        let horodate = horodater_octets(&lettre, "Lettre.pdf", false, services, date()).unwrap();
        let lues = signatures(&horodate, "Lettre.pdf");
        assert_eq!(lues.len(), 1);
        assert_eq!(lues[0].sorte, Sorte::Horodatage);
        assert_eq!(lues[0].integrite, Integrite::Intacte);
        assert!(lues[0].entiere);
        assert!(lues[0].date_horodatee);
        assert_eq!(lues[0].date, Some(cms::iso(date())));
        assert_eq!(lues[0].validation, None);
        assert!(infra.requetes().is_empty());
        // Validé à long terme : la chaîne de l'autorité et sa preuve s'ajoutent.
        let valide = horodater_octets(&lettre, "Lettre.pdf", true, services, date()).unwrap();
        let lue = &signatures(&valide, "Lettre.pdf")[0];
        assert_eq!(lue.integrite, Integrite::Intacte);
        assert!(
            lue.validation.as_ref().is_some_and(|v| v.complete),
            "{lue:?}"
        );
        let mut requetes = infra.requetes();
        requetes.sort();
        assert_eq!(
            requetes,
            ["GET /racine-horodatage.cer", "POST /ocsp/horodatage"]
        );
    }

    /// Pour de vrai, par Internet (lancé à la main : `cargo test --lib valide_pour_de_vrai -- --ignored
    /// --nocapture`) : un jeton d'horodatage de DigiCert, puis la chaîne de son autorité et ses
    /// preuves de non-révocation, demandées aux répondants OCSP et aux listes de DigiCert.
    #[test]
    #[ignore]
    fn valide_pour_de_vrai_l_horodatage_de_digicert() {
        let jeton =
            crate::signer::horodater(crate::signer::AUTORITE_HORODATAGE, b"Automat-PDF").unwrap();
        let horodatage = cms::horodatage(&jeton, &[b"Automat-PDF"]);
        assert_eq!(horodatage.verdict, cms::Verdict::Valide);
        let mut recherche = Recherche {
            reserve: horodatage.certificats.clone(),
            ocsp: Vec::new(),
            listes: Vec::new(),
            telecharger: Some(&telecharger),
            demandes: 0,
            maintenant: crate::signer::maintenant(),
        };
        let tete = horodatage.certificats[0].clone();
        let couverture = recherche.couvrir(std::slice::from_ref(&tete));
        for der in &couverture.certificats {
            let c = lu(der).unwrap();
            println!(
                "certificat : {} (OCSP {:?}, listes {:?})",
                nom(&c),
                c.ocsp,
                c.listes
            );
        }
        println!(
            "{} réponse(s) OCSP, {} liste(s), {} demande(s), preuve du premier : {:?}",
            couverture.ocsp.len(),
            couverture.listes.len(),
            recherche.demandes,
            couverture.preuve
        );
        assert!(couverture.manques.is_empty(), "{:?}", couverture.manques);
        assert!(couverture.certificats.len() >= 2);
        assert!(!couverture.ocsp.is_empty() || !couverture.listes.is_empty());
        // Un PDF horodaté pour de vrai par DigiCert, avec la validation à long terme : relu,
        // l'horodatage est intact et ses preuves sont complètes.
        let horodate = horodater_octets(
            &crate::essais::pdf_herite(1, "Lettre"),
            "Lettre.pdf",
            true,
            Services::internet(),
            crate::signer::maintenant(),
        )
        .unwrap();
        let lue = &crate::signatures::signatures(&horodate, "Lettre.pdf")[0];
        println!(
            "horodatage du document : {:?}, {:?}, {:?}, {} octets",
            lue.signataire,
            lue.date,
            lue.validation,
            horodate.len()
        );
        assert_eq!(lue.integrite, crate::signatures::Integrite::Intacte);
        assert!(lue.validation.as_ref().is_some_and(|v| v.complete));
        if let Ok(dossier) = std::env::var("SORTIE_HORODATAGE") {
            std::fs::write(format!("{dossier}/horodate-digicert.pdf"), &horodate).unwrap();
        }
    }
}
