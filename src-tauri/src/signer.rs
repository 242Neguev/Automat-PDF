//! Signer avec un certificat (1.0.0) : une signature numérique au format PAdES (ETSI EN 319 142,
//! niveau B-B, ou B-T horodatée), que vérifient Acrobat et les autres lecteurs de PDF.
//!
//! - **Le certificat** et sa clé viennent d'un fichier .p12 ou .pfx (`pkcs12.rs`) : RSA, ou ECDSA
//!   P-256 et P-384.
//! - **La signature** (CMS détachée, CAdES) couvre tout le fichier sauf sa propre place
//!   (/ByteRange) : empreinte SHA-256, certificat du signataire désigné par son empreinte (attribut
//!   signing-certificate-v2), certificats de sa chaîne joints. La date est celle du dictionnaire
//!   de la signature (/M), comme le veut PAdES.
//! - **Le PDF** reçoit sa signature à la suite de ses octets d'origine, qui ne changent pas : les
//!   signatures qu'il a déjà restent valables. Visible, elle montre la signature manuscrite si on
//!   en a une, le nom du signataire, la date, le motif et le lieu.
//! - **L'horodatage**, facultatif, est demandé par Internet à une autorité (RFC 3161) : seule
//!   l'empreinte de la signature lui est envoyée.
//! - **La validation à long terme** (1.1.0), facultative, avec l'horodatage : les preuves que les
//!   certificats n'étaient pas révoqués s'ajoutent au PDF signé (PAdES B-LT, `ltv.rs`), puis un
//!   horodatage du document qui les protège (B-LTA).
//! - **L'horodatage du document** (1.1.0) : un champ invisible dont la valeur est le jeton
//!   d'horodatage de tout le fichier (/DocTimeStamp, ETSI.RFC3161), sans certificat à soi.

use std::time::Duration;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, StringFormat, dictionary};
use p256::ecdsa::signature::hazmat::PrehashSigner;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::annotations::{Trace, Zone, chemin_lisse, texte_pdf};
use crate::cms;
use crate::der;
use crate::erreur::Erreur;
use crate::fichiers::{self, Nature};
use crate::formulaires::{self, NouveauChamp, SorteNouvelle};
use crate::geometrie::{Cadre, rectangle, resoudre};
use crate::operations::nom_de;
use crate::police::{chaine, largeur, police};
use crate::{pdf, pkcs12};

/// L'autorité d'horodatage : gratuite, sans compte, reconnue par Acrobat.
pub const AUTORITE_HORODATAGE: &str = "http://timestamp.digicert.com";
const DATA: &str = "1.2.840.113549.1.7.1";
const SIGNED_DATA: &str = "1.2.840.113549.1.7.2";
const CONTENT_TYPE: &str = "1.2.840.113549.1.9.3";
const MESSAGE_DIGEST: &str = "1.2.840.113549.1.9.4";
const SIGNING_CERTIFICATE_V2: &str = "1.2.840.113549.1.9.16.2.47";
const JETON_HORODATAGE: &str = "1.2.840.113549.1.9.16.2.14";
const RSA_SHA256: &str = "1.2.840.113549.1.1.11";
const ECDSA_SHA256: &str = "1.2.840.10045.4.3.2";
const RSA: &str = "1.2.840.113549.1.1.1";
const EC: &str = "1.2.840.10045.2.1";
const P256: &str = "1.2.840.10045.3.1.7";
const P384: &str = "1.3.132.0.34";
/// Nombre écrit dans /ByteRange avant de connaître les vraies plages (dix chiffres).
const RESERVE: i64 = 9_999_999_999;
/// Place de la signature, en octets : la structure et la signature, plus les certificats joints,
/// plus le jeton d'horodatage.
const PLACE_DE_BASE: usize = 4096;
const PLACE_HORODATAGE: usize = 12_288;
/// Ce qui horodate une signature : la valeur de la signature en entrée, le jeton d'horodatage (DER) en sortie.
type Horodateur<'a> = &'a dyn Fn(&[u8]) -> Result<Vec<u8>, Erreur>;
/// Ce qui horodate un document : les morceaux signés (tout le fichier, hors de la place du jeton)
/// en entrée, le jeton d'horodatage (DER) en sortie.
pub(crate) type HorodateurDocument<'a> = &'a dyn Fn(&[&[u8]]) -> Result<Vec<u8>, Erreur>;
/// Place réservée à l'horodatage d'un document, en octets : le jeton et les certificats de
/// l'autorité.
const PLACE_DOCUMENT: usize = 16_384;
/// Points d'une signature manuscrite dessinés au plus (un dessin piégé reste léger).
const POINTS_MAX: usize = 20_000;

/// La clé privée du certificat : lue dans un fichier .p12 ou .pfx, ou gardée par le système
/// (trousseau de macOS, magasin de Windows), qui signe lui-même.
enum Cle {
    Rsa(Box<rsa::PrivateKey>),
    P256(Box<p256::ecdsa::SigningKey>),
    P384(Box<p384::ecdsa::SigningKey>),
    Systeme(Box<crate::certificats_systeme::CleSysteme>),
}

/// Le certificat qui signe : sa clé, son certificat, et ceux de sa chaîne (dans le fichier).
pub(crate) struct Signataire {
    cle: Cle,
    certificat: Vec<u8>,
    chaine: Vec<Vec<u8>>,
}

#[cfg(test)]
impl Signataire {
    /// Un signataire d'essai : une clé P-256, son certificat et ceux de sa chaîne.
    pub(crate) fn essai_p256(
        cle: p256::ecdsa::SigningKey,
        certificat: Vec<u8>,
        chaine: Vec<Vec<u8>>,
    ) -> Self {
        Self {
            cle: Cle::P256(Box::new(cle)),
            certificat,
            chaine,
        }
    }
}

/// Ce que l'interface montre d'un certificat.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InfosCertificat {
    /// Le nom du signataire (nom commun, sinon prénom et nom, organisation…).
    pub nom: String,
    pub organisation: Option<String>,
    pub courriel: Option<String>,
    /// L'autorité qui l'a émis.
    pub emetteur: Option<String>,
    /// Ses dates de validité (ISO 8601).
    pub debut: Option<String>,
    pub fin: Option<String>,
    pub expire: bool,
    pub pas_encore_valable: bool,
    /// Émis par lui-même : les lecteurs de PDF ne le reconnaîtront pas d'office.
    pub autosigne: bool,
    /// Sa clé (« RSA 2048 bits », « ECDSA P-256 »).
    pub cle: String,
    /// Il dit où vérifier s'il est révoqué (OCSP, liste de révocation) : la validation à long
    /// terme est possible.
    pub revocation: bool,
}

/// Une valeur aléatoire du système, pour masquer le calcul de la signature RSA.
struct Aleatoire;

impl rsa::rand_core::TryRng for Aleatoire {
    type Error = getrandom::Error;

    fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
        let mut octets = [0; 4];
        self.try_fill_bytes(&mut octets)?;
        Ok(u32::from_le_bytes(octets))
    }

    fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
        let mut octets = [0; 8];
        self.try_fill_bytes(&mut octets)?;
        Ok(u64::from_le_bytes(octets))
    }

    fn try_fill_bytes(&mut self, sortie: &mut [u8]) -> Result<(), Self::Error> {
        getrandom::fill(sortie)
    }
}

impl rsa::rand_core::TryCryptoRng for Aleatoire {}

fn sha256(donnees: &[u8]) -> Vec<u8> {
    Sha256::digest(donnees).to_vec()
}

fn sans_cle() -> Erreur {
    Erreur::simple("Ce fichier ne contient pas de clé privée : il ne permet pas de signer.")
}

/// Un entier d'une structure de clé.
fn entier<'a>(element: Option<cms::Tlv<'a>>) -> Result<&'a [u8], Erreur> {
    element
        .as_ref()
        .and_then(cms::entier_positif)
        .ok_or_else(sans_cle)
}

