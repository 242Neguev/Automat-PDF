//! Le certificat et sa clé privée, lus dans un fichier PKCS #12 (.p12, .pfx) protégé par un mot de
//! passe, comme l'exportent Windows, macOS, OpenSSL ou une autorité de certification (RFC 7292).
//!
//! Le mot de passe est d'abord contrôlé (HMAC du contenu, clé dérivée du mot de passe) ; puis les
//! « sacs » chiffrés sont ouverts : AES (PBES2 et PBKDF2, fichiers récents), Triple DES ou RC2 (le
//! chiffrement des fichiers plus anciens, encore celui de Windows et de macOS). Le fichier n'est
//! jamais écrit ailleurs, et rien n'en est gardé que le temps de signer.

use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt, InnerIvInit, KeyInit, KeyIvInit};
use hmac::{Hmac, Mac};
use sha1::Sha1;
use sha2::digest::block_api::EagerHash;
use sha2::{Digest, Sha256, Sha384, Sha512};

use crate::cms::{self, Tlv, entier_positif, octets_de, oid, premier};
use crate::erreur::Erreur;

const DATA: &str = "1.2.840.113549.1.7.1";
const DONNEES_CHIFFREES: &str = "1.2.840.113549.1.7.6";
const SAC_CLE: &str = "1.2.840.113549.1.12.10.1.1";
const SAC_CLE_CHIFFREE: &str = "1.2.840.113549.1.12.10.1.2";
const SAC_CERTIFICAT: &str = "1.2.840.113549.1.12.10.1.3";
const CERTIFICAT_X509: &str = "1.2.840.113549.1.9.22.1";
const PBES2: &str = "1.2.840.113549.1.5.13";
const PBKDF2: &str = "1.2.840.113549.1.5.12";
const PBE_SHA1_3DES: &str = "1.2.840.113549.1.12.1.3";
const PBE_SHA1_2DES: &str = "1.2.840.113549.1.12.1.4";
const PBE_SHA1_RC2_128: &str = "1.2.840.113549.1.12.1.5";
const PBE_SHA1_RC2_40: &str = "1.2.840.113549.1.12.1.6";
const HMAC_SHA1: &str = "1.2.840.113549.2.7";
const HMAC_SHA256: &str = "1.2.840.113549.2.9";
const HMAC_SHA384: &str = "1.2.840.113549.2.10";
const HMAC_SHA512: &str = "1.2.840.113549.2.11";
const AES128_CBC: &str = "2.16.840.1.101.3.4.1.2";
const AES192_CBC: &str = "2.16.840.1.101.3.4.1.22";
const AES256_CBC: &str = "2.16.840.1.101.3.4.1.42";
const DES_EDE3_CBC: &str = "1.2.840.113549.3.7";
const SHA1: &str = "1.3.14.3.2.26";
const SHA256: &str = "2.16.840.1.101.3.4.2.1";
const SHA384: &str = "2.16.840.1.101.3.4.2.2";
const SHA512: &str = "2.16.840.1.101.3.4.2.3";
/// Itérations de dérivation acceptées au plus : un fichier piégé ne bloque pas l'application.
const ITERATIONS_MAX: u64 = 10_000_000;

/// Ce que contient le fichier : la clé privée (PKCS #8, déchiffrée), et les certificats, dans
/// l'ordre du fichier (celui de la clé et ceux de sa chaîne).
#[derive(Debug, Clone, Default)]
pub(crate) struct ContenuPkcs12 {
    pub cle: Option<Vec<u8>>,
    pub certificats: Vec<Vec<u8>>,
}

fn illisible() -> Erreur {
    Erreur::simple("Ce fichier n'est pas un certificat .p12 ou .pfx lisible.")
}

fn mauvais_mot_de_passe() -> Erreur {
    Erreur::simple("Le mot de passe du certificat n'est pas le bon.")
}

