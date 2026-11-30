//! Les certificats de signature de l'ordinateur : ceux du trousseau de macOS et du magasin
//! « Personnel » de Windows, cartes à puce et clés USB de signature comprises quand le système
//! les connaît. Leur clé privée ne quitte jamais le système : c'est lui qui signe, en demandant au
//! besoin l'accord de la personne ou le code de sa carte.
//!
//! Seuls sont proposés les certificats qui ont leur clé et qui sont faits pour signer des
//! documents (`cms::Certificat::signe_des_documents`) : pas celui qui signe les programmes, ni
//! ceux de l'authentification ou du chiffrement seuls.

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::cms;
use crate::erreur::Erreur;
use crate::signer::{InfosCertificat, infos_du_certificat, maintenant};

/// Un certificat de l'ordinateur, tel que l'interface le montre : son empreinte, qui le désigne
/// (SHA-256 de son DER, en hexadécimal), et ce qu'il dit.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CertificatSysteme {
    pub empreinte: String,
    #[serde(flatten)]
    pub infos: InfosCertificat,
}

/// Un certificat ouvert : sa clé, son DER et ceux de sa chaîne.
type Ouverture<C> = Result<(C, Vec<u8>, Vec<Vec<u8>>), Erreur>;

/// La clé privée d'un certificat de l'ordinateur, que le système garde et utilise.
pub(crate) struct CleSysteme {
    /// Une clé RSA (sinon ECDSA).
    rsa: bool,
    cle: plateforme::Cle,
}

impl CleSysteme {
    pub(crate) fn rsa(&self) -> bool {
        self.rsa
    }

    /// Signe l'empreinte SHA-256 `empreinte` : PKCS #1 v1.5 pour RSA, ECDSA écrite en DER.
    pub(crate) fn signer(&self, empreinte: &[u8]) -> Result<Vec<u8>, Erreur> {
        plateforme::signer(&self.cle, self.rsa, empreinte)
    }
}

/// L'empreinte qui désigne un certificat : SHA-256 de son DER, en hexadécimal.
pub(crate) fn empreinte(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|o| format!("{o:02x}"))
        .collect()
}

/// Une signature ECDSA brute (r puis s, de même longueur, comme la rend Windows) écrite en DER,
/// comme la veut une signature CMS.
#[cfg(any(windows, test))]
pub(crate) fn ecdsa_der(brute: &[u8]) -> Option<Vec<u8>> {
    if brute.is_empty() || !brute.len().is_multiple_of(2) {
        return None;
    }
    let (r, s) = brute.split_at(brute.len() / 2);
    Some(crate::der::sequence(&[
        &crate::der::entier(r),
        &crate::der::entier(s),
    ]))
}

/// Ceux des certificats (DER) qui sont faits pour signer des documents, décrits et triés par nom.
fn choisir(certificats: Vec<Vec<u8>>, maintenant: i64) -> Vec<CertificatSysteme> {
    let mut liste: Vec<CertificatSysteme> = certificats
        .into_iter()
        .filter(|der| {
            cms::premier(der)
                .and_then(cms::certificat)
                .is_some_and(|c| c.signe_des_documents())
        })
        .map(|der| CertificatSysteme {
            empreinte: empreinte(&der),
            infos: infos_du_certificat(&der, maintenant),
        })
        .collect();
    liste.sort_by(|a, b| {
        (a.infos.nom.to_lowercase(), &a.infos.fin).cmp(&(b.infos.nom.to_lowercase(), &b.infos.fin))
    });
    liste.dedup_by(|a, b| a.empreinte == b.empreinte);
    liste
}

/// Les certificats de l'ordinateur qui servent à signer des documents, avec leur clé.
pub fn lister() -> Result<Vec<CertificatSysteme>, Erreur> {
    Ok(choisir(plateforme::certificats()?, maintenant()))
}

/// Ouvre le certificat de l'ordinateur d'empreinte `empreinte` : sa clé, le certificat (DER) et
/// ceux de sa chaîne que le système connaît.
pub(crate) fn ouvrir(empreinte: &str) -> Ouverture<CleSysteme> {
    let (cle, certificat, chaine) = plateforme::ouvrir(empreinte)?;
    let rsa = cms::premier(&certificat)
        .and_then(cms::certificat)
        .is_some_and(|c| c.cle().algorithme == "1.2.840.113549.1.1.1");
    Ok((CleSysteme { rsa, cle }, certificat, chaine))
}