/// La clé privée d'une structure PKCS #8 (PrivateKeyInfo) : RSA, ou ECDSA P-256 ou P-384.
fn cle_privee(pkcs8: &[u8]) -> Result<Cle, Erreur> {
    let info = cms::premier(pkcs8).ok_or_else(sans_cle)?;
    let mut parties = info.enfants();
    let _version = parties.next();
    let algorithme = parties.next().ok_or_else(sans_cle)?;
    let mut champs = algorithme.enfants();
    let sorte = champs.next().and_then(|o| cms::oid(&o)).unwrap_or_default();
    let courbe = champs.next().and_then(|o| cms::oid(&o));
    let secret = parties
        .next()
        .filter(|t| t.est(4))
        .map(|t| cms::octets_de(&t))
        .ok_or_else(sans_cle)?;
    let structure = cms::premier(&secret).ok_or_else(sans_cle)?;
    match sorte.as_str() {
        RSA => {
            // RSAPrivateKey : version, n, e, d, p, q, (les exposants et le coefficient).
            let mut nombres = structure.enfants();
            let _version = nombres.next();
            let grand = |octets: &[u8]| rsa::BoxedUint::from_be_slice_vartime(octets);
            let (n, e, d) = (
                entier(nombres.next())?,
                entier(nombres.next())?,
                entier(nombres.next())?,
            );
            let (p, q) = (entier(nombres.next())?, entier(nombres.next())?);
            let composantes = || (grand(n), grand(e), grand(d), vec![grand(p), grand(q)]);
            let (n1, e1, d1, premiers) = composantes();
            let cle = rsa::PrivateKey::from_components(n1, e1, d1, premiers).or_else(|_| {
                let (n2, e2, d2, premiers) = composantes();
                rsa::PrivateKey::from_components_with_wide_primes(n2, e2, d2, premiers)
            });
            cle.map(|cle| Cle::Rsa(Box::new(cle)))
                .map_err(|_| Erreur::simple("La clé RSA de ce certificat est illisible."))
        }
        EC => {
            // ECPrivateKey : version, la clé (OCTET STRING), [0] la courbe, [1] la clé publique.
            let mut champs = structure.enfants();
            let _version = champs.next();
            let cle = champs
                .next()
                .filter(|t| t.est(4))
                .map(|t| t.contenu)
                .ok_or_else(sans_cle)?;
            let courbe = courbe.or_else(|| {
                champs
                    .find(|t| t.contexte(0))
                    .and_then(|t| t.enfants().next())
                    .and_then(|o| cms::oid(&o))
            });
            let illisible = |_| Erreur::simple("La clé ECDSA de ce certificat est illisible.");
            match courbe.as_deref() {
                Some(P256) => Ok(Cle::P256(Box::new(
                    p256::ecdsa::SigningKey::from_slice(cle).map_err(illisible)?,
                ))),
                Some(P384) => Ok(Cle::P384(Box::new(
                    p384::ecdsa::SigningKey::from_slice(cle).map_err(illisible)?,
                ))),
                autre => Err(Erreur::simple(format!(
                    "La courbe de la clé de ce certificat ({}) n'est pas prise en charge : \
                     seules P-256 et P-384 le sont.",
                    autre.unwrap_or("inconnue")
                ))),
            }
        }
        autre => Err(Erreur::simple(format!(
            "La clé de ce certificat ({autre}) n'est pas prise en charge : seules RSA et ECDSA le sont."
        ))),
    }
}

impl Cle {
    /// La clé publique, comme l'écrit un certificat (module RSA, point de la courbe).
    fn publique(&self) -> Vec<u8> {
        use rsa::traits::PublicKeyParts;
        match self {
            Cle::Rsa(cle) => cle.n().to_be_bytes().to_vec(),
            Cle::P256(cle) => cle.verifying_key().to_sec1_bytes().to_vec(),
            Cle::P384(cle) => cle.verifying_key().to_sec1_bytes().to_vec(),
            Cle::Systeme(_) => Vec::new(),
        }
    }

    /// La clé est-elle celle du certificat ?
    fn correspond(&self, certificat: &cms::Certificat) -> bool {
        let publique = certificat.cle();
        match self {
            Cle::Rsa(_) => {
                // RSAPublicKey : le module, puis l'exposant.
                let module = cms::premier(publique.octets)
                    .and_then(|t| t.enfants().next())
                    .and_then(|t| cms::entier_positif(&t).map(<[u8]>::to_vec));
                let attendu = self.publique();
                let attendu = attendu
                    .iter()
                    .copied()
                    .skip_while(|&o| o == 0)
                    .collect::<Vec<_>>();
                publique.algorithme == RSA && module.as_deref() == Some(attendu.as_slice())
            }
            Cle::P256(cle) => p256::ecdsa::VerifyingKey::from_sec1_bytes(publique.octets)
                .is_ok_and(|v| &v == cle.verifying_key()),
            Cle::P384(cle) => p384::ecdsa::VerifyingKey::from_sec1_bytes(publique.octets)
                .is_ok_and(|v| &v == cle.verifying_key()),
            // Le système donne la clé avec son certificat.
            Cle::Systeme(_) => true,
        }
    }

    /// L'algorithme de la signature, avec SHA-256.
    fn algorithme(&self) -> Vec<u8> {
        match self {
            Cle::Rsa(_) => der::sequence(&[&der::oid(RSA_SHA256), &der::nul()]),
            Cle::Systeme(cle) if cle.rsa() => der::sequence(&[&der::oid(RSA_SHA256), &der::nul()]),
            Cle::P256(_) | Cle::P384(_) | Cle::Systeme(_) => {
                der::sequence(&[&der::oid(ECDSA_SHA256)])
            }
        }
    }

    /// Signe l'empreinte SHA-256 `empreinte`.
    fn signer(&self, empreinte: &[u8]) -> Result<Vec<u8>, Erreur> {
        let echec = || Erreur::simple("La signature n'a pas pu être calculée avec cette clé.");
        match self {
            Cle::Rsa(cle) => cle
                .pkcs1v15_sign_prehash_with_rng::<Sha256, _>(&mut Aleatoire, empreinte)
                .map_err(|_| echec()),
            Cle::P256(cle) => {
                let signature: p256::ecdsa::Signature =
                    cle.sign_prehash(empreinte).map_err(|_| echec())?;
                Ok(signature.to_der().to_bytes().to_vec())
            }
            Cle::P384(cle) => {
                let signature: p384::ecdsa::Signature =
                    cle.sign_prehash(empreinte).map_err(|_| echec())?;
                Ok(signature.to_der().to_bytes().to_vec())
            }
            Cle::Systeme(cle) => cle.signer(empreinte),
        }
    }
}

/// Ouvre un certificat .p12 ou .pfx : sa clé, le certificat qui va avec, et sa chaîne.
pub(crate) fn ouvrir(octets: &[u8], mot_de_passe: &str) -> Result<Signataire, Erreur> {
    let contenu = pkcs12::lire(octets, mot_de_passe)?;
    let cle = cle_privee(contenu.cle.as_deref().ok_or_else(sans_cle)?)?;
    let rang = contenu
        .certificats
        .iter()
        .position(|der| {
            cms::premier(der)
                .and_then(cms::certificat)
                .is_some_and(|c| cle.correspond(&c))
        })
        .ok_or_else(|| {
            Erreur::simple(
                "Ce fichier n'a pas le certificat de sa clé : il ne permet pas de signer.",
            )
        })?;
    let mut certificats = contenu.certificats;
    let certificat = certificats.remove(rang);
    certificats.dedup();
    certificats.retain(|autre| *autre != certificat);
    Ok(Signataire {
        cle,
        certificat,
        chaine: certificats,
    })
}

/// Le signataire d'un certificat de l'ordinateur : la clé que garde le système, le certificat et sa chaîne.
pub(crate) fn depuis_le_systeme(
    cle: crate::certificats_systeme::CleSysteme,
    certificat: Vec<u8>,
    chaine: Vec<Vec<u8>>,
) -> Signataire {
    Signataire {
        cle: Cle::Systeme(Box::new(cle)),
        certificat,
        chaine,
    }
}

/// Le certificat lu : ce que l'interface en montre, à la date `maintenant` (secondes depuis 1970).
pub(crate) fn infos(signataire: &Signataire, maintenant: i64) -> InfosCertificat {
    infos_du_certificat(&signataire.certificat, maintenant)
}