fn non_pris_en_charge(oid: &str) -> Erreur {
    Erreur::simple(format!(
        "Ce certificat est protégé d'une façon qu'Automat-PDF ne sait pas lire ({oid}) : exportez-le \
         de nouveau, en .pfx chiffré en AES-256 ou en Triple DES."
    ))
}

/// Le mot de passe comme le veut PKCS #12 : UTF-16 grand-boutiste, terminé par deux zéros.
fn bmp(mot_de_passe: &str) -> Vec<u8> {
    let mut octets: Vec<u8> = mot_de_passe
        .encode_utf16()
        .flat_map(u16::to_be_bytes)
        .collect();
    octets.extend([0, 0]);
    octets
}

/// Un petit entier (itérations, longueur de clé).
fn nombre(tlv: &Tlv) -> Option<u64> {
    let chiffres = entier_positif(tlv)?;
    if chiffres.len() > 8 || tlv.contenu.first().is_some_and(|&o| o & 0x80 != 0) {
        return None;
    }
    Some(chiffres.iter().fold(0u64, |n, &o| (n << 8) | u64::from(o)))
}

/// La dérivation de clé de PKCS #12 (RFC 7292, annexe B.2) : `id` 1 pour une clé de chiffrement,
/// 2 pour un vecteur d'initialisation, 3 pour une clé de contrôle (HMAC).
fn deriver<D: Digest>(
    mot_de_passe: &[u8],
    sel: &[u8],
    id: u8,
    iterations: u64,
    longueur: usize,
) -> Vec<u8> {
    const V: usize = 64;
    let u = <D as Digest>::output_size();
    let etendre = |source: &[u8]| -> Vec<u8> {
        if source.is_empty() {
            return Vec::new();
        }
        let taille = V * source.len().div_ceil(V);
        source.iter().copied().cycle().take(taille).collect()
    };
    let mut i = [etendre(sel), etendre(mot_de_passe)].concat();
    let mut sortie = Vec::with_capacity(longueur + u);
    while sortie.len() < longueur {
        let mut a = D::new()
            .chain_update([id; V])
            .chain_update(&i)
            .finalize()
            .to_vec();
        for _ in 1..iterations {
            a = D::digest(&a).to_vec();
        }
        sortie.extend_from_slice(&a);
        if sortie.len() >= longueur {
            break;
        }
        // I = I + B + 1, par blocs de V octets.
        let b: Vec<u8> = a.iter().copied().cycle().take(V).collect();
        for bloc in i.chunks_mut(V) {
            let mut retenue = 1u16;
            for k in (0..V).rev() {
                let somme = u16::from(bloc[k]) + u16::from(b[k]) + retenue;
                bloc[k] = somme as u8;
                retenue = somme >> 8;
            }
        }
    }
    sortie.truncate(longueur);
    sortie
}

/// Le contrôle du contenu (HMAC), de la sorte que dit le fichier.
fn hmac_pkcs12<D: Digest + EagerHash>(
    mot_de_passe: &[u8],
    sel: &[u8],
    iterations: u64,
    donnees: &[u8],
) -> Vec<u8>
where
    Hmac<D>: KeyInit + Mac,
{
    let cle = deriver::<D>(
        mot_de_passe,
        sel,
        3,
        iterations,
        <D as Digest>::output_size(),
    );
    let mut mac =
        <Hmac<D> as KeyInit>::new_from_slice(&cle).expect("toute longueur de clé convient");
    Mac::update(&mut mac, donnees);
    mac.finalize().into_bytes().to_vec()
}