#[cfg(target_os = "macos")]
mod plateforme {
    use security_framework::certificate::SecCertificate;
    use security_framework::identity::SecIdentity;
    use security_framework::item::{ItemClass, ItemSearchOptions, Limit, Reference, SearchResult};
    use security_framework::key::{Algorithm, SecKey};
    use security_framework::os::macos::keychain::SecKeychain;
    use security_framework::policy::SecPolicy;
    use security_framework::trust::SecTrust;

    use crate::erreur::Erreur;

    /// Aucun élément trouvé (SecBase.h).
    const AUCUN: i32 = -25300;
    /// L'utilisateur a refusé dans la fenêtre du système (SecBase.h).
    const REFUSE: isize = -128;

    pub(super) struct Cle(SecKey);

    /// Les identités (un certificat et sa clé) des trousseaux de l'utilisateur, cartes à puce
    /// comprises, ou de ceux de `trousseaux`.
    fn identites(trousseaux: Option<&[SecKeychain]>) -> Result<Vec<SecIdentity>, Erreur> {
        let mut recherche = ItemSearchOptions::new();
        recherche
            .class(ItemClass::identity())
            .load_refs(true)
            .limit(Limit::All);
        if let Some(trousseaux) = trousseaux {
            recherche.keychains(trousseaux);
        }
        match recherche.search() {
            Ok(resultats) => Ok(resultats
                .into_iter()
                .filter_map(|r| match r {
                    SearchResult::Ref(Reference::Identity(identite)) => Some(identite),
                    _ => None,
                })
                .collect()),
            Err(erreur) if erreur.code() == AUCUN => Ok(Vec::new()),
            Err(erreur) => Err(Erreur::simple(format!(
                "Le trousseau de ce Mac n'a pas pu être lu ({}).",
                erreur
                    .message()
                    .unwrap_or_else(|| erreur.code().to_string())
            ))),
        }
    }

    pub(super) fn certificats() -> Result<Vec<Vec<u8>>, Erreur> {
        certificats_dans(None)
    }

    pub(super) fn certificats_dans(
        trousseaux: Option<&[SecKeychain]>,
    ) -> Result<Vec<Vec<u8>>, Erreur> {
        Ok(identites(trousseaux)?
            .iter()
            .filter_map(|identite| identite.certificate().ok())
            .map(|certificat| certificat.to_der())
            .collect())
    }

    /// Les certificats de la chaîne que le système construit (sans le certificat lui-même), sans
    /// Internet.
    fn chaine(certificat: &SecCertificate) -> Vec<Vec<u8>> {
        let Ok(mut evaluation) = SecTrust::create_with_certificates(
            std::slice::from_ref(certificat),
            &[SecPolicy::create_x509()],
        ) else {
            return Vec::new();
        };
        if evaluation.set_network_fetch_allowed(false).is_err() {
            return Vec::new();
        }
        // Le verdict ne compte pas ici : seule la chaîne construite sert, à joindre à la signature.
        let _ = evaluation.evaluate_with_error();
        #[allow(deprecated)]
        let nombre = evaluation.certificate_count();
        #[allow(deprecated)]
        (1..nombre)
            .filter_map(|rang| evaluation.certificate_at_index(rang))
            .map(|c| c.to_der())
            .collect()
    }

    pub(super) fn ouvrir(empreinte: &str) -> super::Ouverture<Cle> {
        ouvrir_dans(empreinte, None)
    }

    pub(super) fn ouvrir_dans(
        empreinte: &str,
        trousseaux: Option<&[SecKeychain]>,
    ) -> super::Ouverture<Cle> {
        for identite in identites(trousseaux)? {
            let Ok(certificat) = identite.certificate() else {
                continue;
            };
            let der = certificat.to_der();
            if super::empreinte(&der) != empreinte {
                continue;
            }
            let cle = identite.private_key().map_err(|erreur| {
                Erreur::simple(format!(
                    "La clé de ce certificat n'est pas accessible ({}).",
                    erreur
                        .message()
                        .unwrap_or_else(|| erreur.code().to_string())
                ))
            })?;
            let chaine = chaine(&certificat);
            return Ok((Cle(cle), der, chaine));
        }
        Err(Erreur::simple(
            "Ce certificat n'est plus dans le trousseau de ce Mac (carte retirée ?) : choisissez-le de nouveau.",
        ))
    }