/// Ce que l'interface montre du certificat `der`, à la date `maintenant` (secondes depuis 1970).
pub(crate) fn infos_du_certificat(der: &[u8], maintenant: i64) -> InfosCertificat {
    let lu = cms::premier(der).and_then(cms::certificat);
    let Some(certificat) = lu else {
        return InfosCertificat {
            nom: "?".into(),
            organisation: None,
            courriel: None,
            emetteur: None,
            debut: None,
            fin: None,
            expire: false,
            pas_encore_valable: false,
            autosigne: false,
            cle: String::new(),
            revocation: false,
        };
    };
    InfosCertificat {
        nom: certificat.sujet.lisible().unwrap_or_else(|| "?".into()),
        organisation: certificat
            .sujet
            .attribut(cms::ORGANISATION)
            .map(String::from),
        courriel: certificat.courriel(),
        emetteur: certificat.emetteur.lisible(),
        debut: certificat.debut.map(cms::iso),
        fin: certificat.fin.map(cms::iso),
        expire: certificat.fin.is_some_and(|fin| fin < maintenant),
        pas_encore_valable: certificat.debut.is_some_and(|debut| debut > maintenant),
        autosigne: certificat.emetteur == certificat.sujet,
        cle: cms::nom_de_cle(&certificat.cle()),
        revocation: !certificat.ocsp.is_empty() || !certificat.listes.is_empty(),
    }
}

impl Signataire {
    /// Le nom du signataire, tel que le certificat le donne.
    fn nom(&self) -> String {
        cms::premier(&self.certificat)
            .and_then(cms::certificat)
            .and_then(|c| c.sujet.lisible())
            .unwrap_or_default()
    }

    /// Les attributs signés de PAdES : type de contenu, empreinte des données, certificat du
    /// signataire (son empreinte SHA-256, son émetteur et son numéro). Pas d'attribut de date.
    fn attributs(&self, empreinte: &[u8]) -> Result<Vec<u8>, Erreur> {
        let certificat = cms::premier(&self.certificat)
            .and_then(cms::certificat)
            .ok_or_else(|| Erreur::simple("Le certificat est illisible."))?;
        let emetteur_serie = der::sequence(&[
            &der::sequence(&[&der::contexte(4, certificat.emetteur_der)]),
            &der::entier(certificat.serie),
        ]);
        let identifiant =
            der::sequence(&[&der::octets(&sha256(&self.certificat)), &emetteur_serie]);
        Ok(der::ensemble(&[
            &der::sequence(&[&der::oid(CONTENT_TYPE), &der::ensemble(&[&der::oid(DATA)])]),
            &der::sequence(&[
                &der::oid(MESSAGE_DIGEST),
                &der::ensemble(&[&der::octets(empreinte)]),
            ]),
            &der::sequence(&[
                &der::oid(SIGNING_CERTIFICATE_V2),
                &der::ensemble(&[&der::sequence(&[&der::sequence(&[&identifiant])])]),
            ]),
        ]))
    }

    /// La signature CMS détachée des données dont l'empreinte SHA-256 est `empreinte` ;
    /// `horodater` demande, s'il est donné, le jeton d'horodatage de la valeur de la signature.
    pub(crate) fn cms(
        &self,
        empreinte: &[u8],
        horodater: Option<Horodateur<'_>>,
    ) -> Result<Vec<u8>, Erreur> {
        let attributs = self.attributs(empreinte)?;
        let valeur = self.cle.signer(&sha256(&attributs))?;
        let certificat = cms::premier(&self.certificat)
            .and_then(cms::certificat)
            .ok_or_else(|| Erreur::simple("Le certificat est illisible."))?;
        // Les attributs, [0] IMPLICIT à la place du SET qui a été signé.
        let implicites = [&[0xa0][..], &attributs[1..]].concat();
        let mut info = vec![
            der::petit(1),
            der::sequence(&[certificat.emetteur_der, &der::entier(certificat.serie)]),
            der::sha256(),
            implicites,
            self.cle.algorithme(),
            der::octets(&valeur),
        ];
        if let Some(horodater) = horodater {
            let jeton = horodater(&valeur)?;
            info.push(der::tlv(
                0xa1,
                &der::sequence(&[&der::oid(JETON_HORODATAGE), &der::ensemble(&[&jeton])]),
            ));
        }
        let references: Vec<&[u8]> = info.iter().map(Vec::as_slice).collect();
        let info = der::sequence(&references);
        let mut certificats = self.certificat.clone();
        for autre in &self.chaine {
            certificats.extend_from_slice(autre);
        }
        let donnees_signees = der::sequence(&[
            &der::petit(1),
            &der::ensemble(&[&der::sha256()]),
            &der::sequence(&[&der::oid(DATA)]),
            &der::contexte(0, &certificats),
            &der::ensemble(&[&info]),
        ]);
        Ok(der::sequence(&[
            &der::oid(SIGNED_DATA),
            &der::contexte(0, &donnees_signees),
        ]))
    }

    /// La place à réserver dans le PDF pour la signature, en octets.
    fn place(&self, horodatage: bool) -> usize {
        PLACE_DE_BASE
            + self.certificat.len()
            + self.chaine.iter().map(Vec::len).sum::<usize>()
            + if horodatage { PLACE_HORODATAGE } else { 0 }
    }
}

/// Le jeton d'horodatage (RFC 3161) de `donnees`, demandé à l'autorité `adresse` : seule leur
/// empreinte SHA-256 lui est envoyée. Le jeton reçu est vérifié avant d'être gardé.
pub(crate) fn horodater(adresse: &str, donnees: &[u8]) -> Result<Vec<u8>, Erreur> {
    horodater_morceaux(adresse, &[donnees])
}

/// Le jeton d'horodatage de `morceaux`, mis bout à bout (le fichier d'un document, hors de la
/// place du jeton) ; comme `horodater`.
pub(crate) fn horodater_morceaux(adresse: &str, morceaux: &[&[u8]]) -> Result<Vec<u8>, Erreur> {
    let echec = |detail: String| {
        Erreur::simple(format!(
            "L'horodatage n'a pas pu être obtenu ({detail}). Vérifiez la connexion à Internet, ou \
             signez sans horodatage."
        ))
    };
    let mut numero = [0u8; 8];
    getrandom::fill(&mut numero).map_err(|e| echec(e.to_string()))?;
    numero[0] &= 0x7f;
    let mut calcul = Sha256::new();
    for morceau in morceaux {
        calcul.update(morceau);
    }
    let demande = der::sequence(&[
        &der::petit(1),
        &der::sequence(&[&der::sha256(), &der::octets(&calcul.finalize())]),
        &der::entier(&numero),
        &der::booleen(true),
    ]);
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!("Automat-PDF/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| echec(e.to_string()))?;
    let reponse = client
        .post(adresse)
        .header(reqwest::header::CONTENT_TYPE, "application/timestamp-query")
        .body(demande)
        .send()
        .map_err(|e| echec(e.to_string()))?;
    if !reponse.status().is_success() {
        return Err(echec(format!("réponse {}", reponse.status())));
    }
    let octets = reponse.bytes().map_err(|e| echec(e.to_string()))?;
    // TimeStampResp : l'état (0 ou 1 : accordé), puis le jeton.
    let reponse = cms::premier(&octets).ok_or_else(|| echec("réponse illisible".into()))?;
    let mut parties = reponse.enfants();
    let etat = parties
        .next()
        .and_then(|t| t.enfants().next())
        .and_then(|t| cms::entier_positif(&t).map(<[u8]>::to_vec))
        .ok_or_else(|| echec("réponse illisible".into()))?;
    if etat.iter().any(|&o| o > 1) || etat.len() > 1 {
        return Err(echec("demande refusée par l'autorité".into()));
    }
    let jeton = parties
        .next()
        .map(|t| t.brut.to_vec())
        .ok_or_else(|| echec("jeton absent".into()))?;
    match cms::horodatage(&jeton, morceaux).verdict {
        cms::Verdict::Valide => Ok(jeton),
        _ => Err(echec("jeton qui ne correspond pas".into())),
    }
}

/// La place d'une signature visible : sa page (à partir de 0 ; -1 : la dernière) et sa place sur
/// la page affichée, en fractions de sa largeur et de sa hauteur.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaceSignature {
    pub page: i64,
    pub x: f64,
    pub y: f64,
    pub largeur: f64,
    pub hauteur: f64,
}