/// Vérifie le mot de passe avec le contrôle du fichier (MacData), s'il en a un de sorte connue.
/// Un mot de passe vide s'écrit de deux façons selon les logiciels : les deux sont essayées.
fn verifier_mot_de_passe(mac: &Tlv, donnees: &[u8], mot_de_passe: &str) -> Result<(), Erreur> {
    let mut parties = mac.enfants();
    let condense = parties.next().ok_or_else(illisible)?;
    let sel = parties
        .next()
        .map(|t| octets_de(&t))
        .ok_or_else(illisible)?;
    let iterations = parties.next().and_then(|t| nombre(&t)).unwrap_or(1);
    if iterations == 0 || iterations > ITERATIONS_MAX {
        return Err(illisible());
    }
    let mut champs = condense.enfants();
    let algorithme = champs
        .next()
        .and_then(|a| a.enfants().next())
        .and_then(|o| oid(&o))
        .ok_or_else(illisible)?;
    let attendu = champs.next().map(|t| octets_de(&t)).ok_or_else(illisible)?;
    let essais: Vec<Vec<u8>> = if mot_de_passe.is_empty() {
        vec![bmp(""), Vec::new()]
    } else {
        vec![bmp(mot_de_passe)]
    };
    for essai in essais {
        let calcule = match algorithme.as_str() {
            SHA1 => hmac_pkcs12::<Sha1>(&essai, &sel, iterations, donnees),
            SHA256 => hmac_pkcs12::<Sha256>(&essai, &sel, iterations, donnees),
            SHA384 => hmac_pkcs12::<Sha384>(&essai, &sel, iterations, donnees),
            SHA512 => hmac_pkcs12::<Sha512>(&essai, &sel, iterations, donnees),
            // Un contrôle d'une autre sorte (PBMAC1) : le déchiffrement dira si le mot de passe va.
            _ => return Ok(()),
        };
        if calcule == attendu {
            return Ok(());
        }
    }
    Err(mauvais_mot_de_passe())
}

/// Déchiffre en mode CBC, et retire le remplissage ; une erreur de remplissage veut presque
/// toujours dire un mauvais mot de passe.
fn cbc_dechiffrer<C>(chiffreur: cbc::Decryptor<C>, chiffre: &[u8]) -> Result<Vec<u8>, Erreur>
where
    C: cbc::cipher::BlockCipherDecrypt,
    cbc::Decryptor<C>: BlockModeDecrypt,
{
    let mut tampon = chiffre.to_vec();
    let clair = chiffreur
        .decrypt_padded::<Pkcs7>(&mut tampon)
        .map_err(|_| mauvais_mot_de_passe())?;
    Ok(clair.to_vec())
}

/// La clé tirée du mot de passe par PBKDF2 (PBES2), avec la fonction que dit le fichier.
fn pbkdf2(
    prf: &str,
    mot_de_passe: &[u8],
    sel: &[u8],
    iterations: u32,
    longueur: usize,
) -> Result<Vec<u8>, Erreur> {
    let mut cle = vec![0u8; longueur];
    match prf {
        HMAC_SHA1 => pbkdf2::pbkdf2_hmac::<Sha1>(mot_de_passe, sel, iterations, &mut cle),
        HMAC_SHA256 => pbkdf2::pbkdf2_hmac::<Sha256>(mot_de_passe, sel, iterations, &mut cle),
        HMAC_SHA384 => pbkdf2::pbkdf2_hmac::<Sha384>(mot_de_passe, sel, iterations, &mut cle),
        HMAC_SHA512 => pbkdf2::pbkdf2_hmac::<Sha512>(mot_de_passe, sel, iterations, &mut cle),
        autre => return Err(non_pris_en_charge(autre)),
    }
    Ok(cle)
}

