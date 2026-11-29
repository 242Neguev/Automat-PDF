//! Profils de couleur ICC (version 2), écrits ici plutôt que copiés d'un fichier : sRGB, l'espace
//! des écrans et des photos ordinaires ; et un profil CMJN simple, celui de la conversion que font
//! la plupart des lecteurs de PDF quand rien d'autre n'est dit (le rouge vaut 1 − cyan, assombri
//! par le noir). Un PDF/A s'en sert pour dire ce que valent ses couleurs.

/// Blanc de référence des profils (D50), en XYZ.
const D50: [f64; 3] = [0.9642, 1.0, 0.8249];
/// Blanc de l'écran sRGB (D65), en XYZ.
const D65: [f64; 3] = [0.9505, 1.0, 1.089];
/// sRGB linéaire vers XYZ, adapté à D50 (Bradford) : les colonnes sont le rouge, le vert, le bleu.
const RVB_VERS_XYZ: [[f64; 3]; 3] = [
    [0.436_074_7, 0.385_064_9, 0.143_080_4],
    [0.222_504_5, 0.716_878_6, 0.060_616_9],
    [0.013_932_2, 0.097_104_5, 0.714_173_3],
];
/// L'inverse : XYZ (D50) vers sRGB linéaire.
const XYZ_VERS_RVB: [[f64; 3]; 3] = [
    [3.133_856_1, -1.616_866_7, -0.490_614_6],
    [-0.978_768_4, 1.916_141_5, 0.033_454_0],
    [0.071_945_3, -0.228_991_4, 1.405_242_7],
];
/// Points de la grille des tables de conversion, sur chaque axe.
const GRILLE: usize = 9;

/// Nombre en virgule fixe 16.16 signé (s15Fixed16Number).
fn fixe(valeur: f64) -> [u8; 4] {
    ((valeur * 65_536.0).round() as i32).to_be_bytes()
}

fn xyz([x, y, z]: [f64; 3]) -> Vec<u8> {
    let mut donnees = b"XYZ \0\0\0\0".to_vec();
    for valeur in [x, y, z] {
        donnees.extend(fixe(valeur));
    }
    donnees
}

/// Description du profil (textDescriptionType) : en ASCII seulement.
fn description(texte: &str) -> Vec<u8> {
    let mut donnees = b"desc\0\0\0\0".to_vec();
    donnees.extend((texte.len() as u32 + 1).to_be_bytes());
    donnees.extend(texte.as_bytes());
    donnees.push(0);
    // Pas de version Unicode ni ScriptCode.
    donnees.extend([0u8; 4 + 4 + 2 + 1 + 67]);
    donnees
}

fn texte(texte: &str) -> Vec<u8> {
    let mut donnees = b"text\0\0\0\0".to_vec();
    donnees.extend(texte.as_bytes());
    donnees.push(0);
    donnees
}

/// Courbe de sRGB (valeur codée vers valeur linéaire), en 1 024 points.
fn courbe_srgb() -> Vec<u8> {
    const POINTS: u32 = 1024;
    let mut donnees = b"curv\0\0\0\0".to_vec();
    donnees.extend(POINTS.to_be_bytes());
    for i in 0..POINTS {
        let valeur = lineaire(f64::from(i) / f64::from(POINTS - 1));
        donnees.extend(((valeur * 65_535.0).round() as u16).to_be_bytes());
    }
    donnees
}

/// sRGB : valeur codée (0 à 1) vers lumière (0 à 1).
fn lineaire(valeur: f64) -> f64 {
    if valeur <= 0.040_45 {
        valeur / 12.92
    } else {
        ((valeur + 0.055) / 1.055).powf(2.4)
    }
}

/// sRGB : lumière (0 à 1) vers valeur codée (0 à 1).
fn codee(valeur: f64) -> f64 {
    let valeur = valeur.clamp(0.0, 1.0);
    if valeur <= 0.003_130_8 {
        valeur * 12.92
    } else {
        1.055 * valeur.powf(1.0 / 2.4) - 0.055
    }
}