/// Où et comment signer.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionsSignature {
    /// La signature visible, à cette place ; aucune : invisible (sauf dans un champ).
    #[serde(default)]
    pub place: Option<PlaceSignature>,
    /// Un champ de signature du PDF, vide, où signer (son nom complet).
    #[serde(default)]
    pub champ: Option<String>,
    #[serde(default)]
    pub motif: String,
    #[serde(default)]
    pub lieu: String,
    /// La signature manuscrite à montrer dans la signature visible.
    #[serde(default)]
    pub trace: Option<Trace>,
    /// La date à montrer, écrite à l'heure de l'ordinateur (« 30/11/2026 à 14:05 »).
    #[serde(default)]
    pub date_affichee: String,
    /// Horodater par Internet.
    #[serde(default)]
    pub horodatage: bool,
    /// Certifier le document (1.1.0) : la signature de l'auteur, la première du document, qui
    /// fixe les modifications permises ensuite : 1 aucune ; 2 remplir et signer ; 3 aussi commenter.
    #[serde(default)]
    pub certification: Option<u8>,
    /// Ajouter la validation à long terme (1.1.0) : les preuves que les certificats n'étaient
    /// pas révoqués, demandées par Internet ; elle demande l'horodatage.
    #[serde(default)]
    pub ltv: bool,
}

/// Une date PDF, en temps universel : « D:20261130130500Z ».
fn date_pdf(secondes: i64) -> String {
    let chiffres: String = cms::iso(secondes)
        .chars()
        .filter(char::is_ascii_digit)
        .collect();
    format!("D:{chiffres}Z")
}

/// Un texte qui tient dans `largeur_max` points à cette taille, coupé d'un « … » sinon.
fn ajuster(texte: &str, taille: f64, largeur_max: f64) -> String {
    if largeur(texte, false, taille) <= largeur_max {
        return texte.to_string();
    }
    let mut coupe: String = texte.to_string();
    while !coupe.is_empty() && largeur(&format!("{coupe}…"), false, taille) > largeur_max {
        coupe.pop();
    }
    format!("{}…", coupe.trim_end())
}

/// L'apparence d'une signature visible de `l` × `h` points : à gauche, la signature manuscrite (ou
/// le nom du signataire, en grand) ; à droite, « Signé numériquement par », le nom, la date, le
/// motif et le lieu.
fn apparence(l: f64, h: f64, nom: &str, details: &[String], trace: Option<&Trace>) -> Stream {
    let mut dessin = String::from("q\n");
    let marge = (h * 0.08).clamp(1.0, 6.0);
    let gauche_l = (l * 0.42).max(0.0);
    let texte_x = gauche_l + marge;
    let texte_l = (l - texte_x - marge).max(1.0);
    // La signature manuscrite, sans déformation, dans la partie gauche.
    match trace.filter(|t| t.traits.iter().any(|trait_| !trait_.is_empty())) {
        Some(trace) => {
            let (zone_l, zone_h) = (
                (gauche_l - 2.0 * marge).max(1.0),
                (h - 2.0 * marge).max(1.0),
            );
            let proportion = trace.proportion.clamp(0.2, 20.0);
            let (dl, dh) = if zone_l / zone_h > proportion {
                (zone_h * proportion, zone_h)
            } else {
                (zone_l, zone_l / proportion)
            };
            let (x0, y0) = (marge + (zone_l - dl) / 2.0, marge + (zone_h - dh) / 2.0);
            let epaisseur = (trace.epaisseur * dh).clamp(0.3, 6.0);
            dessin.push_str(&format!("0.08 0.18 0.45 RG {epaisseur:.3} w 1 J 1 j\n"));
            let mut restants = POINTS_MAX;
            for trait_ in &trace.traits {
                let points: Vec<(f64, f64)> = trait_
                    .iter()
                    .filter(|p| p.x.is_finite() && p.y.is_finite())
                    .take(restants)
                    .map(|p| {
                        (
                            x0 + p.x.clamp(0.0, 1.0) * dl,
                            y0 + (1.0 - p.y.clamp(0.0, 1.0)) * dh,
                        )
                    })
                    .collect();
                restants = restants.saturating_sub(points.len());
                if !points.is_empty() {
                    dessin.push_str(&chemin_lisse(&points));
                    dessin.push_str("S\n");
                }
            }
        }
        None => {
            // Le nom, aussi grand que la partie gauche le permet (deux lignes au plus).
            let mots: Vec<&str> = nom.split_whitespace().collect();
            let lignes: Vec<String> =
                if mots.len() >= 2 && largeur(nom, false, h * 0.32) > gauche_l - 2.0 * marge {
                    let moitie = mots.len().div_ceil(2);
                    vec![mots[..moitie].join(" "), mots[moitie..].join(" ")]
                } else {
                    vec![nom.to_string()]
                };
            let plus_large = lignes
                .iter()
                .map(|ligne| largeur(ligne, false, 1.0))
                .fold(0.0, f64::max)
                .max(0.01);
            let taille = ((gauche_l - 2.0 * marge) / plus_large)
                .min((h - 2.0 * marge) / (1.15 * lignes.len() as f64))
                .clamp(4.0, 28.0);
            let total = taille * 1.15 * lignes.len() as f64;
            let mut y = (h + total) / 2.0 - taille;
            for ligne in &lignes {
                dessin.push_str(&format!(
                    "BT 0.08 0.18 0.45 rg /F1 {taille:.2} Tf {:.2} {y:.2} Td {} Tj ET\n",
                    marge,
                    chaine(ligne)
                ));
                y -= taille * 1.15;
            }
        }
    }
    // Les détails, à droite : la taille qui fait tenir toutes les lignes.
    let taille = ((h - 2.0 * marge) / (1.2 * details.len().max(1) as f64)).clamp(3.0, 10.0);
    let mut y = h - marge - taille;
    for ligne in details {
        let ligne = ajuster(ligne, taille, texte_l);
        dessin.push_str(&format!(
            "BT 0 g /F1 {taille:.2} Tf {texte_x:.2} {y:.2} Td {} Tj ET\n",
            chaine(&ligne)
        ));
        y -= taille * 1.2;
    }
    dessin.push_str("Q\n");
    Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), Object::Real(l as f32), Object::Real(h as f32)],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => police(false) } },
        },
        dessin.into_bytes(),
    )
}

/// Le PDF interdit-il toute modification après sa certification (DocMDP, permission 1) ?
fn certifie_sans_modification(document: &Document) -> bool {
    let dictionnaire = |objet: &Object| resoudre(document, objet).as_dict().ok().cloned();
    let Some(signature) = document
        .catalog()
        .ok()
        .and_then(|catalogue| catalogue.get(b"Perms").ok().cloned())
        .and_then(|perms| dictionnaire(&perms))
        .and_then(|perms| perms.get(b"DocMDP").ok().cloned())
        .and_then(|signature| dictionnaire(&signature))
    else {
        return false;
    };
    let Some(Object::Array(references)) = signature
        .get(b"Reference")
        .ok()
        .map(|o| resoudre(document, o))
    else {
        return false;
    };
    references.iter().any(|reference| {
        dictionnaire(reference)
            .and_then(|r| r.get(b"TransformParams").ok().cloned())
            .and_then(|parametres| dictionnaire(&parametres))
            .and_then(|parametres| parametres.get(b"P").ok().and_then(|p| p.as_i64().ok()))
            == Some(1)
    })
}