/// Déchiffre un contenu PBES2 : PBKDF2, puis AES ou Triple DES en CBC.
fn dechiffrer_pbes2(
    parametres: &Tlv,
    chiffre: &[u8],
    mot_de_passe: &str,
) -> Result<Vec<u8>, Erreur> {
    let mut parties = parametres.enfants();
    let derivation = parties.next().ok_or_else(illisible)?;
    let schema = parties.next().ok_or_else(illisible)?;
    let mut champs = derivation.enfants();
    let fonction = champs.next().and_then(|o| oid(&o)).ok_or_else(illisible)?;
    if fonction != PBKDF2 {
        return Err(non_pris_en_charge(&fonction));
    }
    let reglages = champs.next().ok_or_else(illisible)?;
    let mut reglages = reglages.enfants().peekable();
    let sel = reglages
        .next()
        .filter(|t| t.est(4))
        .map(|t| octets_de(&t))
        .ok_or_else(illisible)?;
    let iterations = reglages
        .next()
        .and_then(|t| nombre(&t))
        .ok_or_else(illisible)?;
    if iterations == 0 || iterations > ITERATIONS_MAX {
        return Err(illisible());
    }
    // Longueur de clé (facultative), puis la fonction pseudo-aléatoire (HMAC-SHA1 d'office).
    let mut longueur_dite = None;
    if reglages.peek().is_some_and(|t| t.est(2)) {
        longueur_dite = reglages.next().and_then(|t| nombre(&t));
    }
    let prf = reglages
        .next()
        .and_then(|a| a.enfants().next())
        .and_then(|o| oid(&o))
        .unwrap_or_else(|| HMAC_SHA1.to_string());
    let mut champs = schema.enfants();
    let chiffrement = champs.next().and_then(|o| oid(&o)).ok_or_else(illisible)?;
    let iv = champs
        .next()
        .filter(|t| t.est(4))
        .map(|t| octets_de(&t))
        .ok_or_else(illisible)?;
    let longueur = match chiffrement.as_str() {
        AES128_CBC => 16,
        AES192_CBC | DES_EDE3_CBC => 24,
        AES256_CBC => 32,
        autre => return Err(non_pris_en_charge(autre)),
    };
    if longueur_dite.is_some_and(|n| n != longueur as u64) {
        return Err(illisible());
    }
    let iterations = iterations as u32;
    let mut dernier = mauvais_mot_de_passe();
    // Le mot de passe en UTF-8 (OpenSSL, Windows) ; sinon comme PKCS #12 l'écrit ailleurs.
    for essai in [mot_de_passe.as_bytes().to_vec(), bmp(mot_de_passe)] {
        let cle = pbkdf2(&prf, &essai, &sel, iterations, longueur)?;
        let invalide = |_| illisible();
        let clair = match chiffrement.as_str() {
            AES128_CBC => cbc_dechiffrer(
                cbc::Decryptor::<aes::Aes128>::new_from_slices(&cle, &iv).map_err(invalide)?,
                chiffre,
            ),
            AES192_CBC => cbc_dechiffrer(
                cbc::Decryptor::<aes::Aes192>::new_from_slices(&cle, &iv).map_err(invalide)?,
                chiffre,
            ),
            AES256_CBC => cbc_dechiffrer(
                cbc::Decryptor::<aes::Aes256>::new_from_slices(&cle, &iv).map_err(invalide)?,
                chiffre,
            ),
            _ => cbc_dechiffrer(
                cbc::Decryptor::<des::TdesEde3>::new_from_slices(&cle, &iv).map_err(invalide)?,
                chiffre,
            ),
        };
        match clair {
            Ok(clair) if premier(&clair).is_some() => return Ok(clair),
            Ok(_) => dernier = mauvais_mot_de_passe(),
            Err(erreur) => dernier = erreur,
        }
    }
    Err(dernier)
}