    pub(super) fn signer(cle: &Cle, rsa: bool, empreinte: &[u8]) -> Result<Vec<u8>, Erreur> {
        let algorithme = if rsa {
            Algorithm::RSASignatureDigestPKCS1v15SHA256
        } else {
            Algorithm::ECDSASignatureDigestX962SHA256
        };
        cle.0
            .create_signature(algorithme, empreinte)
            .map_err(|erreur| {
                if erreur.code() == REFUSE {
                    Erreur::simple(
                        "La signature a été refusée dans la fenêtre de macOS : rien n'a été signé.",
                    )
                } else {
                    Erreur::simple(format!(
                        "macOS n'a pas pu signer avec ce certificat ({}).",
                        erreur.description()
                    ))
                }
            })
    }
}

#[cfg(windows)]
mod plateforme {
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::NTE_USER_CANCELLED;
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_PKCS1_PADDING_INFO, BCRYPT_SHA256_ALGORITHM, CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL,
        CERT_CHAIN_CONTEXT, CERT_CHAIN_PARA, CERT_CONTEXT, CERT_KEY_PROV_INFO_PROP_ID,
        CERT_NCRYPT_KEY_SPEC, CERT_STORE_OPEN_EXISTING_FLAG, CERT_STORE_PROV_SYSTEM_W,
        CERT_STORE_READONLY_FLAG, CERT_SYSTEM_STORE_CURRENT_USER,
        CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG, CertCloseStore, CertDuplicateCertificateContext,
        CertEnumCertificatesInStore, CertFreeCertificateChain, CertFreeCertificateContext,
        CertGetCertificateChain, CertGetCertificateContextProperty, CertOpenStore,
        CryptAcquireCertificatePrivateKey, HCERTSTORE, NCRYPT_PAD_PKCS1_FLAG, NCryptFreeObject,
        NCryptSignHash,
    };

    use crate::erreur::Erreur;

    /// Le certificat ouvert, avec le magasin qui le contient et sa clé (libérés ensemble).
    pub(super) struct Cle {
        magasin: HCERTSTORE,
        contexte: *mut CERT_CONTEXT,
        cle: usize,
        liberer_cle: bool,
    }

    impl Drop for Cle {
        fn drop(&mut self) {
            // SAFETY : chaque objet a été obtenu à l'ouverture et n'est libéré qu'ici.
            unsafe {
                if self.liberer_cle && self.cle != 0 {
                    NCryptFreeObject(self.cle);
                }
                CertFreeCertificateContext(self.contexte);
                CertCloseStore(self.magasin, 0);
            }
        }
    }

    /// Le magasin « Personnel » (MY) de l'utilisateur, en lecture ; nul s'il ne s'ouvre pas.
    fn magasin() -> HCERTSTORE {
        let nom: Vec<u16> = "MY".encode_utf16().chain([0]).collect();
        // SAFETY : le nom est une chaîne terminée par un zéro, vivante pendant l'appel.
        unsafe {
            CertOpenStore(
                CERT_STORE_PROV_SYSTEM_W,
                0,
                0,
                CERT_SYSTEM_STORE_CURRENT_USER
                    | CERT_STORE_OPEN_EXISTING_FLAG
                    | CERT_STORE_READONLY_FLAG,
                nom.as_ptr().cast::<c_void>(),
            )
        }
    }

    /// Le DER d'un certificat.
    ///
    /// SAFETY : `contexte` est un certificat valide.
    unsafe fn der_de(contexte: *const CERT_CONTEXT) -> Vec<u8> {
        unsafe {
            std::slice::from_raw_parts(
                (*contexte).pbCertEncoded,
                (*contexte).cbCertEncoded as usize,
            )
            .to_vec()
        }
    }

    /// Le certificat a-t-il une clé privée (dans un fichier de Windows, ou sur une carte) ?
    ///
    /// SAFETY : `contexte` est un certificat valide.
    unsafe fn a_une_cle(contexte: *const CERT_CONTEXT) -> bool {
        let mut taille = 0u32;
        unsafe {
            CertGetCertificateContextProperty(
                contexte,
                CERT_KEY_PROV_INFO_PROP_ID,
                null_mut(),
                &mut taille,
            ) != 0
        }
    }

    pub(super) fn certificats() -> Result<Vec<Vec<u8>>, Erreur> {
        let magasin = magasin();
        if magasin.is_null() {
            return Ok(Vec::new());
        }
        let mut liste = Vec::new();
        // SAFETY : l'énumération libère chaque certificat en passant au suivant ; le dernier est
        // nul. Le magasin est fermé à la fin.
        unsafe {
            let mut contexte: *mut CERT_CONTEXT = null_mut();
            loop {
                contexte = CertEnumCertificatesInStore(magasin, contexte);
                if contexte.is_null() {
                    break;
                }
                if a_une_cle(contexte) {
                    liste.push(der_de(contexte));
                }
            }
            CertCloseStore(magasin, 0);
        }
        Ok(liste)
    }

    /// Les certificats de la chaîne que Windows construit (sans le certificat lui-même), sans
    /// Internet.
    ///
    /// SAFETY : `contexte` est un certificat valide.
    unsafe fn chaine(contexte: *const CERT_CONTEXT) -> Vec<Vec<u8>> {
        let mut sortie = Vec::new();
        unsafe {
            let mut parametres: CERT_CHAIN_PARA = std::mem::zeroed();
            parametres.cbSize = size_of::<CERT_CHAIN_PARA>() as u32;
            let mut construite: *mut CERT_CHAIN_CONTEXT = null_mut();
            let fait = CertGetCertificateChain(
                null_mut(),
                contexte,
                null(),
                null_mut(),
                &parametres,
                CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL,
                null(),
                &mut construite,
            );
            if fait == 0 || construite.is_null() {
                return sortie;
            }
            if (*construite).cChain > 0 {
                let simple = *(*construite).rgpChain;
                for rang in 1..(*simple).cElement as usize {
                    let element = *(*simple).rgpElement.add(rang);
                    sortie.push(der_de((*element).pCertContext));
                }
            }
            CertFreeCertificateChain(construite);
        }
        sortie
    }

    pub(super) fn ouvrir(empreinte: &str) -> super::Ouverture<Cle> {
        let magasin = magasin();
        if magasin.is_null() {
            return Err(Erreur::simple(
                "Le magasin de certificats de Windows n'a pas pu être ouvert.",
            ));
        }
        // SAFETY : le certificat trouvé est dupliqué (l'énumération en garde un autre, libéré
        // aussitôt) ; tout ce qui est obtenu ici est libéré en cas d'échec, ou par `Cle`.
        unsafe {
            let mut contexte: *mut CERT_CONTEXT = null_mut();
            let mut trouve: *mut CERT_CONTEXT = null_mut();
            loop {
                contexte = CertEnumCertificatesInStore(magasin, contexte);
                if contexte.is_null() {
                    break;
                }
                if a_une_cle(contexte) && super::empreinte(&der_de(contexte)) == empreinte {
                    trouve = CertDuplicateCertificateContext(contexte);
                    CertFreeCertificateContext(contexte);
                    break;
                }
            }
            if trouve.is_null() {
                CertCloseStore(magasin, 0);
                return Err(Erreur::simple(
                    "Ce certificat n'est plus dans le magasin de Windows (carte retirée ?) : choisissez-le de nouveau.",
                ));
            }
            let mut cle: usize = 0;
            let mut sorte: u32 = 0;
            let mut liberer = 0;
            let acquise = CryptAcquireCertificatePrivateKey(
                trouve,
                CRYPT_ACQUIRE_ONLY_NCRYPT_KEY_FLAG,
                null(),
                &mut cle,
                &mut sorte,
                &mut liberer,
            );
            if acquise == 0 || sorte != CERT_NCRYPT_KEY_SPEC {
                if acquise != 0 && liberer != 0 && cle != 0 {
                    NCryptFreeObject(cle);
                }
                CertFreeCertificateContext(trouve);
                CertCloseStore(magasin, 0);
                return Err(Erreur::simple(
                    "La clé de ce certificat n'est pas accessible : la carte ou la clé USB est-elle branchée ?",
                ));
            }
            let der = der_de(trouve);
            let chaine = chaine(trouve);
            Ok((
                Cle {
                    magasin,
                    contexte: trouve,
                    cle,
                    liberer_cle: liberer != 0,
                },
                der,
                chaine,
            ))
        }
    }

    pub(super) fn signer(cle: &Cle, rsa: bool, empreinte: &[u8]) -> Result<Vec<u8>, Erreur> {
        let rembourrage = BCRYPT_PKCS1_PADDING_INFO {
            pszAlgId: BCRYPT_SHA256_ALGORITHM,
        };
        let (info, drapeaux) = if rsa {
            (
                (&raw const rembourrage).cast::<c_void>(),
                NCRYPT_PAD_PKCS1_FLAG,
            )
        } else {
            (null(), 0)
        };
        let echec = |code: i32| {
            if code == NTE_USER_CANCELLED {
                Erreur::simple(
                    "La signature a été annulée dans la fenêtre de Windows : rien n'a été signé.",
                )
            } else {
                Erreur::simple(format!(
                    "Windows n'a pas pu signer avec ce certificat (code {code:#010x})."
                ))
            }
        };
        let Ok(longueur) = u32::try_from(empreinte.len()) else {
            return Err(echec(0));
        };
        let mut taille = 0u32;
        // SAFETY : la clé est ouverte tant que `cle` vit ; les tampons passés sont vivants et de
        // la taille annoncée.
        unsafe {
            let code = NCryptSignHash(
                cle.cle,
                info,
                empreinte.as_ptr(),
                longueur,
                null_mut(),
                0,
                &mut taille,
                drapeaux,
            );
            if code != 0 {
                return Err(echec(code));
            }
            let mut signature = vec![0u8; taille as usize];
            let code = NCryptSignHash(
                cle.cle,
                info,
                empreinte.as_ptr(),
                longueur,
                signature.as_mut_ptr(),
                taille,
                &mut taille,
                drapeaux,
            );
            if code != 0 {
                return Err(echec(code));
            }
            signature.truncate(taille as usize);
            if rsa {
                Ok(signature)
            } else {
                super::ecdsa_der(&signature).ok_or_else(|| echec(0))
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod plateforme {
    use crate::erreur::Erreur;

    pub(super) struct Cle;

    pub(super) fn certificats() -> Result<Vec<Vec<u8>>, Erreur> {
        Ok(Vec::new())
    }

    pub(super) fn ouvrir(_empreinte: &str) -> super::Ouverture<Cle> {
        Err(Erreur::simple(
            "Les certificats de ce système ne sont pas pris en charge.",
        ))
    }

    pub(super) fn signer(_cle: &Cle, _rsa: bool, _empreinte: &[u8]) -> Result<Vec<u8>, Erreur> {
        Err(Erreur::simple(
            "Les certificats de ce système ne sont pas pris en charge.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fichier(nom: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/essais/certificats/{nom}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    }

    #[test]
    fn ecrit_en_der_la_signature_ecdsa_brute_de_windows() {
        use p256::ecdsa::signature::hazmat::PrehashSigner;
        let cle = p256::ecdsa::SigningKey::from_slice(&[7; 32]).unwrap();
        for octet in [0u8, 1, 200] {
            let empreinte = [octet; 32];
            let signature: p256::ecdsa::Signature = cle.sign_prehash(&empreinte).unwrap();
            let brute = signature.to_bytes();
            assert_eq!(
                ecdsa_der(&brute).unwrap(),
                signature.to_der().to_bytes().to_vec()
            );
        }
        assert!(ecdsa_der(&[1, 2, 3]).is_none());
        assert!(ecdsa_der(&[]).is_none());
    }

    #[test]
    fn ne_propose_que_les_certificats_qui_signent_des_documents() {
        let certificats = [
            "usage-code.der",
            "usage-signature.der",
            "usage-chiffrement.der",
            "usage-libre.der",
        ]
        .map(fichier)
        .to_vec();
        let mut avec_double = certificats.clone();
        avec_double.push(fichier("usage-signature.der"));
        let choisis = choisir(avec_double, 1_795_000_000);
        let noms: Vec<&str> = choisis.iter().map(|c| c.infos.nom.as_str()).collect();
        assert_eq!(
            noms,
            ["libre", "signature"],
            "ni la signature de code, ni le chiffrement, ni deux fois le même"
        );
        assert_eq!(choisis[1].empreinte, empreinte(&certificats[1]));
        assert_eq!(choisis[1].empreinte.len(), 64);
        let json = serde_json::to_value(&choisis[1]).unwrap();
        assert_eq!(json["nom"], "signature");
        assert_eq!(json["empreinte"], choisis[1].empreinte);
    }

    /// Signe pour de vrai par le trousseau : un trousseau d'essai, créé dans le dossier
    /// temporaire (hors de la liste des trousseaux de l'utilisateur), reçoit les certificats
    /// d'essai RSA et ECDSA ; puis il est supprimé. Lancé à la main :
    /// `cargo test --lib signe_avec_une_cle_du_trousseau -- --ignored`.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn signe_avec_une_cle_du_trousseau() {
        use security_framework::import_export::Pkcs12ImportOptions;
        use security_framework::os::macos::keychain::CreateOptions;

        use crate::signatures::{Integrite, signatures};
        use crate::signer::{OptionsSignature, PlaceSignature, depuis_le_systeme, signer_pdf};

        let chemin = std::env::temp_dir().join(format!(
            "automat-pdf-essai-{}.keychain-db",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&chemin);
        let trousseau = CreateOptions::new()
            .password("essai")
            .create(&chemin)
            .unwrap();
        let mut importes = 0;
        for (nom, rsa) in [("rsa-chaine-3des.p12", true), ("ec-3des.p12", false)] {
            let lu = Pkcs12ImportOptions::new()
                .passphrase("Essai 2026")
                .keychain(trousseau.clone())
                .import(&fichier(nom));
            match lu {
                Ok(_) => importes += 1,
                Err(erreur) => {
                    eprintln!("{nom} : import refusé par macOS ({erreur}) ; essai passé");
                    continue;
                }
            }
            let trousseaux = std::slice::from_ref(&trousseau);
            let tous = plateforme::certificats_dans(Some(trousseaux)).unwrap();
            let proposes = choisir(tous, maintenant());
            let certificat = proposes
                .iter()
                .find(|c| c.infos.cle.starts_with(if rsa { "RSA" } else { "ECDSA" }))
                .unwrap();
            let (cle, der, chaine) =
                plateforme::ouvrir_dans(&certificat.empreinte, Some(trousseaux)).unwrap();
            let rsa_lu = cms::premier(&der)
                .and_then(cms::certificat)
                .is_some_and(|c| c.cle().algorithme == "1.2.840.113549.1.1.1");
            assert_eq!(rsa_lu, rsa, "{nom}");
            let signataire = depuis_le_systeme(CleSysteme { rsa, cle }, der, chaine);
            let options = OptionsSignature {
                place: Some(PlaceSignature {
                    page: -1,
                    x: 0.5,
                    y: 0.8,
                    largeur: 0.4,
                    hauteur: 0.08,
                }),
                motif: "Essai du trousseau".into(),
                ..OptionsSignature::default()
            };
            let octets = crate::essais::pdf_herite(1, "Essai");
            let signe = signer_pdf(
                &octets,
                "Essai.pdf",
                &signataire,
                &options,
                maintenant(),
                None,
            )
            .unwrap();
            let lues = signatures(&signe, "Essai.pdf");
            assert_eq!(lues.len(), 1, "{nom}");
            assert_eq!(
                lues[0].integrite,
                Integrite::Intacte,
                "{nom} : {:?}",
                lues[0]
            );
            assert!(lues[0].entiere, "{nom}");
            if let Ok(dossier) = std::env::var("SORTIE_TROUSSEAU") {
                std::fs::write(
                    format!("{dossier}/signe-par-le-trousseau-{nom}.pdf"),
                    &signe,
                )
                .unwrap();
            }
        }
        let supprime = std::process::Command::new("security")
            .arg("delete-keychain")
            .arg(&chemin)
            .status();
        assert!(
            supprime.is_ok_and(|s| s.success()),
            "trousseau d'essai à supprimer : {chemin:?}"
        );
        assert!(importes >= 1, "aucun certificat d'essai importé");
    }
}