/// Signe le PDF `octets` (son nom pour les messages) : la signature est ajoutée à la suite du
/// fichier, ses octets d'origine ne changent pas. `maintenant` : la date de la signature (secondes
/// depuis 1970) ; `horodater` : la demande d'un jeton d'horodatage, si on en veut un.
pub(crate) fn signer_pdf(
    octets: &[u8],
    nom: &str,
    signataire: &Signataire,
    options: &OptionsSignature,
    maintenant: i64,
    horodater: Option<Horodateur<'_>>,
) -> Result<Vec<u8>, Erreur> {
    let base = pdf::charger(octets, nom)?;
    if base.trailer.has(b"Encrypt") || base.is_encrypted() {
        return Err(Erreur::simple(format!(
            "« {nom} » est chiffré (ses droits sont restreints) : retirez d'abord sa protection avec \
             l'outil « Mot de passe », puis signez la copie."
        )));
    }
    if certifie_sans_modification(&base) {
        return Err(Erreur::simple(format!(
            "« {nom} » a été certifié sans modification permise : une nouvelle signature n'y est \
             pas possible."
        )));
    }
    if let Some(niveau) = options.certification {
        if !(1..=3).contains(&niveau) {
            return Err(Erreur::simple(
                "Les modifications permises par une certification vont de 1 à 3.",
            ));
        }
        if !crate::signatures::signatures(octets, nom).is_empty() {
            return Err(Erreur::simple(format!(
                "« {nom} » porte déjà une signature : seule la première signature d'un document \
                 peut le certifier. Signez-le sans le certifier."
            )));
        }
    }
    let mut document = base.clone();
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    if pages.is_empty() {
        return Err(Erreur::simple(format!("« {nom} » n'a aucune page.")));
    }
    // Le champ où signer : celui du PDF, ou un nouveau, visible à sa place ou invisible.
    let (champ, widget) = match &options.champ {
        Some(nom_champ) => {
            formulaires::champ_de_signature_vide(&document, nom_champ).ok_or_else(|| {
                Erreur::simple(format!(
                    "« {nom} » n'a pas de champ de signature vide « {nom_champ} »."
                ))
            })?
        }
        None => {
            let (page, zone) = match options.place {
                Some(place) => {
                    let rang = if place.page < 0 {
                        pages.len() - 1
                    } else {
                        (place.page as usize).min(pages.len() - 1)
                    };
                    let cadre = document
                        .get_dictionary(pages[rang])
                        .map(|p| Cadre::de_page(&document, p))
                        .map_err(|_| Erreur::simple("Une page n'a pas pu être lue."))?;
                    let (largeur, hauteur) = cadre.taille_vue();
                    let zone = Zone {
                        x: place.x.clamp(0.0, 1.0) * largeur,
                        y: place.y.clamp(0.0, 1.0) * hauteur,
                        largeur: place.largeur.clamp(0.0, 1.0) * largeur,
                        hauteur: place.hauteur.clamp(0.0, 1.0) * hauteur,
                    };
                    (rang, zone)
                }
                None => (
                    0,
                    Zone {
                        x: 0.0,
                        y: 0.0,
                        largeur: 0.0,
                        hauteur: 0.0,
                    },
                ),
            };
            nouveau_champ(&mut document, page, zone, "Signature")?
        }
    };
    let signataire_nom = signataire.nom();
    // Le dictionnaire de la signature, sa place réservée : /ByteRange et /Contents, remplis après.
    let place = signataire.place(horodater.is_some());
    let mut signature = dictionary! {
        "Type" => "Sig",
        "Filter" => "Adobe.PPKLite",
        "SubFilter" => "ETSI.CAdES.detached",
        "ByteRange" => vec![0.into(), RESERVE.into(), RESERVE.into(), RESERVE.into()],
        "Contents" => Object::String(vec![0; place], StringFormat::Hexadecimal),
        "M" => texte_pdf(&date_pdf(maintenant)),
        "Prop_Build" => dictionary! { "App" => dictionary! { "Name" => "Automat-PDF" } },
    };
    if !signataire_nom.is_empty() {
        signature.set("Name", texte_pdf(&signataire_nom));
    }
    if !options.motif.trim().is_empty() {
        signature.set("Reason", texte_pdf(options.motif.trim()));
    }
    if !options.lieu.trim().is_empty() {
        signature.set("Location", texte_pdf(options.lieu.trim()));
    }
    if let Some(niveau) = options.certification {
        // La certification (DocMDP) : les modifications permises ensuite.
        signature.set(
            "Reference",
            vec![
                dictionary! {
                    "Type" => "SigRef",
                    "TransformMethod" => "DocMDP",
                    "TransformParams" => dictionary! {
                        "Type" => "TransformParams",
                        "P" => i64::from(niveau),
                        "V" => "1.2",
                    },
                }
                .into(),
            ],
        );
    }
    let id_signature = document.add_object(signature);
    if options.certification.is_some() {
        // Le catalogue désigne la signature qui certifie le document.
        let racine = document
            .trailer
            .get(b"Root")
            .and_then(Object::as_reference)
            .map_err(|_| Erreur::simple("Le catalogue du PDF est illisible."))?;
        // Les autres permissions du PDF (les droits d'usage d'Adobe, /UR3) restent.
        let mut permissions = match document
            .get_dictionary(racine)
            .and_then(|catalogue| catalogue.get(b"Perms"))
        {
            Ok(Object::Dictionary(existant)) => existant.clone(),
            Ok(Object::Reference(id)) => document.get_dictionary(*id).cloned().unwrap_or_default(),
            _ => Dictionary::new(),
        };
        permissions.set("DocMDP", Object::Reference(id_signature));
        document
            .get_dictionary_mut(racine)
            .map_err(|_| Erreur::simple("Le catalogue du PDF est illisible."))?
            .set("Perms", permissions);
    }
    // L'apparence de la signature, si son widget a une place.
    let rect = document
        .get_dictionary(widget)
        .ok()
        .and_then(|w| w.get(b"Rect").ok())
        .and_then(|r| rectangle(&document, r));
    if let Some([x0, y0, x1, y1]) = rect
        && x1 - x0 >= 1.0
        && y1 - y0 >= 1.0
    {
        let entete = if options.certification.is_some() {
            "Certifié numériquement par"
        } else {
            "Signé numériquement par"
        };
        let mut details = vec![entete.to_string(), signataire_nom.clone()];
        if !options.date_affichee.trim().is_empty() {
            details.push(format!("Le {}", options.date_affichee.trim()));
        }
        if !options.motif.trim().is_empty() {
            details.push(format!("Motif : {}", options.motif.trim()));
        }
        if !options.lieu.trim().is_empty() {
            details.push(format!("Lieu : {}", options.lieu.trim()));
        }
        let flux = apparence(
            x1 - x0,
            y1 - y0,
            &signataire_nom,
            &details,
            options.trace.as_ref(),
        );
        let id = document.add_object(flux);
        if let Ok(widget) = document.get_dictionary_mut(widget) {
            widget.set("AP", dictionary! { "N" => Object::Reference(id) });
        }
    }
    remplir_le_champ(&mut document, champ, id_signature);
    let mut ecrit = pdf::ecrire_a_la_suite(octets, &base, document)?;
    remplir_la_place(&mut ecrit, octets.len(), place, |morceaux| {
        let mut calcul = Sha256::new();
        for morceau in morceaux {
            calcul.update(morceau);
        }
        signataire.cms(&calcul.finalize(), horodater)
    })?;
    Ok(ecrit)
}

/// Un nouveau champ de signature, à cette place de cette page (invisible si la zone est vide) :
/// le champ et son widget.
fn nouveau_champ(
    document: &mut Document,
    page: usize,
    zone: Zone,
    nom: &str,
) -> Result<(ObjectId, ObjectId), Erreur> {
    let noms = formulaires::creer_champs(
        document,
        &[NouveauChamp {
            page,
            zone,
            genre: SorteNouvelle::Signature,
            nom: nom.into(),
            multiligne: false,
            obligatoire: false,
            taille: 0.0,
            alignement: 0,
            longueur_max: None,
            peigne: false,
            options: Vec::new(),
            saisie_libre: false,
            valeur: String::new(),
            bordure: false,
        }],
    )?;
    formulaires::champ_de_signature_vide(document, &noms[0])
        .ok_or_else(|| Erreur::simple("Le champ de la signature n'a pas pu être créé."))
}

/// Le champ reçoit sa signature (`valeur`) ; le formulaire dit qu'il a des signatures, et qu'il
/// ne s'écrit plus qu'à la suite.
fn remplir_le_champ(document: &mut Document, champ: ObjectId, valeur: ObjectId) {
    if let Ok(champ) = document.get_dictionary_mut(champ) {
        champ.set("V", Object::Reference(valeur));
        champ.remove(b"Lock");
    }
    let formulaire = document
        .catalog()
        .ok()
        .and_then(|c| c.get(b"AcroForm").ok())
        .and_then(|o| o.as_reference().ok());
    if let Some(id) = formulaire
        && let Ok(formulaire) = document.get_dictionary_mut(id)
    {
        formulaire.set("SigFlags", 3);
    }
}

