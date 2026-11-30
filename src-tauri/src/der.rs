//! Écriture DER (ASN.1) : de quoi composer une signature CMS, ses attributs et une demande
//! d'horodatage (signer avec un certificat, 1.0.0) ; les essais s'en servent aussi pour fabriquer
//! leurs certificats (les dates, les textes et les clés publiques ne servent qu'à eux). La lecture
//! est dans `cms.rs`.

/// Un élément : son étiquette, sa longueur (forme courte ou longue), son contenu.
pub fn tlv(etiquette: u8, contenu: &[u8]) -> Vec<u8> {
    let mut sortie = vec![etiquette];
    if contenu.len() < 0x80 {
        sortie.push(contenu.len() as u8);
    } else {
        let octets = contenu.len().to_be_bytes();
        let debut = octets
            .iter()
            .position(|&o| o != 0)
            .unwrap_or(octets.len() - 1);
        sortie.push(0x80 | (octets.len() - debut) as u8);
        sortie.extend_from_slice(&octets[debut..]);
    }
    sortie.extend_from_slice(contenu);
    sortie
}

pub fn sequence(parties: &[&[u8]]) -> Vec<u8> {
    tlv(0x30, &parties.concat())
}

/// Un SET OF, ses éléments triés (DER).
pub fn ensemble(parties: &[&[u8]]) -> Vec<u8> {
    let mut triees = parties.to_vec();
    triees.sort();
    tlv(0x31, &triees.concat())
}

/// Un entier positif (ses octets, en grand-boutiste).
pub fn entier(octets: &[u8]) -> Vec<u8> {
    let mut chiffres: Vec<u8> = octets.iter().copied().skip_while(|&o| o == 0).collect();
    if chiffres.first().is_none_or(|&o| o & 0x80 != 0) {
        chiffres.insert(0, 0);
    }
    tlv(0x02, &chiffres)
}

pub fn petit(n: u64) -> Vec<u8> {
    entier(&n.to_be_bytes())
}

/// Un identifiant d'objet, écrit « 1.2.840.113549.1.7.2 ».
pub fn oid(texte: &str) -> Vec<u8> {
    let arcs: Vec<u64> = texte.split('.').filter_map(|a| a.parse().ok()).collect();
    let mut contenu = Vec::new();
    if arcs.len() >= 2 {
        for &arc in std::iter::once(&(arcs[0] * 40 + arcs[1])).chain(&arcs[2..]) {
            let mut septets = vec![(arc & 0x7f) as u8];
            let mut reste = arc >> 7;
            while reste > 0 {
                septets.push((reste & 0x7f) as u8 | 0x80);
                reste >>= 7;
            }
            septets.reverse();
            contenu.extend(septets);
        }
    }
    tlv(0x06, &contenu)
}

pub fn octets(contenu: &[u8]) -> Vec<u8> {
    tlv(0x04, contenu)
}

#[cfg(test)]
pub fn bits(contenu: &[u8]) -> Vec<u8> {
    tlv(0x03, &[&[0u8][..], contenu].concat())
}

#[cfg(test)]
pub fn utf8(texte: &str) -> Vec<u8> {
    tlv(0x0c, texte.as_bytes())
}

pub fn nul() -> Vec<u8> {
    vec![0x05, 0x00]
}

pub fn booleen(vrai: bool) -> Vec<u8> {
    vec![0x01, 0x01, if vrai { 0xff } else { 0x00 }]
}

/// `[n]`, construit (EXPLICIT, ou IMPLICIT d'une structure).
pub fn contexte(n: u8, contenu: &[u8]) -> Vec<u8> {
    tlv(0xa0 | n, contenu)
}

#[cfg(test)]
fn chiffres(secondes: i64) -> String {
    crate::cms::iso(secondes)
        .chars()
        .filter(char::is_ascii_digit)
        .collect()
}

/// Une date UTCTime (« 261130120000Z »).
#[cfg(test)]
pub fn utc(secondes: i64) -> Vec<u8> {
    tlv(0x17, format!("{}Z", &chiffres(secondes)[2..]).as_bytes())
}

/// Une date GeneralizedTime (« 20261130120000Z »).
#[cfg(test)]
pub fn generalise(secondes: i64) -> Vec<u8> {
    tlv(0x18, format!("{}Z", chiffres(secondes)).as_bytes())
}

/// L'identifiant de SHA-256, avec ses paramètres nuls.
pub fn sha256() -> Vec<u8> {
    sequence(&[&oid("2.16.840.1.101.3.4.2.1"), &nul()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecrit_les_elements_en_der() {
        assert_eq!(
            oid("1.2.840.113549.1.7.2"),
            [
                0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02
            ]
        );
        assert_eq!(entier(&[0x80]), [0x02, 0x02, 0x00, 0x80]);
        assert_eq!(entier(&[0, 0, 5]), [0x02, 0x01, 0x05]);
        assert_eq!(petit(0), [0x02, 0x01, 0x00]);
        assert_eq!(tlv(0x04, &[7; 200])[..3], [0x04, 0x81, 200]);
        assert_eq!(tlv(0x04, &[7; 300])[..4], [0x04, 0x82, 0x01, 0x2c]);
        // Un SET OF est trié.
        assert_eq!(
            ensemble(&[&[0x02, 0x01, 0x09], &[0x02, 0x01, 0x01]]),
            [0x31, 0x06, 0x02, 0x01, 0x01, 0x02, 0x01, 0x09]
        );
        assert_eq!(
            utc(1_767_225_600),
            [&[0x17, 13][..], b"260101000000Z"].concat()
        );
        assert_eq!(
            generalise(1_767_225_600),
            [&[0x18, 15][..], b"20260101000000Z"].concat()
        );
    }
}