/// Déchiffre un contenu chiffré par un mot de passe, selon son algorithme.
fn dechiffrer(algorithme: &Tlv, chiffre: &[u8], mot_de_passe: &str) -> Result<Vec<u8>, Erreur> {
    let mut parties = algorithme.enfants();
    let nom = parties.next().and_then(|o| oid(&o)).ok_or_else(illisible)?;
    let parametres = parties.next().ok_or_else(illisible)?;
    if nom == PBES2 {
        return dechiffrer_pbes2(&parametres, chiffre, mot_de_passe);
    }
    let mut champs = parametres.enfants();
    let sel = champs.next().map(|t| octets_de(&t)).ok_or_else(illisible)?;
    let iterations = champs
        .next()
        .and_then(|t| nombre(&t))
        .ok_or_else(illisible)?;
    if iterations == 0 || iterations > ITERATIONS_MAX {
        return Err(illisible());
    }
    let secret = bmp(mot_de_passe);
    let cle_iv = |longueur: usize| {
        (
            deriver::<Sha1>(&secret, &sel, 1, iterations, longueur),
            deriver::<Sha1>(&secret, &sel, 2, iterations, 8),
        )
    };
    let invalide = |_| illisible();
    let clair = match nom.as_str() {
        PBE_SHA1_3DES => {
            let (cle, iv) = cle_iv(24);
            cbc_dechiffrer(
                cbc::Decryptor::<des::TdesEde3>::new_from_slices(&cle, &iv).map_err(invalide)?,
                chiffre,
            )?
        }
        PBE_SHA1_2DES => {
            let (cle, iv) = cle_iv(16);
            cbc_dechiffrer(
                cbc::Decryptor::<des::TdesEde2>::new_from_slices(&cle, &iv).map_err(invalide)?,
                chiffre,
            )?
        }
        PBE_SHA1_RC2_128 | PBE_SHA1_RC2_40 => {
            let bits = if nom == PBE_SHA1_RC2_40 { 40 } else { 128 };
            let (cle, iv) = cle_iv(bits / 8);
            let rc2 = rc2::Rc2::new_with_eff_key_len(&cle, bits);
            cbc_dechiffrer(
                cbc::Decryptor::<rc2::Rc2>::inner_iv_slice_init(rc2, &iv).map_err(invalide)?,
                chiffre,
            )?
        }
        autre => return Err(non_pris_en_charge(autre)),
    };
    if premier(&clair).is_none() {
        return Err(mauvais_mot_de_passe());
    }
    Ok(clair)
}

/// Le contenu d'un ContentInfo de données (OCTET STRING sous [0]).
fn donnees_de(info: &Tlv) -> Option<Vec<u8>> {
    let mut parties = info.enfants();
    if oid(&parties.next()?)? != DATA {
        return None;
    }
    let enveloppe = parties.next().filter(|t| t.contexte(0))?;
    Some(octets_de(&enveloppe.enfants().next()?))
}