/// Horodate le document (PAdES, ETSI EN 319 142-1, 5.4.3) : un champ de signature invisible,
/// « Horodatage », dont la valeur est le jeton d'horodatage (RFC 3161) de tout le fichier, hors
/// de sa place ; ajouté à la suite, ce qui précède reste intact. Permis même après une
/// certification qui n'autorise aucune modification (ISO 32000-2, 12.8.2.2.2).
pub(crate) fn horodater_document(
    octets: &[u8],
    nom: &str,
    horodater: HorodateurDocument<'_>,
) -> Result<Vec<u8>, Erreur> {
    let base = pdf::charger(octets, nom)?;
    if base.trailer.has(b"Encrypt") || base.is_encrypted() {
        return Err(Erreur::simple(format!(
            "« {nom} » est chiffré (ses droits sont restreints) : retirez d'abord sa protection avec \
             l'outil « Mot de passe », puis horodatez la copie."
        )));
    }
    let mut document = base.clone();
    if document.get_pages().is_empty() {
        return Err(Erreur::simple(format!("« {nom} » n'a aucune page.")));
    }
    let vide = Zone {
        x: 0.0,
        y: 0.0,
        largeur: 0.0,
        hauteur: 0.0,
    };
    let (champ, _) = nouveau_champ(&mut document, 0, vide, "Horodatage")?;
    let horodatage = document.add_object(dictionary! {
        "Type" => "DocTimeStamp",
        "Filter" => "Adobe.PPKLite",
        "SubFilter" => "ETSI.RFC3161",
        "ByteRange" => vec![0.into(), RESERVE.into(), RESERVE.into(), RESERVE.into()],
        "Contents" => Object::String(vec![0; PLACE_DOCUMENT], StringFormat::Hexadecimal),
        "Prop_Build" => dictionary! { "App" => dictionary! { "Name" => "Automat-PDF" } },
    });
    remplir_le_champ(&mut document, champ, horodatage);
    let mut ecrit = pdf::ecrire_a_la_suite(octets, &base, document)?;
    remplir_la_place(&mut ecrit, octets.len(), PLACE_DOCUMENT, horodater)?;
    Ok(ecrit)
}

/// Les plages signées (/ByteRange), puis la valeur faite par `valeur` des morceaux signés (le
/// fichier hors de sa place : une signature CMS, un jeton d'horodatage), écrite dans sa place
/// (/Contents), dans la révision ajoutée à partir de `debut`.
fn remplir_la_place(
    octets: &mut [u8],
    debut: usize,
    place: usize,
    valeur: impl FnOnce(&[&[u8]]) -> Result<Vec<u8>, Erreur>,
) -> Result<(), Erreur> {
    let introuvable =
        || Erreur::simple("La place de la signature n'a pas été trouvée dans le PDF écrit.");
    let reserve = [&b"<"[..], &vec![b'0'; 2 * place], &b">"[..]].concat();
    let ouverture = octets[debut..]
        .windows(reserve.len())
        .position(|f| f == reserve.as_slice())
        .map(|p| p + debut)
        .ok_or_else(introuvable)?;
    let fermeture = ouverture + reserve.len();
    let plages_reservees = format!("{RESERVE} {RESERVE} {RESERVE}");
    let position = octets[debut..]
        .windows(plages_reservees.len())
        .position(|f| f == plages_reservees.as_bytes())
        .map(|p| p + debut)
        .ok_or_else(introuvable)?;
    let plages = format!(
        "{ouverture:<10} {fermeture:<10} {:<10}",
        octets.len() - fermeture
    );
    octets[position..position + plages_reservees.len()].copy_from_slice(plages.as_bytes());
    let signature = valeur(&[&octets[..ouverture], &octets[fermeture..]])?;
    let hexa: String = signature.iter().map(|o| format!("{o:02X}")).collect();
    if hexa.len() > 2 * place {
        return Err(Erreur::simple(
            "La signature est plus grande que la place réservée.",
        ));
    }
    octets[ouverture + 1..ouverture + 1 + hexa.len()].copy_from_slice(hexa.as_bytes());
    Ok(())
}

/// Le moment présent, en secondes depuis 1970.
pub(crate) fn maintenant() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duree| duree.as_secs() as i64)
}

/// Le certificat choisi : un fichier .p12 ou .pfx et son mot de passe (jamais gardé), ou un
/// certificat de l'ordinateur, désigné par son empreinte.
#[derive(Debug, Clone, Deserialize)]
#[serde(
    tag = "source",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CertificatChoisi {
    Fichier {
        chemin: String,
        mot_de_passe: String,
    },
    Systeme {
        empreinte: String,
    },
}

/// Une date ISO 8601 écrite à la française (« 27/11/2036 »).
fn date_courte(iso: Option<&str>) -> String {
    match iso.and_then(|date| date.get(..10)) {
        Some(jour) => {
            let parties: Vec<&str> = jour.split('-').collect();
            match parties.as_slice() {
                [annee, mois, jour] => format!("{jour}/{mois}/{annee}"),
                _ => jour.to_string(),
            }
        }
        None => "?".into(),
    }
}

/// Lit un certificat pour le montrer, après contrôle de son mot de passe.
pub fn lire_certificat(chemin: &str, mot_de_passe: &str) -> Result<InfosCertificat, Erreur> {
    let octets = fichiers::lire(chemin, Nature::Certificat)?;
    Ok(infos(&ouvrir(&octets, mot_de_passe)?, maintenant()))
}

/// Ouvre le certificat choisi, et vérifie qu'il est valable aujourd'hui : une signature faite
/// avec un certificat expiré ne serait pas reconnue.
pub(crate) fn charger(certificat: &CertificatChoisi) -> Result<Signataire, Erreur> {
    let signataire = match certificat {
        CertificatChoisi::Fichier {
            chemin,
            mot_de_passe,
        } => ouvrir(&fichiers::lire(chemin, Nature::Certificat)?, mot_de_passe)?,
        CertificatChoisi::Systeme { empreinte } => {
            let (cle, certificat, chaine) = crate::certificats_systeme::ouvrir(empreinte)?;
            depuis_le_systeme(cle, certificat, chaine)
        }
    };
    let lu = infos(&signataire, maintenant());
    if lu.expire {
        return Err(Erreur::simple(format!(
            "Ce certificat a expiré le {} : une signature faite avec lui ne serait pas reconnue.",
            date_courte(lu.fin.as_deref())
        )));
    }
    if lu.pas_encore_valable {
        return Err(Erreur::simple(format!(
            "Ce certificat n'est valable qu'à partir du {}.",
            date_courte(lu.debut.as_deref())
        )));
    }
    Ok(signataire)
}

/// Signe un PDF, maintenant, horodaté par Internet si les options le demandent, puis validé à
/// long terme si elles le demandent.
pub(crate) fn signer_avec(
    octets: &[u8],
    nom: &str,
    signataire: &Signataire,
    options: &OptionsSignature,
) -> Result<Vec<u8>, Erreur> {
    let horodatage = |valeur: &[u8]| horodater(AUTORITE_HORODATAGE, valeur);
    let horodater: Option<Horodateur<'_>> = if options.horodatage {
        Some(&horodatage)
    } else {
        None
    };
    signer_et_valider(
        octets,
        nom,
        signataire,
        options,
        maintenant(),
        horodater,
        crate::ltv::Services::internet(),
    )
}

/// Signe (`signer_pdf`), puis, si les options la demandent, ajoute la validation à long terme de
/// la signature faite et l'horodatage du document qui la protège (archivage, PAdES B-LTA) : par
/// `services`.
pub(crate) fn signer_et_valider(
    octets: &[u8],
    nom: &str,
    signataire: &Signataire,
    options: &OptionsSignature,
    secondes: i64,
    horodater: Option<Horodateur<'_>>,
    services: crate::ltv::Services<'_>,
) -> Result<Vec<u8>, Erreur> {
    if options.ltv && horodater.is_none() {
        return Err(Erreur::simple(
            "La validation à long terme demande l'horodatage de la signature.",
        ));
    }
    let signe = signer_pdf(octets, nom, signataire, options, secondes, horodater)?;
    if !options.ltv {
        return Ok(signe);
    }
    let (valide, _) = crate::ltv::ajouter(
        &signe,
        nom,
        crate::ltv::Cible::Derniere,
        services.telecharger,
        secondes,
    )?;
    crate::ltv::horodater_et_valider(&valide, nom, services, secondes)
}