fn produit(matrice: &[[f64; 3]; 3], [a, b, c]: [f64; 3]) -> [f64; 3] {
    matrice.map(|ligne| ligne[0] * a + ligne[1] * b + ligne[2] * c)
}

/// sRGB (valeurs codées, 0 à 1) vers L*a*b* (D50).
fn rvb_vers_lab(rvb: [f64; 3]) -> [f64; 3] {
    let [x, y, z] = produit(&RVB_VERS_XYZ, rvb.map(lineaire));
    let f = |t: f64| {
        if t > (6.0f64 / 29.0).powi(3) {
            t.cbrt()
        } else {
            t / (3.0 * (6.0f64 / 29.0).powi(2)) + 4.0 / 29.0
        }
    };
    let (fx, fy, fz) = (f(x / D50[0]), f(y / D50[1]), f(z / D50[2]));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// L*a*b* (D50) vers sRGB (valeurs codées, ramenées entre 0 et 1).
fn lab_vers_rvb([l, a, b]: [f64; 3]) -> [f64; 3] {
    let fy = (l + 16.0) / 116.0;
    let (fx, fz) = (fy + a / 500.0, fy - b / 200.0);
    let g = |t: f64| {
        if t > 6.0 / 29.0 {
            t.powi(3)
        } else {
            3.0 * (6.0f64 / 29.0).powi(2) * (t - 4.0 / 29.0)
        }
    };
    let xyz = [g(fx) * D50[0], g(fy) * D50[1], g(fz) * D50[2]];
    produit(&XYZ_VERS_RVB, xyz).map(codee)
}

/// CMJN vers sRGB, comme le font les lecteurs de PDF sans profil.
fn cmjn_vers_rvb([c, m, j, n]: [f64; 4]) -> [f64; 3] {
    [c, m, j].map(|v| (1.0 - v) * (1.0 - n))
}

/// sRGB vers CMJN : le noir le plus fort possible, puis ce qu'il reste en couleur.
fn rvb_vers_cmjn(rvb: [f64; 3]) -> [f64; 4] {
    let noir = 1.0 - rvb.iter().copied().fold(0.0, f64::max);
    if noir >= 1.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let [c, m, j] = rvb.map(|v| ((1.0 - v - noir) / (1.0 - noir)).clamp(0.0, 1.0));
    [c, m, j, noir]
}

/// L*a*b* codé comme dans les tables 16 bits de la version 2 (L* 100 = 0xFF00, a* 0 = 0x8000).
fn lab_code([l, a, b]: [f64; 3]) -> [u16; 3] {
    let borne = |v: f64| v.round().clamp(0.0, 65_535.0) as u16;
    [
        borne(l * 652.8),
        borne((a + 128.0) * 256.0),
        borne((b + 128.0) * 256.0),
    ]
}

fn lab_decode([l, a, b]: [f64; 3]) -> [f64; 3] {
    [
        l * 65_535.0 / 652.8,
        a * 65_535.0 / 256.0 - 128.0,
        b * 65_535.0 / 256.0 - 128.0,
    ]
}

/// Table de conversion 16 bits (lut16Type) : `entrees` canaux en entrée, `sorties` en sortie, la
/// grille calculée par `valeur` pour chaque point (coordonnées de 0 à 1, la première varie le
/// moins vite) ; courbes d'entrée et de sortie neutres.
fn table(
    entrees: usize,
    sorties: usize,
    grille: usize,
    valeur: impl Fn(&[f64]) -> Vec<u16>,
) -> Vec<u8> {
    let mut donnees = b"mft2\0\0\0\0".to_vec();
    donnees.extend([entrees as u8, sorties as u8, grille as u8, 0]);
    for (i, _) in [0; 9].iter().enumerate() {
        donnees.extend(fixe(if i % 4 == 0 { 1.0 } else { 0.0 }));
    }
    donnees.extend(2u16.to_be_bytes());
    donnees.extend(2u16.to_be_bytes());
    for _ in 0..entrees {
        donnees.extend([0u8, 0, 0xFF, 0xFF]);
    }
    let mut point = vec![0.0; entrees];
    for rang in 0..grille.pow(entrees as u32) {
        let mut reste = rang;
        for axe in (0..entrees).rev() {
            point[axe] = (reste % grille) as f64 / (grille - 1) as f64;
            reste /= grille;
        }
        for v in valeur(&point) {
            donnees.extend(v.to_be_bytes());
        }
    }
    for _ in 0..sorties {
        donnees.extend([0u8, 0, 0xFF, 0xFF]);
    }
    donnees
}

/// Le profil assemblé : en-tête, table des balises, données (une donnée partagée par plusieurs
/// balises n'est écrite qu'une fois).
fn assembler(
    classe: &[u8; 4],
    espace: &[u8; 4],
    pcs: &[u8; 4],
    balises: &[(&[u8; 4], &[u8])],
) -> Vec<u8> {
    let debut = 128 + 4 + 12 * balises.len();
    let mut donnees: Vec<u8> = Vec::new();
    let mut placees: Vec<(&[u8], usize)> = Vec::new();
    let mut table = Vec::new();
    for (signature, contenu) in balises {
        let position = match placees.iter().find(|(c, _)| c == contenu) {
            Some(&(_, position)) => position,
            None => {
                let position = debut + donnees.len();
                donnees.extend(*contenu);
                while !donnees.len().is_multiple_of(4) {
                    donnees.push(0);
                }
                placees.push((contenu, position));
                position
            }
        };
        table.extend(*signature);
        table.extend((position as u32).to_be_bytes());
        table.extend((contenu.len() as u32).to_be_bytes());
    }
    let taille = debut + donnees.len();
    let mut profil = Vec::with_capacity(taille);
    profil.extend((taille as u32).to_be_bytes());
    profil.extend([0u8; 4]);
    profil.extend([0x02, 0x10, 0x00, 0x00]);
    profil.extend(classe);
    profil.extend(espace);
    profil.extend(pcs);
    // Date de création : fixe, le profil est toujours le même.
    for valeur in [2026u16, 11, 29, 0, 0, 0] {
        profil.extend(valeur.to_be_bytes());
    }
    profil.extend(b"acsp");
    profil.extend([0u8; 4 * 4 + 8 + 4]);
    for valeur in D50 {
        profil.extend(fixe(valeur));
    }
    profil.extend([0u8; 4 + 16 + 28]);
    debug_assert_eq!(profil.len(), 128);
    profil.extend((balises.len() as u32).to_be_bytes());
    profil.extend(table);
    profil.extend(donnees);
    profil
}

const DROITS: &str = "No copyright, use freely (Automat-PDF)";

/// Profil sRGB (IEC 61966-2.1) : matrice et courbes, comme celui des écrans.
pub(crate) fn srgb() -> Vec<u8> {
    let courbe = courbe_srgb();
    let colonne = |i: usize| xyz([RVB_VERS_XYZ[0][i], RVB_VERS_XYZ[1][i], RVB_VERS_XYZ[2][i]]);
    let (rouge, vert, bleu) = (colonne(0), colonne(1), colonne(2));
    let (nom, droits, blanc) = (description("sRGB IEC61966-2.1"), texte(DROITS), xyz(D65));
    assembler(
        b"mntr",
        b"RGB ",
        b"XYZ ",
        &[
            (b"desc", &nom),
            (b"cprt", &droits),
            (b"wtpt", &blanc),
            (b"rXYZ", &rouge),
            (b"gXYZ", &vert),
            (b"bXYZ", &bleu),
            (b"rTRC", &courbe),
            (b"gTRC", &courbe),
            (b"bTRC", &courbe),
        ],
    )
}

/// Profil CMJN simple : la conversion des lecteurs de PDF sans profil, dans les deux sens.
pub(crate) fn cmjn_simple() -> Vec<u8> {
    let vers_lab = table(4, 3, GRILLE, |p| {
        lab_code(rvb_vers_lab(cmjn_vers_rvb([p[0], p[1], p[2], p[3]]))).to_vec()
    });
    let depuis_lab = table(3, 4, 17, |p| {
        rvb_vers_cmjn(lab_vers_rvb(lab_decode([p[0], p[1], p[2]])))
            .map(|v| (v * 65_535.0).round() as u16)
            .to_vec()
    });
    // Tout est dans la gamme : la table des couleurs hors gamme ne dit que 0.
    let gamme = table(3, 1, 2, |_| vec![0]);
    let (nom, droits, blanc) = (
        description("CMYK simple (Automat-PDF)"),
        texte(DROITS),
        xyz(D50),
    );
    assembler(
        b"prtr",
        b"CMYK",
        b"Lab ",
        &[
            (b"desc", &nom),
            (b"cprt", &droits),
            (b"wtpt", &blanc),
            (b"A2B0", &vers_lab),
            (b"A2B1", &vers_lab),
            (b"A2B2", &vers_lab),
            (b"B2A0", &depuis_lab),
            (b"B2A1", &depuis_lab),
            (b"B2A2", &depuis_lab),
            (b"gamt", &gamme),
        ],
    )
}

/// Ce que dit l'en-tête d'un profil : sa version (majeure), sa classe et son espace de couleur.
pub(crate) fn entete(profil: &[u8]) -> Option<(u8, [u8; 4], [u8; 4])> {
    if profil.len() < 128 || &profil[36..40] != b"acsp" {
        return None;
    }
    let mut classe = [0; 4];
    let mut espace = [0; 4];
    classe.copy_from_slice(&profil[12..16]);
    espace.copy_from_slice(&profil[16..20]);
    Some((profil[8], classe, espace))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn balise<'a>(profil: &'a [u8], signature: &[u8; 4]) -> Option<&'a [u8]> {
        let nombre = u32::from_be_bytes(profil[128..132].try_into().ok()?) as usize;
        (0..nombre).find_map(|i| {
            let entree = &profil[132 + 12 * i..144 + 12 * i];
            (&entree[..4] == signature).then(|| {
                let position = u32::from_be_bytes(entree[4..8].try_into().unwrap()) as usize;
                let taille = u32::from_be_bytes(entree[8..12].try_into().unwrap()) as usize;
                &profil[position..position + taille]
            })
        })
    }

    #[test]
    fn profils_bien_formes() {
        for (profil, classe, espace) in [
            (srgb(), *b"mntr", *b"RGB "),
            (cmjn_simple(), *b"prtr", *b"CMYK"),
        ] {
            assert_eq!(entete(&profil), Some((2, classe, espace)));
            let taille = u32::from_be_bytes(profil[..4].try_into().unwrap()) as usize;
            assert_eq!(taille, profil.len());
            assert!(balise(&profil, b"desc").is_some_and(|d| &d[..4] == b"desc"));
            assert!(balise(&profil, b"wtpt").is_some_and(|d| d.len() == 20));
        }
        // Les trois courbes de sRGB partagent leurs données.
        let srgb = srgb();
        assert_eq!(balise(&srgb, b"rTRC"), balise(&srgb, b"bTRC"));
        assert!(srgb.len() < 3_000, "{}", srgb.len());
    }

    #[test]
    fn conversions_coherentes() {
        // Blanc, noir, rouge pur : retrouvés au retour.
        let blanc = rvb_vers_lab([1.0, 1.0, 1.0]);
        assert!((blanc[0] - 100.0).abs() < 0.05 && blanc[1].abs() < 0.05 && blanc[2].abs() < 0.05);
        assert!(rvb_vers_lab([0.0, 0.0, 0.0])[0].abs() < 1e-9);
        for rvb in [[1.0, 0.0, 0.0], [0.2, 0.5, 0.8], [0.9, 0.9, 0.1]] {
            let retour = lab_vers_rvb(rvb_vers_lab(rvb));
            for (a, b) in rvb.iter().zip(retour) {
                assert!((a - b).abs() < 1e-3, "{rvb:?} → {retour:?}");
            }
        }
        assert_eq!(rvb_vers_cmjn([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0, 1.0]);
        let cmjn = rvb_vers_cmjn([1.0, 0.0, 0.0]);
        assert_eq!(cmjn_vers_rvb(cmjn), [1.0, 0.0, 0.0]);
        assert_eq!(lab_code([100.0, 0.0, 0.0]), [0xFF00, 0x8000, 0x8000]);
    }
}