/// Range les sacs d'un SafeContents : clés (déchiffrées) et certificats.
fn lire_sacs(sacs: &[u8], mot_de_passe: &str, contenu: &mut ContenuPkcs12) -> Result<(), Erreur> {
    let liste = premier(sacs).ok_or_else(illisible)?;
    for sac in liste.enfants() {
        let mut parties = sac.enfants();
        let Some(sorte) = parties.next().and_then(|o| oid(&o)) else {
            continue;
        };
        let Some(valeur) = parties
            .next()
            .filter(|t| t.contexte(0))
            .and_then(|t| t.enfants().next())
        else {
            continue;
        };
        match sorte.as_str() {
            SAC_CLE => {
                contenu.cle.get_or_insert_with(|| valeur.brut.to_vec());
            }
            SAC_CLE_CHIFFREE => {
                let mut champs = valeur.enfants();
                let algorithme = champs.next().ok_or_else(illisible)?;
                let chiffre = champs.next().map(|t| octets_de(&t)).ok_or_else(illisible)?;
                let cle = dechiffrer(&algorithme, &chiffre, mot_de_passe)?;
                contenu.cle.get_or_insert(cle);
            }
            SAC_CERTIFICAT => {
                let mut champs = valeur.enfants();
                if champs.next().and_then(|o| oid(&o)).as_deref() != Some(CERTIFICAT_X509) {
                    continue;
                }
                if let Some(certificat) = champs
                    .next()
                    .filter(|t| t.contexte(0))
                    .and_then(|t| t.enfants().next())
                {
                    let der = octets_de(&certificat);
                    if premier(&der).and_then(cms::certificat).is_some() {
                        contenu.certificats.push(der);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// Lit un fichier PKCS #12 : contrôle du mot de passe, puis clé et certificats.
pub(crate) fn lire(octets: &[u8], mot_de_passe: &str) -> Result<ContenuPkcs12, Erreur> {
    let pfx = premier(octets)
        .filter(|t| t.est(16))
        .ok_or_else(illisible)?;
    let mut parties = pfx.enfants();
    let _version = parties.next().filter(|t| t.est(2)).ok_or_else(illisible)?;
    let coffre = parties.next().ok_or_else(illisible)?;
    let donnees = donnees_de(&coffre).ok_or_else(|| {
        Erreur::simple(
            "Ce certificat est protégé par une clé publique, et non par un mot de passe : \
             Automat-PDF ne sait pas l'ouvrir.",
        )
    })?;
    if let Some(mac) = parties.next() {
        verifier_mot_de_passe(&mac, &donnees, mot_de_passe)?;
    }
    let mut contenu = ContenuPkcs12::default();
    let coffres = premier(&donnees).ok_or_else(illisible)?;
    for info in coffres.enfants() {
        let mut champs = info.enfants();
        let Some(sorte) = champs.next().and_then(|o| oid(&o)) else {
            continue;
        };
        match sorte.as_str() {
            DATA => {
                if let Some(sacs) = donnees_de(&info) {
                    lire_sacs(&sacs, mot_de_passe, &mut contenu)?;
                }
            }
            DONNEES_CHIFFREES => {
                // EncryptedData : version, puis EncryptedContentInfo (type, algorithme, [0] chiffré).
                let Some(chiffrees) = champs
                    .next()
                    .filter(|t| t.contexte(0))
                    .and_then(|t| t.enfants().next())
                else {
                    continue;
                };
                let Some(info_chiffree) = chiffrees.enfants().nth(1) else {
                    continue;
                };
                let mut elements = info_chiffree.enfants();
                let _type = elements.next();
                let algorithme = elements.next().ok_or_else(illisible)?;
                let Some(chiffre) = elements.next().filter(|t| t.contexte(0)) else {
                    continue;
                };
                let sacs = dechiffrer(&algorithme, &octets_de(&chiffre), mot_de_passe)?;
                lire_sacs(&sacs, mot_de_passe, &mut contenu)?;
            }
            _ => {}
        }
    }
    Ok(contenu)
}

#[cfg(test)]
pub(crate) mod essais {
    //! Des fichiers PKCS #12 d'essai, chiffrés comme le font OpenSSL 3 (AES-256, PBKDF2,
    //! HMAC-SHA256) et les exports plus anciens (Triple DES pour la clé, RC2 40 bits pour les
    //! certificats, HMAC-SHA1).
    use cbc::cipher::{BlockModeEncrypt, InnerIvInit, KeyIvInit};

    use super::*;
    use crate::der;

    /// Le chiffrement d'un fichier d'essai.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Chiffrement {
        Aes256,
        TripleDes,
    }

    fn chiffrer_cbc<C>(chiffreur: cbc::Encryptor<C>, clair: &[u8]) -> Vec<u8>
    where
        C: cbc::cipher::BlockCipherEncrypt,
        cbc::Encryptor<C>: BlockModeEncrypt,
    {
        let mut tampon = clair.to_vec();
        tampon.resize(clair.len() + 16, 0);
        chiffreur
            .encrypt_padded::<Pkcs7>(&mut tampon, clair.len())
            .unwrap()
            .to_vec()
    }

    /// Un contenu chiffré par le mot de passe, et son algorithme.
    fn chiffrer(
        clair: &[u8],
        mot_de_passe: &str,
        chiffrement: Chiffrement,
        cle: bool,
    ) -> (Vec<u8>, Vec<u8>) {
        let sel = [7u8; 8];
        match chiffrement {
            Chiffrement::Aes256 => {
                let iv = [9u8; 16];
                let mut cle_aes = [0u8; 32];
                pbkdf2::pbkdf2_hmac::<Sha256>(mot_de_passe.as_bytes(), &sel, 2048, &mut cle_aes);
                let chiffre = chiffrer_cbc(
                    cbc::Encryptor::<aes::Aes256>::new_from_slices(&cle_aes, &iv).unwrap(),
                    clair,
                );
                let algorithme = der::sequence(&[
                    &der::oid(PBES2),
                    &der::sequence(&[
                        &der::sequence(&[
                            &der::oid(PBKDF2),
                            &der::sequence(&[
                                &der::octets(&sel),
                                &der::petit(2048),
                                &der::sequence(&[&der::oid(HMAC_SHA256), &der::nul()]),
                            ]),
                        ]),
                        &der::sequence(&[&der::oid(AES256_CBC), &der::octets(&iv)]),
                    ]),
                ]);
                (algorithme, chiffre)
            }
            Chiffrement::TripleDes if cle => {
                let secret = bmp(mot_de_passe);
                let k = deriver::<Sha1>(&secret, &sel, 1, 2048, 24);
                let iv = deriver::<Sha1>(&secret, &sel, 2, 2048, 8);
                let chiffre = chiffrer_cbc(
                    cbc::Encryptor::<des::TdesEde3>::new_from_slices(&k, &iv).unwrap(),
                    clair,
                );
                (
                    der::sequence(&[
                        &der::oid(PBE_SHA1_3DES),
                        &der::sequence(&[&der::octets(&sel), &der::petit(2048)]),
                    ]),
                    chiffre,
                )
            }
            Chiffrement::TripleDes => {
                // Les certificats, en RC2 40 bits, comme OpenSSL 1.x et les exports de Windows.
                let secret = bmp(mot_de_passe);
                let k = deriver::<Sha1>(&secret, &sel, 1, 2048, 5);
                let iv = deriver::<Sha1>(&secret, &sel, 2, 2048, 8);
                let rc2 = rc2::Rc2::new_with_eff_key_len(&k, 40);
                let chiffre = chiffrer_cbc(
                    cbc::Encryptor::<rc2::Rc2>::inner_iv_slice_init(rc2, &iv).unwrap(),
                    clair,
                );
                (
                    der::sequence(&[
                        &der::oid(PBE_SHA1_RC2_40),
                        &der::sequence(&[&der::octets(&sel), &der::petit(2048)]),
                    ]),
                    chiffre,
                )
            }
        }
    }

    /// Un fichier PKCS #12 : la clé privée (PKCS #8) chiffrée, les certificats dans un contenu
    /// chiffré, le contrôle HMAC.
    pub fn p12(
        cle_pkcs8: &[u8],
        certificats: &[&[u8]],
        mot_de_passe: &str,
        chiffrement: Chiffrement,
    ) -> Vec<u8> {
        let (algorithme, cle_chiffree) = chiffrer(cle_pkcs8, mot_de_passe, chiffrement, true);
        let id_cle = der::sequence(&[
            &der::oid("1.2.840.113549.1.9.21"),
            &der::ensemble(&[&der::octets(&[1, 2, 3, 4])]),
        ]);
        let sac_cle = der::sequence(&[
            &der::oid(SAC_CLE_CHIFFREE),
            &der::contexte(
                0,
                &der::sequence(&[&algorithme, &der::octets(&cle_chiffree)]),
            ),
            &der::ensemble(&[&id_cle]),
        ]);
        let sacs_cle = der::sequence(&[&sac_cle]);
        let sacs_certificats: Vec<Vec<u8>> = certificats
            .iter()
            .map(|certificat| {
                der::sequence(&[
                    &der::oid(SAC_CERTIFICAT),
                    &der::contexte(
                        0,
                        &der::sequence(&[
                            &der::oid(CERTIFICAT_X509),
                            &der::contexte(0, &der::octets(certificat)),
                        ]),
                    ),
                ])
            })
            .collect();
        let references: Vec<&[u8]> = sacs_certificats.iter().map(Vec::as_slice).collect();
        let sacs_certificats = der::sequence(&references);
        let (algorithme, certificats_chiffres) =
            chiffrer(&sacs_certificats, mot_de_passe, chiffrement, false);
        let info_certificats = der::sequence(&[
            &der::oid(DONNEES_CHIFFREES),
            &der::contexte(
                0,
                &der::sequence(&[
                    &der::petit(0),
                    &der::sequence(&[
                        &der::oid(DATA),
                        &algorithme,
                        &der::tlv(0x80, &certificats_chiffres),
                    ]),
                ]),
            ),
        ]);
        let info_cle =
            der::sequence(&[&der::oid(DATA), &der::contexte(0, &der::octets(&sacs_cle))]);
        let coffres = der::sequence(&[&info_certificats, &info_cle]);
        let sel = [5u8; 8];
        let (condense, mac) = match chiffrement {
            Chiffrement::Aes256 => (
                SHA256,
                hmac_pkcs12::<Sha256>(&bmp(mot_de_passe), &sel, 2048, &coffres),
            ),
            Chiffrement::TripleDes => (
                SHA1,
                hmac_pkcs12::<Sha1>(&bmp(mot_de_passe), &sel, 2048, &coffres),
            ),
        };
        der::sequence(&[
            &der::petit(3),
            &der::sequence(&[&der::oid(DATA), &der::contexte(0, &der::octets(&coffres))]),
            &der::sequence(&[
                &der::sequence(&[
                    &der::sequence(&[&der::oid(condense), &der::nul()]),
                    &der::octets(&mac),
                ]),
                &der::octets(&sel),
                &der::petit(2048),
            ]),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::essais::{Chiffrement, p12};
    use super::*;

    #[test]
    fn derive_les_cles_comme_pkcs12() {
        // Vecteur de BouncyCastle (PKCS12Test) : mot de passe « smeg », SHA-1, 1 itération.
        let sel = [0x0a, 0x58, 0xcf, 0x64, 0x53, 0x0d, 0x82, 0x3f];
        let cle = deriver::<Sha1>(&bmp("smeg"), &sel, 1, 1, 24);
        assert_eq!(
            cle,
            [
                0x8a, 0xaa, 0xe6, 0x29, 0x7b, 0x6c, 0xb0, 0x46, 0x42, 0xab, 0x5b, 0x07, 0x78, 0x51,
                0x28, 0x4e, 0xb7, 0x12, 0x8f, 0x1a, 0x2a, 0x7f, 0xbc, 0xa3
            ]
        );
        let iv = deriver::<Sha1>(&bmp("smeg"), &sel, 2, 1, 8);
        assert_eq!(iv, [0x79, 0x99, 0x3d, 0xfe, 0x04, 0x8d, 0x3b, 0x76]);
    }

    #[test]
    fn lit_un_fichier_aes_et_un_fichier_triple_des() {
        let cle = b"\x30\x03\x02\x01\x00".to_vec();
        let certificat =
            crate::essais::Identite::autorite(crate::essais::CleEssai::p256("pkcs12"), "Essai")
                .certificat;
        for chiffrement in [Chiffrement::Aes256, Chiffrement::TripleDes] {
            let fichier = p12(&cle, &[&certificat], "Été 2026 !", chiffrement);
            let contenu = lire(&fichier, "Été 2026 !").unwrap();
            assert_eq!(contenu.cle.as_deref(), Some(&cle[..]), "{chiffrement:?}");
            assert_eq!(
                contenu.certificats,
                std::slice::from_ref(&certificat),
                "{chiffrement:?}"
            );
            let erreur = lire(&fichier, "ete 2026").unwrap_err();
            assert!(
                erreur.message.contains("mot de passe"),
                "{}",
                erreur.message
            );
        }
        assert!(
            lire(b"pas un certificat", "x")
                .unwrap_err()
                .message
                .contains("lisible")
        );
    }
}