/// Signe le PDF `chemin` (tel qu'il est sur le disque) et l'enregistre dans `sortie`.
pub fn signer_fichier(
    chemin: &str,
    sortie: &str,
    certificat: &CertificatChoisi,
    options: &OptionsSignature,
) -> Result<(), Erreur> {
    let signataire = charger(certificat)?;
    let octets = fichiers::lire(chemin, Nature::Pdf)?;
    let signe = signer_avec(&octets, &nom_de(chemin), &signataire, options)?;
    fichiers::enregistrer(sortie, &signe)
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::essais::{
        CleEssai, Identite, PdfSigne, cms_essai, jeton_horodatage, pdf_herite, pdf_signe,
    };
    use crate::signatures::{Integrite, Sorte, signatures};

    const MOT_DE_PASSE: &str = "Essai 2026";
    /// Le 18 novembre 2026, en secondes depuis 1970.
    const DATE: i64 = 1_795_000_000;

    /// Un certificat d'essai fait par OpenSSL (`essais/certificats`).
    fn fichier(nom: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/essais/certificats/{nom}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    fn jeanne() -> Signataire {
        ouvrir(&fichier("rsa-chaine-3des.p12"), MOT_DE_PASSE).unwrap()
    }

    fn visible() -> OptionsSignature {
        OptionsSignature {
            place: Some(PlaceSignature {
                page: -1,
                x: 0.5,
                y: 0.8,
                largeur: 0.4,
                hauteur: 0.08,
            }),
            motif: "J'approuve ce contrat".into(),
            lieu: "Brazzaville".into(),
            date_affichee: "18/11/2026 à 12:06".into(),
            ..OptionsSignature::default()
        }
    }

    /// Un jeton d'horodatage de l'autorité pour l'empreinte SHA-256 `empreinte`.
    fn jeton_pour(autorite: &Identite, empreinte: &[u8]) -> Vec<u8> {
        let info = der::sequence(&[
            &der::petit(1),
            &der::oid("1.3.6.1.4.1.99999.1"),
            &der::sequence(&[&der::sha256(), &der::octets(empreinte)]),
            &der::petit(7),
            &der::generalise(DATE + 5),
        ]);
        cms_essai(autorite, &[], &[], Some(&info), None, None)
    }

    #[test]
    fn ouvre_les_certificats_d_openssl() {
        // Les certificats d'essai sont valables du 30 novembre 2026 au 27 novembre 2036.
        let plus_tard = DATE + 60 * 86_400;
        let jeanne = jeanne();
        let lu = infos(&jeanne, plus_tard);
        assert_eq!(lu.nom, "Jeanne Martin");
        assert_eq!(lu.organisation.as_deref(), Some("Essais Automat-PDF"));
        assert_eq!(lu.emetteur.as_deref(), Some("Autorite d'essai Automat-PDF"));
        assert_eq!(lu.cle, "RSA 2048 bits");
        assert!(!lu.autosigne && !lu.expire && !lu.pas_encore_valable);
        // Le certificat de l'autorité, joint au fichier, fait sa chaîne.
        assert_eq!(jeanne.chaine.len(), 1);
        let paul = ouvrir(&fichier("ec-aes.p12"), MOT_DE_PASSE).unwrap();
        let lu = infos(&paul, plus_tard);
        assert_eq!(
            (lu.nom.as_str(), lu.cle.as_str(), lu.autosigne),
            ("Paul Durand", "ECDSA P-256", true)
        );
        assert!(infos(&paul, DATE).pas_encore_valable);
        // Dans onze ans, il aura expiré.
        assert!(infos(&paul, DATE + 11 * 365 * 86_400).expire);
        let erreur = ouvrir(&fichier("ec-aes.p12"), "essai 2026").err().unwrap();
        assert!(
            erreur.message.contains("mot de passe"),
            "{}",
            erreur.message
        );
    }

    #[test]
    fn signe_un_pdf_que_les_lecteurs_verifient() {
        let octets = pdf_herite(2, "Contrat");
        let signe = signer_pdf(&octets, "Contrat.pdf", &jeanne(), &visible(), DATE, None).unwrap();
        // Les octets d'origine ne changent pas : la signature est ajoutée à la suite.
        assert!(signe.starts_with(&octets));
        let lues = signatures(&signe, "Contrat.pdf");
        assert_eq!(lues.len(), 1, "{lues:?}");
        let lue = &lues[0];
        assert_eq!(lue.integrite, Integrite::Intacte, "{lue:?}");
        assert!(lue.entiere);
        assert_eq!(lue.signataire.as_deref(), Some("Jeanne Martin"));
        assert_eq!(lue.raison.as_deref(), Some("J'approuve ce contrat"));
        assert_eq!(lue.lieu.as_deref(), Some("Brazzaville"));
        assert_eq!(lue.empreinte.as_deref(), Some("SHA-256"));
        // Visible, sur la dernière page, à sa place.
        assert_eq!(lue.page, Some(1));
        let [x, y, l, h] = lue.zone.unwrap();
        assert!(
            (x - 297.5).abs() < 0.5
                && (y - 673.6).abs() < 0.5
                && (l - 238.0).abs() < 0.5
                && (h - 67.36).abs() < 0.5,
            "{:?}",
            lue.zone
        );
        // Son apparence dit qui a signé.
        let document = pdf::charger(&signe, "Contrat.pdf").unwrap();
        let apparence = document
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .any(|flux| {
                let contenu = flux
                    .decompressed_content()
                    .unwrap_or_else(|_| flux.content.clone());
                String::from_utf8_lossy(&contenu).contains(&chaine("Signé numériquement par"))
            });
        assert!(apparence);
    }

    #[test]
    fn une_deuxieme_signature_garde_la_premiere() {
        let octets = pdf_herite(1, "Accord");
        let premiere =
            signer_pdf(&octets, "Accord.pdf", &jeanne(), &visible(), DATE, None).unwrap();
        let paul = ouvrir(&fichier("ec-aes.p12"), MOT_DE_PASSE).unwrap();
        let options = OptionsSignature {
            place: None,
            ..OptionsSignature::default()
        };
        let seconde =
            signer_pdf(&premiere, "Accord.pdf", &paul, &options, DATE + 60, None).unwrap();
        let lues = signatures(&seconde, "Accord.pdf");
        assert_eq!(lues.len(), 2, "{lues:?}");
        assert!(
            lues.iter().all(|s| s.integrite == Integrite::Intacte),
            "{lues:?}"
        );
        assert_eq!(lues[1].signataire.as_deref(), Some("Paul Durand"));
        // Invisible : pas de place sur une page.
        assert_eq!(lues[1].zone, None);
        // Le nom de la seconde n'écrase pas celui de la première.
        assert_ne!(lues[0].champ, lues[1].champ);
    }

    #[test]
    fn signe_dans_le_champ_de_signature_d_un_formulaire() {
        let mut document = pdf::charger(&pdf_herite(1, "Bon de commande"), "Bon.pdf").unwrap();
        formulaires::creer_champs(
            &mut document,
            &[NouveauChamp {
                page: 0,
                zone: Zone {
                    x: 300.0,
                    y: 700.0,
                    largeur: 200.0,
                    hauteur: 60.0,
                },
                genre: SorteNouvelle::Signature,
                nom: "Signature du client".into(),
                multiligne: false,
                obligatoire: false,
                taille: 0.0,
                alignement: 0,
                longueur_max: None,
                peigne: false,
                options: Vec::new(),
                saisie_libre: false,
                valeur: String::new(),
                bordure: true,
            }],
        )
        .unwrap();
        let octets = pdf::ecrire(document).unwrap();
        let options = OptionsSignature {
            champ: Some("Signature du client".into()),
            ..visible()
        };
        let signe = signer_pdf(&octets, "Bon.pdf", &jeanne(), &options, DATE, None).unwrap();
        let lues = signatures(&signe, "Bon.pdf");
        assert_eq!(lues.len(), 1);
        assert_eq!(lues[0].champ, "Signature du client");
        assert_eq!(lues[0].integrite, Integrite::Intacte);
        let [x, y, ..] = lues[0].zone.unwrap();
        assert!((x - 300.0).abs() < 0.5 && (y - 700.0).abs() < 0.5);
        // Le champ, désormais signé, n'est plus proposé.
        let erreur = signer_pdf(&signe, "Bon.pdf", &jeanne(), &options, DATE, None)
            .err()
            .unwrap();
        assert!(
            erreur.message.contains("pas de champ de signature vide"),
            "{}",
            erreur.message
        );
    }

    /// Une autorité d'horodatage locale, le temps d'une demande : elle lit l'empreinte demandée et
    /// répond par un jeton signé.
    fn autorite_locale() -> String {
        let ecoute = TcpListener::bind("127.0.0.1:0").unwrap();
        let adresse = format!("http://{}/", ecoute.local_addr().unwrap());
        std::thread::spawn(move || {
            let autorite = Identite::autorite(CleEssai::p256("horodatage"), "Horodatage d'essai");
            for connexion in ecoute.incoming().take(2) {
                let Ok(mut connexion) = connexion else {
                    continue;
                };
                let mut lecteur = BufReader::new(connexion.try_clone().unwrap());
                let mut longueur = 0;
                loop {
                    let mut ligne = String::new();
                    lecteur.read_line(&mut ligne).unwrap();
                    if let Some(valeur) = ligne.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        longueur = valeur.trim().parse().unwrap();
                    }
                    if ligne == "\r\n" {
                        break;
                    }
                }
                let mut demande = vec![0; longueur];
                lecteur.read_exact(&mut demande).unwrap();
                let empreinte = cms::premier(&demande)
                    .and_then(|d| d.enfants().nth(1))
                    .and_then(|imprint| imprint.enfants().nth(1))
                    .map(|h| h.contenu.to_vec())
                    .unwrap();
                let reponse = der::sequence(&[
                    &der::sequence(&[&der::petit(0)]),
                    &jeton_pour(&autorite, &empreinte),
                ]);
                let _ = write!(
                    connexion,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/timestamp-reply\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    reponse.len()
                );
                let _ = connexion.write_all(&reponse);
            }
        });
        adresse
    }

    #[test]
    fn horodate_la_signature_par_une_autorite() {
        let adresse = autorite_locale();
        let jeton = horodater(&adresse, b"valeur de la signature").unwrap();
        assert_eq!(
            cms::horodatage(&jeton, &[b"valeur de la signature"]).verdict,
            cms::Verdict::Valide
        );
        let octets = pdf_herite(1, "Attestation");
        let horodatage = |valeur: &[u8]| horodater(&adresse, valeur);
        let signe = signer_pdf(
            &octets,
            "Attestation.pdf",
            &jeanne(),
            &visible(),
            DATE,
            Some(&horodatage),
        )
        .unwrap();
        let lues = signatures(&signe, "Attestation.pdf");
        assert_eq!(lues[0].integrite, Integrite::Intacte);
        assert!(lues[0].date_horodatee, "{:?}", lues[0]);
        assert!(lues[0].horodatage.as_ref().unwrap().valide);
        // Sans autorité qui réponde : un message clair.
        let erreur = horodater("http://127.0.0.1:9/", b"x").unwrap_err();
        assert!(erreur.message.contains("horodatage"), "{}", erreur.message);
    }

    #[test]
    fn refuse_un_pdf_certifie_sans_modification() {
        let autorite = Identite::autorite(CleEssai::p256("certification"), "Certification d'essai");
        let certifie = pdf_signe(&PdfSigne {
            signataire: &autorite,
            autres: Vec::new(),
            sous_filtre: "ETSI.CAdES.detached",
            date: DATE,
            horodatage: None,
            certification: Some(1),
            horodatage_du_document: false,
        });
        let erreur = signer_pdf(&certifie, "Certifié.pdf", &jeanne(), &visible(), DATE, None)
            .err()
            .unwrap();
        assert!(erreur.message.contains("certifié"), "{}", erreur.message);
    }

    #[test]
    fn horodate_le_document_meme_certifie_sans_modification() {
        // Un PDF certifié sans aucune modification permise : l'horodatage du document y est
        // permis (ISO 32000-2), et la certification n'en est pas rompue.
        let autorite = Identite::autorite(CleEssai::p256("certification"), "Certification d'essai");
        let horodateur = Identite::autorite(
            CleEssai::p256("horodatage du document"),
            "Horodatage d'essai",
        );
        let certifie = pdf_signe(&PdfSigne {
            signataire: &autorite,
            autres: Vec::new(),
            sous_filtre: "ETSI.CAdES.detached",
            date: DATE,
            horodatage: None,
            certification: Some(1),
            horodatage_du_document: false,
        });
        let horodater = |morceaux: &[&[u8]]| Ok(jeton_horodatage(&horodateur, morceaux, DATE + 60));
        let horodate = horodater_document(&certifie, "Certifié.pdf", &horodater).unwrap();
        let lues = signatures(&horodate, "Certifié.pdf");
        assert_eq!(lues.len(), 2);
        assert_eq!(lues[0].sorte, Sorte::Certification);
        assert_eq!(lues[0].integrite, Integrite::Intacte);
        assert!(
            lues[0].modifications.signatures
                && !lues[0].modifications.pages
                && !lues[0].modifications.autres
        );
        assert_eq!(lues[1].sorte, Sorte::Horodatage);
        assert_eq!(lues[1].integrite, Integrite::Intacte);
        assert!(lues[1].entiere);
        assert_eq!(lues[1].date, Some(cms::iso(DATE + 60)));
        // Un horodatage qui ne tient pas dans sa place est refusé, sans rien écrire de faux.
        let trop = |_: &[&[u8]]| Ok(vec![0x30; PLACE_DOCUMENT + 1]);
        assert!(horodater_document(&certifie, "Certifié.pdf", &trop).is_err());
    }

    #[test]
    fn certifie_un_pdf_et_permet_ensuite_ce_qu_il_dit() {
        let octets = pdf_herite(1, "Contrat");
        let mut options = visible();
        options.certification = Some(2);
        let certifie = signer_pdf(&octets, "Contrat.pdf", &jeanne(), &options, DATE, None).unwrap();
        let lues = signatures(&certifie, "Contrat.pdf");
        assert_eq!(lues.len(), 1, "{lues:?}");
        assert_eq!(lues[0].sorte, Sorte::Certification);
        assert_eq!(lues[0].permissions, Some(2));
        assert_eq!(lues[0].integrite, Integrite::Intacte, "{:?}", lues[0]);
        // Le catalogue désigne la signature qui certifie.
        let document = pdf::charger(&certifie, "Contrat.pdf").unwrap();
        let permissions = document
            .catalog()
            .unwrap()
            .get(b"Perms")
            .unwrap()
            .as_dict()
            .unwrap();
        assert!(permissions.get(b"DocMDP").unwrap().as_reference().is_ok());
        // Son apparence le dit.
        let apparence = document
            .objects
            .values()
            .filter_map(|o| o.as_stream().ok())
            .any(|flux| {
                let contenu = flux
                    .decompressed_content()
                    .unwrap_or_else(|_| flux.content.clone());
                String::from_utf8_lossy(&contenu).contains(&chaine("Certifié numériquement par"))
            });
        assert!(apparence);
        // Remplir et signer sont permis : une deuxième signature garde la certification intacte.
        let deux = signer_pdf(
            &certifie,
            "Contrat.pdf",
            &jeanne(),
            &visible(),
            DATE + 60,
            None,
        )
        .unwrap();
        let lues = signatures(&deux, "Contrat.pdf");
        assert_eq!(lues.len(), 2);
        assert!(
            lues.iter().all(|l| l.integrite == Integrite::Intacte),
            "{lues:?}"
        );
        assert_eq!(lues[1].sorte, Sorte::Approbation);
        // Une certification n'est que la première signature d'un document.
        let erreur = signer_pdf(&deux, "Contrat.pdf", &jeanne(), &options, DATE, None)
            .err()
            .unwrap();
        assert!(
            erreur.message.contains("déjà une signature"),
            "{}",
            erreur.message
        );
        // Sans modification permise : plus aucune signature ensuite.
        options.certification = Some(1);
        let fige = signer_pdf(&octets, "Contrat.pdf", &jeanne(), &options, DATE, None).unwrap();
        assert_eq!(signatures(&fige, "Contrat.pdf")[0].permissions, Some(1));
        assert!(signer_pdf(&fige, "Contrat.pdf", &jeanne(), &visible(), DATE, None).is_err());
        // Ni zéro, ni quatre.
        options.certification = Some(4);
        assert!(signer_pdf(&octets, "Contrat.pdf", &jeanne(), &options, DATE, None).is_err());
        if let Ok(dossier) = std::env::var("SORTIE_CERTIFICATION") {
            std::fs::write(format!("{dossier}/certifie-p2.pdf"), &certifie).unwrap();
            std::fs::write(format!("{dossier}/certifie-p2-puis-signe.pdf"), &deux).unwrap();
            std::fs::write(format!("{dossier}/certifie-p1.pdf"), &fige).unwrap();
        }
    }
}
