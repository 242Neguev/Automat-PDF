//! Vérifier l'accessibilité (1.6.0) : ce qui manque à un PDF pour qu'un lecteur d'écran (personnes
//! aveugles ou malvoyantes) le lise et qu'on le parcoure au clavier, règle par règle, d'après la
//! norme PDF/UA (ISO 14289-1) et le protocole Matterhorn qui la décline en points de contrôle :
//! - le document : balisé, balises connues, langue, titre affiché, signets d'un long document,
//!   pages qui ne sont qu'une image, permission des lecteurs d'écran s'il est protégé ;
//! - le contenu des pages : tout balisé, ou marqué comme décoration (« artefact ») ; commentaires
//!   et liens balisés ; ordre de tabulation ; caractères que chaque police sait nommer ;
//! - les formulaires : champs balisés et décrits ;
//! - les textes de remplacement : images et formules décrites, ni imbriqués ni sans contenu ;
//! - les tableaux (lignes, cellules, en-têtes, régularité), les listes, les niveaux de titres.
//!
//! Ce qu'un programme ne peut pas juger (l'ordre de lecture, le contraste des couleurs) est laissé
//! à vérifier soi-même. Rien n'est modifié.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use lopdf::content::Content;
use lopdf::{Dictionary, Document, Object, ObjectId, Permissions, Stream};
use serde::Serialize;

use crate::erreur::Erreur;
use crate::{pdf, texte};

/// Exemples gardés au plus, par règle.
const EXEMPLES: usize = 5;
/// Au-delà, l'arbre des balises n'est plus suivi (fichier malformé ou piégé).
const ELEMENTS_MAX: usize = 200_000;
const PROFONDEUR_MAX: usize = 256;
/// Formulaires XObject imbriqués suivis au plus.
const FORMES_MAX: usize = 12;
/// Contenu d'une page lu au plus, décompressé.
const CONTENU_MAX: usize = 64 << 20;
/// Au-delà, un document doit avoir des signets.
const PAGES_SANS_SIGNETS: usize = 20;
/// En dessous de ce nombre de caractères (hors espaces), une page compte comme sans texte.
const TEXTE_MIN: usize = 3;

/// Les types de balises standard (PDF 1.7, et ceux qu'ajoute PDF 2.0).
pub(crate) const STANDARD: &[&str] = &[
    "Document",
    "Part",
    "Art",
    "Sect",
    "Div",
    "BlockQuote",
    "Caption",
    "TOC",
    "TOCI",
    "Index",
    "NonStruct",
    "Private",
    "H",
    "H1",
    "H2",
    "H3",
    "H4",
    "H5",
    "H6",
    "P",
    "L",
    "LI",
    "Lbl",
    "LBody",
    "Table",
    "TR",
    "TH",
    "TD",
    "THead",
    "TBody",
    "TFoot",
    "Span",
    "Quote",
    "Note",
    "Reference",
    "BibEntry",
    "Code",
    "Link",
    "Annot",
    "Ruby",
    "RB",
    "RT",
    "RP",
    "Warichu",
    "WT",
    "WP",
    "Figure",
    "Formula",
    "Form",
    "DocumentFragment",
    "Aside",
    "Title",
    "FENote",
    "Sub",
    "Em",
    "Strong",
    "Artifact",
];

/// L'état d'une règle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Etat {
    Reussi,
    Echec,
    /// À vérifier soi-même : un programme ne peut pas en juger.
    Manuel,
    /// Le PDF n'a rien de ce que la règle regarde (pas de tableau, pas de formulaire…).
    SansObjet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Categorie {
    Document,
    Pages,
    Formulaires,
    TextesDeRemplacement,
    Tableaux,
    Listes,
    Titres,
}

/// Une règle vérifiée : sa clé (ses textes sont dans l'interface), son état, combien d'éléments
/// sont en défaut, sur quelles pages (à partir de 1), et quelques exemples (une balise inconnue,
/// une police, un champ, les niveaux de titres qui se suivent mal…).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Regle {
    pub cle: &'static str,
    pub categorie: Categorie,
    pub etat: Etat,
    pub nombre: usize,
    pub pages: Vec<usize>,
    pub exemples: Vec<String>,
}

/// La vérification d'un PDF : son nombre de pages, s'il est balisé, et chaque règle.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    pub pages: usize,
    pub balise: bool,
    pub regles: Vec<Regle>,
}

#[cfg(test)]
impl Verification {
    /// La règle de cette clé.
    pub fn regle(&self, cle: &str) -> Option<&Regle> {
        self.regles.iter().find(|regle| regle.cle == cle)
    }
}

/// Ce qu'une règle a trouvé en défaut.
#[derive(Default)]
struct Constat {
    nombre: usize,
    pages: BTreeSet<usize>,
    exemples: Vec<String>,
}

impl Constat {
    /// Un défaut, sur la page `page` (à partir de 0), avec un exemple.
    fn noter(&mut self, page: Option<usize>, exemple: Option<String>) {
        self.nombre += 1;
        if let Some(page) = page {
            self.pages.insert(page + 1);
        }
        if let Some(exemple) = exemple
            && self.exemples.len() < EXEMPLES
            && !self.exemples.contains(&exemple)
        {
            self.exemples.push(exemple);
        }
    }

    fn regle(self, cle: &'static str, categorie: Categorie, applicable: bool) -> Regle {
        let etat = match (applicable, self.nombre) {
            (false, _) => Etat::SansObjet,
            (true, 0) => Etat::Reussi,
            (true, _) => Etat::Echec,
        };
        Regle {
            cle,
            categorie,
            etat,
            nombre: self.nombre,
            pages: self.pages.into_iter().collect(),
            exemples: self.exemples,
        }
    }
}

fn manuelle(cle: &'static str, categorie: Categorie) -> Regle {
    Regle {
        cle,
        categorie,
        etat: Etat::Manuel,
        nombre: 0,
        pages: Vec::new(),
        exemples: Vec::new(),
    }
}

pub(crate) fn resoudre<'a>(document: &'a Document, objet: &'a Object) -> &'a Object {
    match objet {
        Object::Reference(id) => document.get_object(*id).unwrap_or(objet),
        _ => objet,
    }
}

pub(crate) fn dictionnaire<'a>(
    document: &'a Document,
    objet: &'a Object,
) -> Option<&'a Dictionary> {
    match resoudre(document, objet) {
        Object::Dictionary(dictionnaire) => Some(dictionnaire),
        Object::Stream(flux) => Some(&flux.dict),
        _ => None,
    }
}

pub(crate) fn nom<'a>(
    document: &'a Document,
    dictionnaire: &'a Dictionary,
    cle: &[u8],
) -> Option<&'a [u8]> {
    dictionnaire
        .get(cle)
        .ok()
        .and_then(|objet| resoudre(document, objet).as_name().ok())
}

pub(crate) fn entier(document: &Document, dictionnaire: &Dictionary, cle: &[u8]) -> Option<i64> {
    dictionnaire
        .get(cle)
        .ok()
        .and_then(|objet| resoudre(document, objet).as_i64().ok())
}

/// Un texte du PDF, non vide une fois les blancs retirés.
pub(crate) fn texte_de(
    document: &Document,
    dictionnaire: &Dictionary,
    cle: &[u8],
) -> Option<String> {
    let objet = resoudre(document, dictionnaire.get(cle).ok()?);
    let texte = lopdf::decode_text_string(objet).ok()?;
    let texte = texte.trim();
    (!texte.is_empty()).then(|| texte.to_string())
}

/// Les éléments d'un tableau du PDF (lui-même par référence, au besoin), ou l'objet seul.
pub(crate) fn liste<'a>(document: &'a Document, objet: &'a Object) -> Vec<&'a Object> {
    match objet {
        Object::Array(elements) => elements.iter().collect(),
        Object::Reference(id) => match document.get_object(*id) {
            Ok(Object::Array(elements)) => elements.iter().collect(),
            _ => vec![objet],
        },
        _ => vec![objet],
    }
}

/// Un contenu désigné par une balise : un morceau balisé d'une page (MCID), ou un objet
/// (commentaire, lien, champ).
#[derive(Debug, Clone, Copy)]
enum Contenu {
    Mcid { page: Option<ObjectId>, mcid: i64 },
    Objet { page: Option<ObjectId> },
}

/// Un élément de l'arbre des balises.
#[derive(Debug, Default)]
struct Element {
    /// Le type écrit, et le type standard auquel la table des rôles (RoleMap) le ramène.
    type_ecrit: String,
    type_standard: String,
    /// Un texte de remplacement (Alt), un texte réel (ActualText).
    alt: bool,
    texte_reel: bool,
    /// La page de l'élément (la sienne, ou celle de son parent).
    page: Option<ObjectId>,
    parent: Option<usize>,
    enfants: Vec<usize>,
    contenus: Vec<Contenu>,
    /// Une cellule : colonnes et lignes qu'elle couvre, des en-têtes désignés (Headers), et pour un
    /// en-tête, sa portée (Scope : sa colonne, sa ligne, ou les deux).
    colonnes: usize,
    lignes: usize,
    entetes: bool,
    portee: bool,
}

impl Element {
    fn est(&self, types: &[&str]) -> bool {
        types.contains(&self.type_standard.as_str())
    }

    /// Le niveau d'un titre numéroté (H1 à H6).
    fn niveau(&self) -> Option<usize> {
        match self.type_standard.as_bytes() {
            [b'H', chiffre @ b'1'..=b'6'] => Some(usize::from(chiffre - b'0')),
            _ => None,
        }
    }
}

/// L'arbre des balises d'un PDF, dans l'ordre du document, les clés de son ParentTree, et
/// l'élément qui désigne chaque objet (commentaire, lien, champ).
#[derive(Debug, Default)]
struct Arbre {
    present: bool,
    elements: Vec<Element>,
    parents: HashSet<i64>,
    objets: HashMap<ObjectId, usize>,
}

impl Arbre {
    fn lire(document: &Document) -> Self {
        let mut arbre = Arbre::default();
        let Some(racine) = document
            .catalog()
            .ok()
            .and_then(|catalogue| catalogue.get(b"StructTreeRoot").ok())
            .and_then(|objet| dictionnaire(document, objet))
        else {
            return arbre;
        };
        arbre.present = true;
        let roles = racine
            .get(b"RoleMap")
            .ok()
            .and_then(|objet| dictionnaire(document, objet));
        let mut vus = HashSet::new();
        if let Ok(k) = racine.get(b"K") {
            for enfant in liste(document, k) {
                arbre.lire_element(document, enfant, None, None, roles, &mut vus, 0);
            }
        }
        if let Ok(parents) = racine.get(b"ParentTree") {
            cles_nombres(document, parents, &mut arbre.parents, 0);
        }
        arbre
    }

    #[allow(clippy::too_many_arguments)]
    fn lire_element(
        &mut self,
        document: &Document,
        objet: &Object,
        parent: Option<usize>,
        page_parent: Option<ObjectId>,
        roles: Option<&Dictionary>,
        vus: &mut HashSet<ObjectId>,
        profondeur: usize,
    ) {
        if profondeur > PROFONDEUR_MAX || self.elements.len() >= ELEMENTS_MAX {
            return;
        }
        if let Object::Reference(id) = objet
            && !vus.insert(*id)
        {
            return;
        }
        let Some(element) = dictionnaire(document, objet) else {
            return;
        };
        let Some(type_ecrit) = nom(document, element, b"S") else {
            return;
        };
        let page = element
            .get(b"Pg")
            .ok()
            .and_then(|objet| objet.as_reference().ok())
            .or(page_parent);
        let (colonnes, lignes, entetes, portee) = attributs_de_tableau(document, element);
        let rang = self.elements.len();
        self.elements.push(Element {
            type_ecrit: String::from_utf8_lossy(type_ecrit).into_owned(),
            type_standard: role(document, type_ecrit, roles),
            alt: texte_de(document, element, b"Alt").is_some(),
            texte_reel: texte_de(document, element, b"ActualText").is_some(),
            page,
            parent,
            colonnes,
            lignes,
            entetes,
            portee,
            ..Element::default()
        });
        if let Some(parent) = parent {
            self.elements[parent].enfants.push(rang);
        }
        let Ok(k) = element.get(b"K") else {
            return;
        };
        for enfant in liste(document, k) {
            if let Object::Integer(mcid) = enfant {
                self.elements[rang]
                    .contenus
                    .push(Contenu::Mcid { page, mcid: *mcid });
                continue;
            }
            let Some(sorte) = dictionnaire(document, enfant) else {
                continue;
            };
            let page_de = |sorte: &Dictionary| {
                sorte
                    .get(b"Pg")
                    .ok()
                    .and_then(|objet| objet.as_reference().ok())
                    .or(page)
            };
            match nom(document, sorte, b"Type") {
                Some(b"MCR") => {
                    if let Some(mcid) = entier(document, sorte, b"MCID") {
                        let page = page_de(sorte);
                        self.elements[rang]
                            .contenus
                            .push(Contenu::Mcid { page, mcid });
                    }
                }
                Some(b"OBJR") => {
                    let page = page_de(sorte);
                    self.elements[rang].contenus.push(Contenu::Objet { page });
                    if let Ok(objet) = sorte.get(b"Obj").and_then(Object::as_reference) {
                        self.objets.insert(objet, rang);
                    }
                }
                _ => {
                    self.lire_element(
                        document,
                        enfant,
                        Some(rang),
                        page,
                        roles,
                        vus,
                        profondeur + 1,
                    );
                }
            }
        }
    }

    /// Le type standard du parent d'un élément.
    fn type_du_parent(&self, rang: usize) -> Option<&str> {
        self.elements[rang]
            .parent
            .map(|parent| self.elements[parent].type_standard.as_str())
    }

    /// Les descendants d'un élément (lui exclu).
    fn descendants(&self, rang: usize) -> Vec<usize> {
        let mut trouves = Vec::new();
        let mut pile: Vec<usize> = self.elements[rang].enfants.clone();
        while let Some(suivant) = pile.pop() {
            trouves.push(suivant);
            pile.extend(self.elements[suivant].enfants.iter().copied());
        }
        trouves
    }

    /// La page (à partir de 0) d'un élément : la sienne, sinon celle du premier contenu de sa
    /// descendance.
    fn page(&self, rang: usize, rangs: &HashMap<ObjectId, usize>) -> Option<usize> {
        let mut pile = vec![rang];
        let mut vus = 0;
        while let Some(suivant) = pile.pop() {
            vus += 1;
            if vus > 10_000 {
                break;
            }
            let element = &self.elements[suivant];
            let premier = element
                .page
                .into_iter()
                .chain(element.contenus.iter().filter_map(|contenu| match contenu {
                    Contenu::Mcid { page, .. } | Contenu::Objet { page } => *page,
                }))
                .find_map(|page| rangs.get(&page).copied());
            if premier.is_some() {
                return premier;
            }
            pile.extend(element.enfants.iter().rev().copied());
        }
        None
    }

    /// Les contenus balisés (MCID) que désigne l'arbre, page par page.
    fn mcids(&self) -> HashMap<ObjectId, HashSet<i64>> {
        let mut parpage: HashMap<ObjectId, HashSet<i64>> = HashMap::new();
        for element in &self.elements {
            for contenu in &element.contenus {
                if let Contenu::Mcid {
                    page: Some(page),
                    mcid,
                } = contenu
                {
                    parpage.entry(*page).or_default().insert(*mcid);
                }
            }
        }
        parpage
    }
}

/// Le type standard auquel la table des rôles ramène un type (un type standard reste le même).
pub(crate) fn role(document: &Document, ecrit: &[u8], roles: Option<&Dictionary>) -> String {
    let mut actuel = ecrit.to_vec();
    for _ in 0..16 {
        let texte = String::from_utf8_lossy(&actuel).into_owned();
        if STANDARD.contains(&texte.as_str()) {
            return texte;
        }
        match roles.and_then(|roles| nom(document, roles, &actuel)) {
            Some(suivant) if suivant != actuel.as_slice() => actuel = suivant.to_vec(),
            _ => return texte,
        }
    }
    String::from_utf8_lossy(&actuel).into_owned()
}

/// Les attributs de tableau d'une cellule : colonnes et lignes couvertes, en-têtes désignés,
/// portée d'un en-tête.
fn attributs_de_tableau(document: &Document, element: &Dictionary) -> (usize, usize, bool, bool) {
    let mut attributs = (1, 1, false, false);
    let Ok(a) = element.get(b"A") else {
        return attributs;
    };
    for objet in liste(document, a) {
        let Some(dictionnaire) = dictionnaire(document, objet) else {
            continue;
        };
        if nom(document, dictionnaire, b"O") != Some(b"Table") {
            continue;
        }
        if let Some(colonnes) = entier(document, dictionnaire, b"ColSpan") {
            attributs.0 = colonnes.clamp(1, 1_000) as usize;
        }
        if let Some(lignes) = entier(document, dictionnaire, b"RowSpan") {
            attributs.1 = lignes.clamp(1, 1_000) as usize;
        }
        // Une liste vide (que certains logiciels écrivent) ne désigne aucun en-tête.
        if let Ok(entetes) = dictionnaire.get(b"Headers")
            && liste(document, entetes)
                .iter()
                .any(|entete| match resoudre(document, entete) {
                    Object::String(identifiant, _) => !identifiant.is_empty(),
                    _ => false,
                })
        {
            attributs.2 = true;
        }
        if dictionnaire.has(b"Scope") {
            attributs.3 = true;
        }
    }
    attributs
}

/// Les clés d'un arbre de nombres (le ParentTree).
fn cles_nombres(document: &Document, noeud: &Object, cles: &mut HashSet<i64>, profondeur: usize) {
    if profondeur > 32 || cles.len() > ELEMENTS_MAX {
        return;
    }
    let Some(noeud) = dictionnaire(document, noeud) else {
        return;
    };
    if let Ok(nombres) = noeud.get(b"Nums") {
        for paire in liste(document, nombres).chunks(2) {
            if let Some(cle) = paire
                .first()
                .and_then(|cle| resoudre(document, cle).as_i64().ok())
            {
                cles.insert(cle);
            }
        }
    }
    if let Ok(enfants) = noeud.get(b"Kids") {
        for enfant in liste(document, enfants) {
            cles_nombres(document, enfant, cles, profondeur + 1);
        }
    }
}

/// Ce que dessine une page : hors de toute balise (ni contenu balisé, ni artefact), en tout, les
/// images, et les contenus balisés (MCID) qu'elle porte.
#[derive(Debug, Default)]
struct Marquage {
    hors_balises: usize,
    dessins: usize,
    images: usize,
    mcids: HashSet<i64>,
    /// Les polices qui affichent du texte visible (par l'adresse de leur dictionnaire) : une
    /// police qui ne sert qu'à du texte invisible (celui d'un scan reconnu) n'a pas à être
    /// incorporée.
    polices_visibles: HashSet<usize>,
}

/// Les dictionnaires de ressources d'une page (les siens, puis ceux hérités).
pub(crate) fn ressources_de_page(document: &Document, page: ObjectId) -> Vec<&Dictionary> {
    let Ok((propres, heritees)) = document.get_page_resources(page) else {
        return Vec::new();
    };
    propres
        .into_iter()
        .chain(
            heritees
                .iter()
                .filter_map(|id| document.get_dictionary(*id).ok()),
        )
        .collect()
}

/// Une entrée nommée d'une catégorie de ressources (XObject, Properties, Font…).
pub(crate) fn ressource<'a>(
    document: &'a Document,
    ressources: &[&'a Dictionary],
    categorie: &[u8],
    nom_ressource: &[u8],
) -> Option<&'a Object> {
    ressources.iter().find_map(|ressources| {
        let categorie = dictionnaire(document, ressources.get(categorie).ok()?)?;
        categorie.get(nom_ressource).ok()
    })
}

fn analyser_page(document: &Document, page: ObjectId) -> Marquage {
    let mut marquage = Marquage::default();
    let contenu = document
        .get_page_content_with_limit(page, CONTENU_MAX)
        .unwrap_or_default();
    let ressources = ressources_de_page(document, page);
    analyser(
        document,
        &contenu,
        &ressources,
        &mut Vec::new(),
        &mut marquage,
        0,
    );
    marquage
}

/// Parcourt un contenu : `pile` dit, pour chaque séquence marquée ouverte, si elle balise ce
/// qu'elle contient (MCID) ou le marque comme décoration (Artifact).
fn analyser(
    document: &Document,
    contenu: &[u8],
    ressources: &[&Dictionary],
    pile: &mut Vec<bool>,
    marquage: &mut Marquage,
    profondeur: usize,
) {
    let Ok(contenu) = Content::decode(contenu) else {
        return;
    };
    // La police et le mode de rendu du texte (3 et 7 : invisible), gardés par « q ».
    let (mut police, mut rendu): (Option<Vec<u8>>, i64) = (None, 0);
    let mut sauves: Vec<(Option<Vec<u8>>, i64)> = Vec::new();
    for operation in &contenu.operations {
        let couvert = pile.iter().any(|&couvre| couvre);
        match operation.operator.as_str() {
            "q" => sauves.push((police.clone(), rendu)),
            "Q" => {
                if let Some((avant, rendu_avant)) = sauves.pop() {
                    (police, rendu) = (avant, rendu_avant);
                }
            }
            "Tf" => {
                police = operation
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .map(<[u8]>::to_vec)
            }
            "Tr" => {
                rendu = operation
                    .operands
                    .first()
                    .and_then(|o| o.as_i64().ok())
                    .unwrap_or(0)
            }
            "BDC" => {
                let artefact =
                    operation.operands.first().and_then(|o| o.as_name().ok()) == Some(b"Artifact");
                let proprietes = match operation.operands.get(1) {
                    Some(Object::Dictionary(proprietes)) => Some(proprietes),
                    Some(Object::Name(nom_propriete)) => {
                        ressource(document, ressources, b"Properties", nom_propriete)
                            .and_then(|objet| dictionnaire(document, objet))
                    }
                    _ => None,
                };
                let mcid = proprietes.and_then(|proprietes| entier(document, proprietes, b"MCID"));
                if let Some(mcid) = mcid {
                    marquage.mcids.insert(mcid);
                }
                pile.push(artefact || mcid.is_some());
            }
            "BMC" => {
                let artefact =
                    operation.operands.first().and_then(|o| o.as_name().ok()) == Some(b"Artifact");
                pile.push(artefact);
            }
            "EMC" => {
                pile.pop();
            }
            "Tj" | "TJ" | "'" | "\"" | "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*"
            | "sh" | "BI" => {
                if matches!(operation.operator.as_str(), "Tj" | "TJ" | "'" | "\"")
                    && rendu != 3
                    && rendu != 7
                    && let Some(dict) = police
                        .as_deref()
                        .and_then(|nom_police| ressource(document, ressources, b"Font", nom_police))
                        .and_then(|objet| dictionnaire(document, objet))
                {
                    marquage
                        .polices_visibles
                        .insert(dict as *const Dictionary as usize);
                }
                marquage.dessins += 1;
                if operation.operator == "BI" {
                    marquage.images += 1;
                }
                if !couvert {
                    marquage.hors_balises += 1;
                }
            }
            "Do" => {
                let Some(flux) = operation
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|nom_objet| ressource(document, ressources, b"XObject", nom_objet))
                    .and_then(|objet| resoudre(document, objet).as_stream().ok())
                else {
                    continue;
                };
                match nom(document, &flux.dict, b"Subtype") {
                    Some(b"Image") => {
                        marquage.dessins += 1;
                        marquage.images += 1;
                        if !couvert {
                            marquage.hors_balises += 1;
                        }
                    }
                    Some(b"Form") if profondeur < FORMES_MAX => {
                        analyser_forme(document, flux, ressources, pile, marquage, profondeur);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}

/// Le contenu d'un formulaire XObject, dans la séquence marquée où il est dessiné.
fn analyser_forme(
    document: &Document,
    flux: &Stream,
    ressources_parent: &[&Dictionary],
    pile: &[bool],
    marquage: &mut Marquage,
    profondeur: usize,
) {
    let contenu = flux
        .decompressed_content()
        .unwrap_or_else(|_| flux.content.clone());
    let propres = flux
        .dict
        .get(b"Resources")
        .ok()
        .and_then(|objet| dictionnaire(document, objet));
    let ressources: Vec<&Dictionary> = match propres {
        Some(propres) => vec![propres],
        None => ressources_parent.to_vec(),
    };
    // Une copie : un formulaire mal formé (EMC en trop) ne ferme pas les séquences de la page.
    let mut interne = pile.to_vec();
    analyser(
        document,
        &contenu,
        &ressources,
        &mut interne,
        marquage,
        profondeur + 1,
    );
}

/// Les polices des pages (et des formulaires qu'elles dessinent) : nom, sait-elle dire quels
/// caractères elle affiche, et la première page où elle sert.
fn polices(document: &Document, pages: &[ObjectId]) -> Vec<(String, bool, bool, usize, usize)> {
    let mut vues: HashSet<ObjectId> = HashSet::new();
    let mut trouvees = Vec::new();
    for (rang, &page) in pages.iter().enumerate() {
        let mut a_lire: Vec<(&Dictionary, usize)> = ressources_de_page(document, page)
            .into_iter()
            .map(|ressources| (ressources, 0))
            .collect();
        while let Some((ressources, profondeur)) = a_lire.pop() {
            if let Some(polices) = ressources
                .get(b"Font")
                .ok()
                .and_then(|objet| dictionnaire(document, objet))
            {
                for (_, objet) in polices.iter() {
                    if let Object::Reference(id) = objet
                        && !vues.insert(*id)
                    {
                        continue;
                    }
                    if let Some(police) = dictionnaire(document, objet) {
                        let nom_police = nom(document, police, b"BaseFont")
                            .map(|nom_police| String::from_utf8_lossy(nom_police).into_owned())
                            .unwrap_or_else(|| "?".into());
                        trouvees.push((
                            nom_police,
                            police_codee(document, police),
                            police_incorporee(document, police),
                            rang,
                            police as *const Dictionary as usize,
                        ));
                    }
                }
            }
            if profondeur >= FORMES_MAX {
                continue;
            }
            if let Some(objets) = ressources
                .get(b"XObject")
                .ok()
                .and_then(|objet| dictionnaire(document, objet))
            {
                for (_, objet) in objets.iter() {
                    if let Object::Reference(id) = objet
                        && !vues.insert(*id)
                    {
                        continue;
                    }
                    if let Ok(flux) = resoudre(document, objet).as_stream()
                        && nom(document, &flux.dict, b"Subtype") == Some(b"Form")
                        && let Some(propres) = flux
                            .dict
                            .get(b"Resources")
                            .ok()
                            .and_then(|objet| dictionnaire(document, objet))
                    {
                        a_lire.push((propres, profondeur + 1));
                    }
                }
            }
        }
    }
    trouvees
}

/// Le programme d'une police est-il dans le fichier (une police Type 3 dessine elle-même ses
/// glyphes) ?
fn police_incorporee(document: &Document, police: &Dictionary) -> bool {
    let descripteur_a_un_programme = |police: &Dictionary| {
        police
            .get(b"FontDescriptor")
            .ok()
            .and_then(|objet| dictionnaire(document, objet))
            .is_some_and(|descripteur| {
                descripteur.has(b"FontFile")
                    || descripteur.has(b"FontFile2")
                    || descripteur.has(b"FontFile3")
            })
    };
    match nom(document, police, b"Subtype") {
        Some(b"Type3") => true,
        Some(b"Type0") => police
            .get(b"DescendantFonts")
            .ok()
            .and_then(|objet| liste(document, objet).first().copied())
            .and_then(|objet| dictionnaire(document, objet))
            .is_some_and(descripteur_a_un_programme),
        _ => descripteur_a_un_programme(police),
    }
}

/// Une police dit-elle quels caractères elle affiche : une table ToUnicode, un codage standard
/// (ou des noms de glyphes), ou un jeu de caractères asiatique prédéfini.
fn police_codee(document: &Document, police: &Dictionary) -> bool {
    if police.has(b"ToUnicode") {
        return true;
    }
    match nom(document, police, b"Subtype") {
        Some(b"Type0") => {
            let codage = nom(document, police, b"Encoding");
            let ordre = police
                .get(b"DescendantFonts")
                .ok()
                .and_then(|objet| liste(document, objet).first().copied())
                .and_then(|objet| dictionnaire(document, objet))
                .and_then(|descendante| descendante.get(b"CIDSystemInfo").ok())
                .and_then(|objet| dictionnaire(document, objet))
                .and_then(|info| texte_de(document, info, b"Ordering"));
            codage.is_some_and(|codage| !codage.starts_with(b"Identity"))
                && ordre.is_some_and(|ordre| {
                    matches!(ordre.as_str(), "GB1" | "CNS1" | "Japan1" | "Korea1" | "KR")
                })
        }
        Some(b"Type3") => false,
        Some(b"TrueType") => {
            let symbolique = police
                .get(b"FontDescriptor")
                .ok()
                .and_then(|objet| dictionnaire(document, objet))
                .and_then(|descripteur| entier(document, descripteur, b"Flags"))
                .is_some_and(|drapeaux| drapeaux & 4 != 0);
            police.has(b"Encoding") || !symbolique
        }
        // Type 1 : ses glyphes ont des noms, que les lecteurs savent lire.
        _ => true,
    }
}

/// Les annotations d'une page, avec leur identifiant quand elles sont désignées par référence.
fn annotations_de_page(
    document: &Document,
    page: ObjectId,
) -> Vec<(Option<ObjectId>, &Dictionary)> {
    let Some(liste_annotations) = document
        .get_dictionary(page)
        .ok()
        .and_then(|page| page.get(b"Annots").ok())
    else {
        return Vec::new();
    };
    liste(document, liste_annotations)
        .into_iter()
        .filter_map(|objet| {
            let id = objet.as_reference().ok();
            dictionnaire(document, objet).map(|annotation| (id, annotation))
        })
        .collect()
}

/// Les données des vidéos et des sons (MediaClip de sorte MCD), où qu'elles soient : leur
/// description (Alt) et leur type (CT) sont-ils là ?
pub(crate) fn medias(document: &Document) -> Vec<(bool, bool)> {
    fn chercher(objet: &Object, trouves: &mut Vec<(bool, bool)>, profondeur: usize) {
        if profondeur > 32 {
            return;
        }
        match objet {
            Object::Dictionary(dict) => {
                let est = |cle: &[u8], valeur: &[u8]| {
                    dict.get(cle).and_then(Object::as_name).ok() == Some(valeur)
                };
                if est(b"Type", b"MediaClip") && est(b"S", b"MCD") {
                    let decrit = dict
                        .get(b"Alt")
                        .and_then(Object::as_array)
                        .is_ok_and(|alt| !alt.is_empty());
                    trouves.push((decrit, dict.has(b"CT")));
                }
                for (_, valeur) in dict.iter() {
                    chercher(valeur, trouves, profondeur + 1);
                }
            }
            Object::Array(elements) => {
                for element in elements {
                    chercher(element, trouves, profondeur + 1);
                }
            }
            Object::Stream(flux) => chercher(
                &Object::Dictionary(flux.dict.clone()),
                trouves,
                profondeur + 1,
            ),
            _ => {}
        }
    }
    let mut trouves = Vec::new();
    for objet in document.objects.values() {
        if let Object::Dictionary(_) = objet {
            chercher(objet, &mut trouves, 0);
        }
    }
    trouves
}

/// Le titre des métadonnées XMP (dc:title).
pub(crate) fn titre_xmp(xmp: &str) -> Option<String> {
    let debut = xmp.find("<dc:title")?;
    let reste = &xmp[debut..];
    let element = reste.find("<rdf:li")?;
    let ouvert = reste[element..].find('>')? + element + 1;
    let fin = reste[ouvert..].find("</rdf:li>")? + ouvert;
    let titre = reste[ouvert..fin].trim();
    (!titre.is_empty()).then(|| titre.to_string())
}

/// Une langue écrite comme il faut (« fr », « fr-FR », « en-US »…).
pub(crate) fn langue_valable(langue: &str) -> bool {
    let mut morceaux = langue.split('-');
    let premier = morceaux.next().unwrap_or("");
    (2..=8).contains(&premier.len())
        && premier.chars().all(|c| c.is_ascii_alphabetic())
        && morceaux.all(|morceau| {
            (1..=8).contains(&morceau.len()) && morceau.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

/// Un champ de formulaire au bout de l'arborescence, visible : son nom complet, s'il est décrit (TU).
struct Champ {
    nom: String,
    decrit: bool,
}

fn champs(document: &Document) -> Vec<Champ> {
    let mut trouves = Vec::new();
    let Some(racines) = document
        .catalog()
        .ok()
        .and_then(|catalogue| catalogue.get(b"AcroForm").ok())
        .and_then(|objet| dictionnaire(document, objet))
        .and_then(|formulaire| formulaire.get(b"Fields").ok())
    else {
        return trouves;
    };
    let mut vus = HashSet::new();
    let mut pile: Vec<(&Object, String, bool, usize)> = liste(document, racines)
        .into_iter()
        .map(|objet| (objet, String::new(), false, 0))
        .collect();
    while let Some((objet, prefixe, decrit_parent, profondeur)) = pile.pop() {
        if profondeur > 32 || trouves.len() > ELEMENTS_MAX {
            continue;
        }
        if let Object::Reference(id) = objet
            && !vus.insert(*id)
        {
            continue;
        }
        let Some(champ) = dictionnaire(document, objet) else {
            continue;
        };
        let partiel = texte_de(document, champ, b"T").unwrap_or_default();
        let nom_complet = match (prefixe.is_empty(), partiel.is_empty()) {
            (true, _) => partiel,
            (false, true) => prefixe,
            (false, false) => format!("{prefixe}.{partiel}"),
        };
        let decrit = decrit_parent || texte_de(document, champ, b"TU").is_some();
        // Ses enfants qui sont des champs (ils ont un nom) ; sinon, ce sont ses widgets.
        let enfants: Vec<&Object> = champ
            .get(b"Kids")
            .ok()
            .map(|kids| liste(document, kids))
            .unwrap_or_default()
            .into_iter()
            .filter(|enfant| dictionnaire(document, enfant).is_some_and(|d| d.has(b"T")))
            .collect();
        if enfants.is_empty() {
            // Ses widgets : lui-même, ou ses enfants sans nom ; tous cachés, il ne se voit pas.
            let widgets: Vec<&Dictionary> = match champ.get(b"Kids") {
                Ok(kids) => liste(document, kids)
                    .into_iter()
                    .filter_map(|kid| dictionnaire(document, kid))
                    .collect(),
                Err(_) => vec![champ],
            };
            let cache = !widgets.is_empty()
                && widgets
                    .iter()
                    .all(|widget| entier(document, widget, b"F").is_some_and(|f| f & 2 != 0));
            if !cache {
                trouves.push(Champ {
                    nom: nom_complet,
                    decrit,
                });
            }
        } else {
            pile.extend(
                enfants
                    .into_iter()
                    .map(|enfant| (enfant, nom_complet.clone(), decrit, profondeur + 1)),
            );
        }
    }
    trouves
}

/// La vérification d'un PDF.
pub fn verifier(octets: Arc<Vec<u8>>, nom_fichier: &str) -> Result<Verification, Erreur> {
    let document = pdf::charger(&octets, nom_fichier)?;
    let pages: Vec<ObjectId> = document.get_pages().into_values().collect();
    let rangs: HashMap<ObjectId, usize> = pages
        .iter()
        .enumerate()
        .map(|(rang, &id)| (id, rang))
        .collect();
    let textes = texte::textes(octets.clone(), nom_fichier).unwrap_or_default();
    let catalogue = document.catalog().ok();
    let arbre = Arbre::lire(&document);
    let marquages: Vec<Marquage> = pages
        .iter()
        .map(|&page| analyser_page(&document, page))
        .collect();
    let du_catalogue = |cle: &[u8]| catalogue.and_then(|catalogue| catalogue.get(cle).ok());
    let mut regles = Vec::new();

    // ------------------------------------------------------------------ Le document
    // Chiffré : ses droits sont gardés dans l'état de chiffrement (le PDF est déchiffré en mémoire).
    let mut autorisation = Constat::default();
    let droits = document
        .encryption_state
        .as_ref()
        .map(|chiffrement| chiffrement.permissions());
    if droits.is_some_and(|droits| !droits.contains(Permissions::COPYABLE_FOR_ACCESSIBILITY)) {
        autorisation.noter(None, None);
    }
    regles.push(autorisation.regle("autorisation", Categorie::Document, droits.is_some()));

    let mut en_image = Constat::default();
    for (rang, marquage) in marquages.iter().enumerate() {
        let sans_texte = textes
            .get(rang)
            .is_none_or(|texte| texte.chars().filter(|c| !c.is_whitespace()).count() < TEXTE_MIN);
        if sans_texte && marquage.images > 0 {
            en_image.noter(Some(rang), None);
        }
    }
    regles.push(en_image.regle("pagesEnImage", Categorie::Document, !pages.is_empty()));

    let marque = du_catalogue(b"MarkInfo")
        .and_then(|objet| dictionnaire(&document, objet))
        .and_then(|info| info.get(b"Marked").ok())
        .and_then(|objet| resoudre(&document, objet).as_bool().ok())
        .unwrap_or(false);
    let balise = arbre.present && marque && !arbre.elements.is_empty();
    let mut balisage = Constat::default();
    if !balise {
        let manque = match (arbre.present && !arbre.elements.is_empty(), marque) {
            (false, _) => "StructTreeRoot",
            (true, false) => "MarkInfo",
            (true, true) => "",
        };
        balisage.noter(None, (!manque.is_empty()).then(|| manque.to_string()));
    }
    regles.push(balisage.regle("balise", Categorie::Document, true));

    let mut inconnues = Constat::default();
    for (rang, element) in arbre.elements.iter().enumerate() {
        if !STANDARD.contains(&element.type_standard.as_str()) {
            inconnues.noter(arbre.page(rang, &rangs), Some(element.type_ecrit.clone()));
        }
    }
    regles.push(inconnues.regle("balisesConnues", Categorie::Document, arbre.present));

    regles.push(manuelle("ordreLecture", Categorie::Document));

    let mut langue = Constat::default();
    let ecrite = catalogue.and_then(|catalogue| texte_de(&document, catalogue, b"Lang"));
    match &ecrite {
        Some(ecrite) if langue_valable(ecrite) => {}
        Some(ecrite) => langue.noter(None, Some(ecrite.clone())),
        None => langue.noter(None, None),
    }
    regles.push(langue.regle("langue", Categorie::Document, true));

    let mut titre = Constat::default();
    let xmp = du_catalogue(b"Metadata")
        .and_then(|objet| resoudre(&document, objet).as_stream().ok())
        .map(|flux| {
            String::from_utf8_lossy(
                &flux
                    .decompressed_content()
                    .unwrap_or_else(|_| flux.content.clone()),
            )
            .into_owned()
        });
    let a_un_titre = xmp.as_deref().and_then(titre_xmp).is_some()
        || document
            .trailer
            .get(b"Info")
            .ok()
            .and_then(|objet| dictionnaire(&document, objet))
            .and_then(|info| texte_de(&document, info, b"Title"))
            .is_some();
    let affiche = du_catalogue(b"ViewerPreferences")
        .and_then(|objet| dictionnaire(&document, objet))
        .and_then(|preferences| preferences.get(b"DisplayDocTitle").ok())
        .and_then(|objet| resoudre(&document, objet).as_bool().ok())
        .unwrap_or(false);
    if !a_un_titre {
        titre.noter(None, Some("sans titre".into()));
    }
    if !affiche {
        titre.noter(None, Some("DisplayDocTitle".into()));
    }
    regles.push(titre.regle("titre", Categorie::Document, true));

    let mut metadonnees = Constat::default();
    match xmp.as_deref() {
        None => metadonnees.noter(None, Some("XMP".into())),
        Some(xmp) if titre_xmp(xmp).is_none() => metadonnees.noter(None, Some("dc:title".into())),
        Some(_) => {}
    }
    regles.push(metadonnees.regle("metadonnees", Categorie::Document, true));

    let mut signets = Constat::default();
    let a_des_signets = du_catalogue(b"Outlines")
        .and_then(|objet| dictionnaire(&document, objet))
        .is_some_and(|signets| signets.has(b"First"));
    if !a_des_signets {
        signets.noter(None, None);
    }
    regles.push(signets.regle(
        "signets",
        Categorie::Document,
        pages.len() > PAGES_SANS_SIGNETS,
    ));

    regles.push(manuelle("contraste", Categorie::Document));

    // ------------------------------------------------------------------ Les pages
    let designes = arbre.mcids();
    let mut contenu = Constat::default();
    for (rang, (&page, marquage)) in pages.iter().zip(&marquages).enumerate() {
        let connus = designes.get(&page);
        let orphelins = marquage
            .mcids
            .iter()
            .filter(|mcid| connus.is_none_or(|connus| !connus.contains(mcid)))
            .count();
        let hors = if balise {
            marquage.hors_balises + orphelins
        } else {
            marquage.dessins
        };
        if hors > 0 {
            contenu.noter(Some(rang), None);
        }
    }
    let dessine = marquages.iter().any(|marquage| marquage.dessins > 0);
    regles.push(contenu.regle("contenuBalise", Categorie::Pages, dessine));

    let mut annotations = Constat::default();
    let mut decrites = Constat::default();
    let mut widgets = Constat::default();
    let mut tabulation = Constat::default();
    let (mut a_des_annotations, mut a_des_widgets) = (false, false);
    for (rang, &page) in pages.iter().enumerate() {
        let mut sur_la_page = false;
        for (id, annotation) in annotations_de_page(&document, page) {
            let sorte = nom(&document, annotation, b"Subtype");
            let cachee = entier(&document, annotation, b"F").is_some_and(|f| f & 2 != 0);
            if sorte == Some(b"Popup") || cachee {
                continue;
            }
            sur_la_page = true;
            let balisee = entier(&document, annotation, b"StructParent")
                .is_some_and(|cle| arbre.parents.contains(&cle));
            if sorte == Some(b"Widget") {
                a_des_widgets = true;
                if !balisee {
                    widgets.noter(Some(rang), None);
                }
            } else {
                a_des_annotations = true;
                let nom_sorte = sorte.map(|s| String::from_utf8_lossy(s).into_owned());
                if !balisee {
                    annotations.noter(Some(rang), nom_sorte.clone());
                }
                // Décrite : par son texte (Contents) ; sauf un lien, aussi par sa balise (Alt).
                let decrite = texte_de(&document, annotation, b"Contents").is_some()
                    || (sorte != Some(b"Link")
                        && id
                            .and_then(|id| arbre.objets.get(&id))
                            .is_some_and(|&element| arbre.elements[element].alt));
                if !decrite {
                    decrites.noter(Some(rang), nom_sorte);
                }
            }
        }
        let ordre = document
            .get_dictionary(page)
            .ok()
            .and_then(|page| nom(&document, page, b"Tabs"));
        if sur_la_page && ordre != Some(b"S") {
            tabulation.noter(Some(rang), None);
        }
    }
    regles.push(annotations.regle("annotationsBalisees", Categorie::Pages, a_des_annotations));
    regles.push(decrites.regle("annotationsDecrites", Categorie::Pages, a_des_annotations));
    regles.push(tabulation.regle(
        "ordreTabulation",
        Categorie::Pages,
        a_des_annotations || a_des_widgets,
    ));

    let mut codage = Constat::default();
    let mut incorporees = Constat::default();
    let polices = polices(&document, &pages);
    let visibles: HashSet<usize> = marquages
        .iter()
        .flat_map(|marquage| marquage.polices_visibles.iter().copied())
        .collect();
    for (nom_police, codee, incorporee, page, cle) in &polices {
        if !codee {
            codage.noter(Some(*page), Some(nom_police.clone()));
        }
        // Une police doit être dans le fichier dès qu'elle affiche du texte visible.
        if !incorporee && visibles.contains(cle) {
            incorporees.noter(Some(*page), Some(nom_police.clone()));
        }
    }
    regles.push(codage.regle("codage", Categorie::Pages, !polices.is_empty()));
    regles.push(incorporees.regle("polices", Categorie::Pages, !polices.is_empty()));

    let medias = medias(&document);
    let mut medias_decrits = Constat::default();
    for (decrit, type_donne) in &medias {
        if !decrit {
            medias_decrits.noter(None, Some("Alt".into()));
        }
        if !type_donne {
            medias_decrits.noter(None, Some("CT".into()));
        }
    }
    regles.push(medias_decrits.regle("medias", Categorie::Pages, !medias.is_empty()));

    // ------------------------------------------------------------------ Les formulaires
    regles.push(widgets.regle("champsBalises", Categorie::Formulaires, a_des_widgets));
    let champs = champs(&document);
    let mut descriptions = Constat::default();
    for champ in champs.iter().filter(|champ| !champ.decrit) {
        descriptions.noter(None, Some(champ.nom.clone()));
    }
    regles.push(descriptions.regle(
        "descriptionsChamps",
        Categorie::Formulaires,
        !champs.is_empty(),
    ));

    // ------------------------------------------------------------------ Textes de remplacement
    let elements = &arbre.elements;
    let avec = |types: &[&str]| elements.iter().any(|element| element.est(types));
    let mut figures = Constat::default();
    let mut formules = Constat::default();
    let mut imbriques = Constat::default();
    let mut sans_contenu = Constat::default();
    for (rang, element) in elements.iter().enumerate() {
        let decrit = element.alt || element.texte_reel;
        if element.est(&["Figure"]) && !decrit {
            figures.noter(arbre.page(rang, &rangs), None);
        }
        if element.est(&["Formula"]) && !decrit {
            formules.noter(arbre.page(rang, &rangs), None);
        }
        if element.alt {
            if arbre
                .descendants(rang)
                .iter()
                .any(|&descendant| elements[descendant].alt)
            {
                imbriques.noter(
                    arbre.page(rang, &rangs),
                    Some(element.type_standard.clone()),
                );
            }
            if element.enfants.is_empty() && element.contenus.is_empty() {
                sans_contenu.noter(
                    arbre.page(rang, &rangs),
                    Some(element.type_standard.clone()),
                );
            }
        }
    }
    let avec_alt = elements.iter().any(|element| element.alt);
    regles.push(figures.regle(
        "figures",
        Categorie::TextesDeRemplacement,
        avec(&["Figure"]),
    ));
    regles.push(imbriques.regle("altImbriques", Categorie::TextesDeRemplacement, avec_alt));
    regles.push(sans_contenu.regle("altSansContenu", Categorie::TextesDeRemplacement, avec_alt));
    regles.push(formules.regle(
        "formules",
        Categorie::TextesDeRemplacement,
        avec(&["Formula"]),
    ));

    // ------------------------------------------------------------------ Tableaux
    let tableaux = avec(&["Table", "TR", "TH", "TD"]);
    let mut lignes = Constat::default();
    let mut cellules = Constat::default();
    let mut entetes = Constat::default();
    let mut regularite = Constat::default();
    for (rang, element) in elements.iter().enumerate() {
        let parent = arbre.type_du_parent(rang);
        if element.est(&["TR"]) && !matches!(parent, Some("Table" | "THead" | "TBody" | "TFoot")) {
            lignes.noter(arbre.page(rang, &rangs), parent.map(str::to_string));
        }
        if element.est(&["TH", "TD"]) && parent != Some("TR") {
            cellules.noter(
                arbre.page(rang, &rangs),
                Some(format!(
                    "{} dans {}",
                    element.type_standard,
                    parent.unwrap_or("?")
                )),
            );
        }
        if !element.est(&["Table"]) {
            continue;
        }
        let rangees = rangees_du_tableau(&arbre, rang);
        let cellules_du_tableau: Vec<&Element> = rangees
            .iter()
            .flat_map(|&rangee| elements[rangee].enfants.iter())
            .map(|&cellule| &elements[cellule])
            .filter(|cellule| cellule.est(&["TH", "TD"]))
            .collect();
        // Des en-têtes (TH), ou des cellules qui désignent les leurs (Headers). Sans Headers,
        // chaque en-tête dit sa portée (Scope : sa colonne ou sa ligne), comme le veut PDF/UA.
        let designes = cellules_du_tableau.iter().any(|cellule| cellule.entetes);
        let en_tete: Vec<&&Element> = cellules_du_tableau
            .iter()
            .filter(|cellule| cellule.est(&["TH"]))
            .collect();
        if en_tete.is_empty() && !designes {
            entetes.noter(arbre.page(rang, &rangs), None);
        } else if !designes && en_tete.iter().any(|cellule| !cellule.portee) {
            entetes.noter(arbre.page(rang, &rangs), Some("Scope".into()));
        }
        let largeurs = largeurs_des_rangees(&arbre, &rangees);
        if largeurs
            .iter()
            .any(|&largeur| Some(&largeur) != largeurs.first())
        {
            let largeurs: Vec<String> = largeurs.iter().map(usize::to_string).collect();
            regularite.noter(arbre.page(rang, &rangs), Some(largeurs.join(", ")));
        }
    }
    regles.push(lignes.regle("lignes", Categorie::Tableaux, tableaux));
    regles.push(cellules.regle("cellules", Categorie::Tableaux, tableaux));
    regles.push(entetes.regle("entetes", Categorie::Tableaux, avec(&["Table"])));
    regles.push(regularite.regle("regularite", Categorie::Tableaux, avec(&["Table"])));

    // ------------------------------------------------------------------ Listes
    let listes = avec(&["L", "LI", "Lbl", "LBody"]);
    let mut elements_liste = Constat::default();
    let mut etiquettes = Constat::default();
    for (rang, element) in elements.iter().enumerate() {
        let parent = arbre.type_du_parent(rang);
        if element.est(&["LI"]) && parent != Some("L") {
            elements_liste.noter(
                arbre.page(rang, &rangs),
                Some(format!("LI dans {}", parent.unwrap_or("?"))),
            );
        }
        if element.est(&["Lbl", "LBody"]) && parent != Some("LI") {
            etiquettes.noter(
                arbre.page(rang, &rangs),
                Some(format!(
                    "{} dans {}",
                    element.type_standard,
                    parent.unwrap_or("?")
                )),
            );
        }
    }
    regles.push(elements_liste.regle("elementsListe", Categorie::Listes, listes));
    regles.push(etiquettes.regle("etiquettesListe", Categorie::Listes, listes));

    // ------------------------------------------------------------------ Titres
    let mut niveaux = Constat::default();
    let mut precedent: Option<usize> = None;
    let mut titres = false;
    for (rang, element) in elements.iter().enumerate() {
        let Some(niveau) = element.niveau() else {
            continue;
        };
        titres = true;
        match precedent {
            None if niveau != 1 => niveaux.noter(
                arbre.page(rang, &rangs),
                Some(format!("premier titre : H{niveau}")),
            ),
            Some(avant) if niveau > avant + 1 => niveaux.noter(
                arbre.page(rang, &rangs),
                Some(format!("H{avant} puis H{niveau}")),
            ),
            _ => {}
        }
        precedent = Some(niveau);
    }
    regles.push(niveaux.regle("niveauxTitres", Categorie::Titres, titres));

    Ok(Verification {
        pages: pages.len(),
        balise,
        regles,
    })
}

/// Les rangées (TR) d'un tableau : ses enfants, et ceux de ses THead, TBody, TFoot.
fn rangees_du_tableau(arbre: &Arbre, tableau: usize) -> Vec<usize> {
    let mut rangees = Vec::new();
    for &enfant in &arbre.elements[tableau].enfants {
        let element = &arbre.elements[enfant];
        if element.est(&["TR"]) {
            rangees.push(enfant);
        } else if element.est(&["THead", "TBody", "TFoot"]) {
            rangees.extend(
                element
                    .enfants
                    .iter()
                    .copied()
                    .filter(|&petit| arbre.elements[petit].est(&["TR"])),
            );
        }
    }
    rangees
}

/// Le nombre de colonnes de chaque rangée, cellules étendues (ColSpan) et cellules des rangées du
/// dessus qui descendent (RowSpan) comprises.
fn largeurs_des_rangees(arbre: &Arbre, rangees: &[usize]) -> Vec<usize> {
    // Pour chaque colonne : combien de rangées encore la cellule du dessus occupe.
    let mut occupees: Vec<usize> = Vec::new();
    let mut largeurs = Vec::new();
    for &rangee in rangees {
        let mut colonne = 0;
        for &cellule in &arbre.elements[rangee].enfants {
            let cellule = &arbre.elements[cellule];
            if !cellule.est(&["TH", "TD"]) {
                continue;
            }
            while occupees.get(colonne).is_some_and(|&reste| reste > 0) {
                colonne += 1;
            }
            for suivante in colonne..colonne + cellule.colonnes {
                if suivante >= occupees.len() {
                    occupees.resize(suivante + 1, 0);
                }
                occupees[suivante] = cellule.lignes;
            }
            colonne += cellule.colonnes;
        }
        largeurs.push(occupees.iter().filter(|&&reste| reste > 0).count());
        for reste in &mut occupees {
            *reste = reste.saturating_sub(1);
        }
    }
    largeurs
}

#[cfg(test)]
pub(crate) mod tests {
    use lopdf::dictionary;

    use super::*;
    use crate::essais::{pdf_herite, scan};

    /// Les objets d'un PDF balisé d'essai, pour les modifier dans un essai.
    pub(crate) struct Balise {
        pub document: Document,
        pub page: ObjectId,
        pub catalogue: ObjectId,
        pub titre: ObjectId,
        pub figure: ObjectId,
        pub liste: ObjectId,
        pub element: ObjectId,
        pub tableau: ObjectId,
        pub rangees: [ObjectId; 2],
        pub cellules: [ObjectId; 4],
        pub lien: ObjectId,
        pub champ: ObjectId,
        pub contenu: ObjectId,
        pub racine: ObjectId,
    }

    impl Balise {
        pub fn octets(&mut self) -> Vec<u8> {
            let mut octets = Vec::new();
            self.document.save_to(&mut octets).unwrap();
            octets
        }

        pub fn verifier(&mut self) -> Verification {
            verifier(Arc::new(self.octets()), "balisé.pdf").unwrap()
        }

        pub fn dictionnaire(&mut self, id: ObjectId) -> &mut Dictionary {
            self.document.get_dictionary_mut(id).unwrap()
        }

        /// Les enfants (K) d'un élément.
        pub fn enfants(&mut self, id: ObjectId) -> &mut Vec<Object> {
            self.dictionnaire(id)
                .get_mut(b"K")
                .unwrap()
                .as_array_mut()
                .unwrap()
        }
    }

    /// Un PDF d'une page, bien balisé : un titre H1, un paragraphe, une image décrite, une liste
    /// d'un élément (Lbl, LBody), un tableau de deux rangées (deux en-têtes, deux cellules), un
    /// lien vers un site et un champ de formulaire décrit ; un filet marqué comme décoration ; la
    /// langue, le titre affiché, l'ordre de tabulation de la structure.
    pub(crate) fn pdf_balise() -> Balise {
        let mut document = Document::with_version("1.7");
        let arbre_pages = document.new_object_id();
        let page = document.new_object_id();
        let racine = document.new_object_id();
        let police = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
            "Encoding" => "WinAnsiEncoding",
        });
        let image = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            vec![128],
        ));
        let texte = |mcid: i64, balise: &str, y: i64, mots: &str| {
            format!("/{balise} <</MCID {mcid}>> BDC BT /F1 12 Tf 72 {y} Td ({mots}) Tj ET EMC\n")
        };
        let contenu = [
            texte(0, "H1", 780, "Guide d'accueil"),
            texte(1, "P", 750, "Bienvenue dans l'equipe."),
            "/Figure <</MCID 2>> BDC q 100 0 0 50 72 680 cm /Im1 Do Q EMC\n".to_string(),
            "/Artifact BMC 0 0 1 rg 72 660 450 1 re f EMC\n".to_string(),
            texte(3, "Lbl", 640, "1."),
            texte(4, "LBody", 640, "Lire ce guide"),
            texte(5, "TH", 600, "Jour"),
            texte(6, "TH", 600, "Heure"),
            texte(7, "TD", 580, "Lundi"),
            texte(8, "TD", 580, "9 h"),
            texte(9, "Link", 540, "Site de la societe"),
        ]
        .concat();
        let flux = document.add_object(Stream::new(dictionary! {}, contenu.into_bytes()));
        let structure = |document: &mut Document, s: &str, parent: ObjectId, k: Object| {
            document.add_object(dictionary! {
                "Type" => "StructElem", "S" => Object::Name(s.as_bytes().to_vec()),
                "P" => parent, "Pg" => page, "K" => k,
            })
        };
        let doc = document.new_object_id();
        let titre = structure(&mut document, "H1", doc, vec![0.into()].into());
        let paragraphe = structure(&mut document, "P", doc, vec![1.into()].into());
        let figure = structure(&mut document, "Figure", doc, vec![2.into()].into());
        document
            .get_dictionary_mut(figure)
            .unwrap()
            .set("Alt", lopdf::text_string("Logo de la société"));
        let liste = document.new_object_id();
        let element = document.new_object_id();
        let etiquette = structure(&mut document, "Lbl", element, vec![3.into()].into());
        let corps = structure(&mut document, "LBody", element, vec![4.into()].into());
        document.objects.insert(
            element,
            Object::Dictionary(dictionary! {
                "Type" => "StructElem", "S" => "LI", "P" => liste, "Pg" => page,
                "K" => vec![etiquette.into(), corps.into()],
            }),
        );
        document.objects.insert(
            liste,
            Object::Dictionary(dictionary! {
                "Type" => "StructElem", "S" => "L", "P" => doc, "Pg" => page,
                "K" => vec![element.into()],
            }),
        );
        let tableau = document.new_object_id();
        let rangees = [document.new_object_id(), document.new_object_id()];
        let cellules = [
            structure(&mut document, "TH", rangees[0], vec![5.into()].into()),
            structure(&mut document, "TH", rangees[0], vec![6.into()].into()),
            structure(&mut document, "TD", rangees[1], vec![7.into()].into()),
            structure(&mut document, "TD", rangees[1], vec![8.into()].into()),
        ];
        for entete in &cellules[..2] {
            document
                .get_dictionary_mut(*entete)
                .unwrap()
                .set("A", dictionary! { "O" => "Table", "Scope" => "Column" });
        }
        for (rangee, paire) in rangees.iter().zip(cellules.chunks(2)) {
            document.objects.insert(
                *rangee,
                Object::Dictionary(dictionary! {
                    "Type" => "StructElem", "S" => "TR", "P" => tableau, "Pg" => page,
                    "K" => vec![paire[0].into(), paire[1].into()],
                }),
            );
        }
        document.objects.insert(
            tableau,
            Object::Dictionary(dictionary! {
                "Type" => "StructElem", "S" => "Table", "P" => doc, "Pg" => page,
                "K" => vec![rangees[0].into(), rangees[1].into()],
            }),
        );
        // Le lien : son texte (MCID 9), et l'annotation, par une référence d'objet (OBJR).
        let annotation = document.new_object_id();
        let lien = structure(
            &mut document,
            "Link",
            doc,
            vec![
                9.into(),
                dictionary! { "Type" => "OBJR", "Obj" => annotation, "Pg" => page }.into(),
            ]
            .into(),
        );
        document.objects.insert(
            annotation,
            Object::Dictionary(dictionary! {
                "Type" => "Annot", "Subtype" => "Link", "StructParent" => 1, "P" => page,
                "Rect" => vec![72.into(), 535.into(), 250.into(), 555.into()],
                "Contents" => lopdf::text_string("Site de la société"),
                "A" => dictionary! { "S" => "URI", "URI" => lopdf::text_string("https://exemple.com") },
                "Border" => vec![0.into(), 0.into(), 0.into()],
            }),
        );
        // Le champ : un widget, balisé par un élément Form, décrit (TU).
        let champ = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx",
            "T" => lopdf::text_string("nom"), "TU" => lopdf::text_string("Votre nom"),
            "Rect" => vec![72.into(), 480.into(), 300.into(), 500.into()],
            "P" => page, "StructParent" => 2, "F" => 4,
        });
        let formulaire = structure(
            &mut document,
            "Form",
            doc,
            vec![dictionary! { "Type" => "OBJR", "Obj" => champ, "Pg" => page }.into()].into(),
        );
        document.objects.insert(
            doc,
            Object::Dictionary(dictionary! {
                "Type" => "StructElem", "S" => "Document", "P" => racine,
                "K" => vec![
                    titre.into(), paragraphe.into(), figure.into(), liste.into(),
                    tableau.into(), lien.into(), formulaire.into(),
                ],
            }),
        );
        let marques_page = vec![
            titre.into(),
            paragraphe.into(),
            figure.into(),
            etiquette.into(),
            corps.into(),
            cellules[0].into(),
            cellules[1].into(),
            cellules[2].into(),
            cellules[3].into(),
            lien.into(),
        ];
        let parents = document.add_object(dictionary! {
            "Nums" => vec![
                0.into(), Object::Array(marques_page),
                1.into(), lien.into(),
                2.into(), formulaire.into(),
            ],
        });
        document.objects.insert(
            racine,
            Object::Dictionary(dictionary! {
                "Type" => "StructTreeRoot", "K" => vec![doc.into()], "ParentTree" => parents,
                "ParentTreeNextKey" => 3,
            }),
        );
        document.objects.insert(
            page,
            Object::Dictionary(dictionary! {
                "Type" => "Page", "Parent" => arbre_pages, "Contents" => flux,
                "StructParents" => 0, "Tabs" => "S",
                "Annots" => vec![annotation.into(), champ.into()],
                "Resources" => dictionary! {
                    "Font" => dictionary! { "F1" => police },
                    "XObject" => dictionary! { "Im1" => image },
                },
            }),
        );
        document.objects.insert(
            arbre_pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let xmp = concat!(
            "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>",
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
            "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\">",
            "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Guide d'accueil</rdf:li></rdf:Alt></dc:title>",
            "<pdfuaid:part>1</pdfuaid:part>",
            "</rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>"
        );
        let metadonnees = document.add_object(Stream::new(
            dictionary! { "Type" => "Metadata", "Subtype" => "XML" },
            xmp.as_bytes().to_vec(),
        ));
        let catalogue = document.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => arbre_pages,
            "StructTreeRoot" => racine, "MarkInfo" => dictionary! { "Marked" => true },
            "Lang" => lopdf::text_string("fr-FR"),
            "ViewerPreferences" => dictionary! { "DisplayDocTitle" => true },
            "Metadata" => metadonnees,
            "AcroForm" => dictionary! { "Fields" => vec![champ.into()] },
        });
        document.trailer.set("Root", catalogue);
        crate::pdfa::incorporer_polices_standard(&mut document);
        Balise {
            document,
            page,
            catalogue,
            titre,
            figure,
            liste,
            element,
            tableau,
            rangees,
            cellules,
            lien: annotation,
            champ,
            contenu: flux,
            racine,
        }
    }

    fn etat(verification: &Verification, cle: &str) -> Etat {
        verification.regle(cle).unwrap().etat
    }

    /// Les règles en échec.
    fn echecs(verification: &Verification) -> Vec<&'static str> {
        verification
            .regles
            .iter()
            .filter(|regle| regle.etat == Etat::Echec)
            .map(|regle| regle.cle)
            .collect()
    }

    #[test]
    fn un_pdf_bien_balise_passe_toutes_les_regles() {
        let verification = pdf_balise().verifier();
        assert!(verification.balise);
        assert_eq!(
            echecs(&verification),
            Vec::<&str>::new(),
            "{verification:#?}"
        );
        for cle in ["ordreLecture", "contraste"] {
            assert_eq!(etat(&verification, cle), Etat::Manuel);
        }
        // Ce qu'il n'a pas : pas de formule, une seule page, pas de chiffrement, pas de vidéo.
        for cle in ["formules", "signets", "autorisation", "medias"] {
            assert_eq!(etat(&verification, cle), Etat::SansObjet, "{cle}");
        }
        for cle in [
            "balise",
            "contenuBalise",
            "annotationsBalisees",
            "ordreTabulation",
            "codage",
            "champsBalises",
            "descriptionsChamps",
            "figures",
            "lignes",
            "cellules",
            "entetes",
            "regularite",
            "elementsListe",
            "etiquettesListe",
            "niveauxTitres",
            "langue",
            "titre",
            "pagesEnImage",
            "balisesConnues",
            "metadonnees",
            "annotationsDecrites",
            "polices",
        ] {
            assert_eq!(etat(&verification, cle), Etat::Reussi, "{cle}");
        }
        // Chaque règle a sa catégorie, une seule fois.
        let cles: HashSet<&str> = verification.regles.iter().map(|regle| regle.cle).collect();
        assert_eq!(cles.len(), verification.regles.len());
        assert_eq!(verification.regles.len(), 30);
    }

    #[test]
    fn un_pdf_sans_balises_le_dit_et_ce_qui_en_depend_est_sans_objet() {
        let verification = verifier(Arc::new(pdf_herite(2, "Texte")), "simple.pdf").unwrap();
        assert!(!verification.balise);
        assert_eq!(
            echecs(&verification),
            [
                "balise",
                "langue",
                "titre",
                "metadonnees",
                "contenuBalise",
                "polices"
            ]
        );
        assert_eq!(
            verification.regle("polices").unwrap().exemples,
            ["Helvetica"]
        );
        assert_eq!(verification.regle("metadonnees").unwrap().exemples, ["XMP"]);
        let contenu = verification.regle("contenuBalise").unwrap();
        assert_eq!(contenu.pages, [1, 2]);
        let titre = verification.regle("titre").unwrap();
        assert_eq!(titre.exemples, ["sans titre", "DisplayDocTitle"]);
        for cle in [
            "figures",
            "lignes",
            "elementsListe",
            "niveauxTitres",
            "balisesConnues",
        ] {
            assert_eq!(etat(&verification, cle), Etat::SansObjet, "{cle}");
        }
        // Un scan : la page n'est qu'une image.
        let verification = verifier(Arc::new(scan("Bulletin")), "scan.pdf").unwrap();
        assert_eq!(verification.regle("pagesEnImage").unwrap().pages, [1]);
        // Plus de 20 pages sans signets.
        let long = verifier(Arc::new(pdf_herite(21, "Page")), "long.pdf").unwrap();
        assert_eq!(etat(&long, "signets"), Etat::Echec);
        let court = verifier(Arc::new(pdf_herite(20, "Page")), "court.pdf").unwrap();
        assert_eq!(etat(&court, "signets"), Etat::SansObjet);
    }

    #[test]
    fn trouve_le_contenu_hors_balises_et_les_balises_orphelines() {
        let mut balise = pdf_balise();
        let contenu = balise.contenu;
        let flux = balise
            .document
            .get_object_mut(contenu)
            .unwrap()
            .as_stream_mut()
            .unwrap();
        let mut texte = flux.content.clone();
        // Du texte hors de toute balise, et un contenu balisé que l'arbre ne désigne pas.
        texte.extend_from_slice(b"BT /F1 12 Tf 72 400 Td (Sans balise) Tj ET\n");
        texte.extend_from_slice(
            b"/P <</MCID 42>> BDC BT /F1 12 Tf 72 380 Td (Orpheline) Tj ET EMC\n",
        );
        flux.set_content(texte);
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["contenuBalise"]);
        assert_eq!(verification.regle("contenuBalise").unwrap().pages, [1]);
    }

    #[test]
    fn exige_les_textes_de_remplacement_a_leur_place() {
        // Une image sans description.
        let mut balise = pdf_balise();
        let figure = balise.figure;
        balise.dictionnaire(figure).remove(b"Alt");
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["figures"]);
        assert_eq!(verification.regle("figures").unwrap().pages, [1]);
        // Une description sur la liste et une autre sur l'un de ses éléments : la seconde ne serait
        // jamais lue ; une description sur un élément vide : elle ne décrit rien.
        let mut balise = pdf_balise();
        let (liste, element) = (balise.liste, balise.element);
        balise
            .dictionnaire(liste)
            .set("Alt", lopdf::text_string("La liste"));
        balise
            .dictionnaire(element)
            .set("Alt", lopdf::text_string("Un élément"));
        let vide = balise.document.add_object(dictionary! {
            "Type" => "StructElem", "S" => "Span", "P" => balise.racine,
            "Alt" => lopdf::text_string("Rien"),
        });
        let titre = balise.titre;
        balise.enfants(titre).push(vide.into());
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["altImbriques", "altSansContenu"]);
    }

    #[test]
    fn verifie_les_tableaux_les_listes_et_les_titres() {
        // Une cellule hors de sa rangée, une rangée hors du tableau, une rangée plus courte.
        let mut balise = pdf_balise();
        let (tableau, rangees, cellules) = (balise.tableau, balise.rangees, balise.cellules);
        balise.enfants(rangees[1]).pop();
        balise.enfants(tableau).push(cellules[3].into());
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["cellules", "regularite"]);
        assert_eq!(verification.regle("regularite").unwrap().exemples, ["2, 1"]);
        // Une cellule qui s'étend sur deux colonnes rend la rangée régulière.
        let mut balise = pdf_balise();
        let (rangees, cellules) = (balise.rangees, balise.cellules);
        balise.enfants(rangees[1]).pop();
        balise.dictionnaire(cellules[3]).set("S", "Span");
        balise.enfants(cellules[2]).push(cellules[3].into());
        balise
            .dictionnaire(cellules[2])
            .set("A", dictionary! { "O" => "Table", "ColSpan" => 2 });
        assert_eq!(echecs(&balise.verifier()), Vec::<&str>::new());
        // Sans en-têtes ; sauf si les cellules les désignent (Headers).
        let mut balise = pdf_balise();
        let cellules = balise.cellules;
        for cellule in &cellules[..2] {
            balise.dictionnaire(*cellule).set("S", "TD");
        }
        assert_eq!(echecs(&balise.verifier()), ["entetes"]);
        // Un en-tête sans portée (Scope), le tableau sans Headers.
        let mut sans_portee = pdf_balise();
        sans_portee.dictionnaire(cellules[1]).remove(b"A");
        let verification = sans_portee.verifier();
        assert_eq!(echecs(&verification), ["entetes"]);
        assert_eq!(verification.regle("entetes").unwrap().exemples, ["Scope"]);
        balise.dictionnaire(cellules[2]).set(
            "A",
            dictionary! { "O" => "Table", "Headers" => vec![lopdf::text_string("h1")] },
        );
        assert_eq!(echecs(&balise.verifier()), Vec::<&str>::new());
        // Un élément de liste hors de sa liste, son étiquette hors de l'élément.
        let mut balise = pdf_balise();
        let (liste, element) = (balise.liste, balise.element);
        balise.dictionnaire(liste).set("S", "Div");
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["elementsListe"]);
        assert_eq!(
            verification.regle("elementsListe").unwrap().exemples,
            ["LI dans Div"]
        );
        balise.dictionnaire(element).set("S", "P");
        assert_eq!(echecs(&balise.verifier()), ["etiquettesListe"]);
        // Le premier titre n'est pas H1 ; puis un niveau sauté (H1 puis H3).
        let mut balise = pdf_balise();
        let titre = balise.titre;
        balise.dictionnaire(titre).set("S", "H2");
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["niveauxTitres"]);
        assert_eq!(
            verification.regle("niveauxTitres").unwrap().exemples,
            ["premier titre : H2"]
        );
        let mut balise = pdf_balise();
        let (figure, page) = (balise.figure, balise.page);
        let sous_titre = balise.document.add_object(dictionary! {
            "Type" => "StructElem", "S" => "H3", "P" => figure, "Pg" => page, "K" => vec![],
        });
        balise.dictionnaire(figure).set("S", "Div");
        balise.dictionnaire(figure).remove(b"Alt");
        balise.enfants(figure).insert(0, sous_titre.into());
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["niveauxTitres"]);
        assert_eq!(
            verification.regle("niveauxTitres").unwrap().exemples,
            ["H1 puis H3"]
        );
    }

    #[test]
    fn suit_la_table_des_roles_et_signale_les_balises_inconnues() {
        let mut balise = pdf_balise();
        let (titre, racine) = (balise.titre, balise.racine);
        balise.dictionnaire(titre).set("S", "Titre1");
        let verification = balise.verifier();
        // « Titre1 » n'est ni standard, ni ramené à un type standard ; il ne compte pas comme H1.
        assert_eq!(echecs(&verification), ["balisesConnues"]);
        assert_eq!(
            verification.regle("balisesConnues").unwrap().exemples,
            ["Titre1"]
        );
        balise
            .dictionnaire(racine)
            .set("RoleMap", dictionary! { "Titre1" => "H1" });
        assert_eq!(echecs(&balise.verifier()), Vec::<&str>::new());
    }

    #[test]
    fn verifie_les_annotations_les_champs_et_l_ordre_de_tabulation() {
        let mut balise = pdf_balise();
        let (lien, champ, page) = (balise.lien, balise.champ, balise.page);
        balise.dictionnaire(lien).remove(b"StructParent");
        balise.dictionnaire(champ).remove(b"TU");
        balise.dictionnaire(champ).remove(b"StructParent");
        balise.dictionnaire(page).remove(b"Tabs");
        let verification = balise.verifier();
        assert_eq!(
            echecs(&verification),
            [
                "annotationsBalisees",
                "ordreTabulation",
                "champsBalises",
                "descriptionsChamps"
            ]
        );
        assert_eq!(
            verification.regle("annotationsBalisees").unwrap().exemples,
            ["Link"]
        );
        assert_eq!(
            verification.regle("descriptionsChamps").unwrap().exemples,
            ["nom"]
        );
        // Un lien sans description (Contents) : son texte ne suffit pas, la norme la demande ; une
        // note sans texte, décrite par sa balise (Alt), l'est.
        let mut decrire = pdf_balise();
        let (lien, page, titre) = (decrire.lien, decrire.page, decrire.titre);
        decrire.dictionnaire(lien).remove(b"Contents");
        let note = decrire.document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text", "StructParent" => 3, "P" => page,
            "Rect" => vec![500.into(), 780.into(), 520.into(), 800.into()],
        });
        let element_note = decrire.document.add_object(dictionary! {
            "Type" => "StructElem", "S" => "Annot", "P" => titre, "Pg" => page,
            "Alt" => lopdf::text_string("Note : à relire"),
            "K" => vec![dictionary! { "Type" => "OBJR", "Obj" => note, "Pg" => page }.into()],
        });
        decrire.enfants(titre).push(element_note.into());
        balise
            .dictionnaire(page)
            .get_mut(b"Annots")
            .unwrap()
            .as_array_mut()
            .unwrap()
            .push(note.into());
        let parents = balise
            .dictionnaire(decrire.racine)
            .get(b"ParentTree")
            .unwrap()
            .as_reference()
            .unwrap();
        balise
            .dictionnaire(parents)
            .get_mut(b"Nums")
            .unwrap()
            .as_array_mut()
            .unwrap()
            .extend([3.into(), element_note.into()]);
        let verification = decrire.verifier();
        assert_eq!(echecs(&verification), ["annotationsDecrites"]);
        assert_eq!(
            verification.regle("annotationsDecrites").unwrap().exemples,
            ["Link"]
        );
        // Un champ caché ne compte pas.
        balise.dictionnaire(champ).set("F", 2);
        assert_eq!(
            echecs(&balise.verifier()),
            ["annotationsBalisees", "ordreTabulation"]
        );
    }

    #[test]
    fn verifie_la_langue_le_titre_le_codage_et_la_permission() {
        // Sans métadonnées XMP : ni titre, ni métadonnées ; le titre des propriétés (Info) suffit
        // au titre, pas aux métadonnées.
        let mut balise = pdf_balise();
        let catalogue = balise.catalogue;
        balise.dictionnaire(catalogue).remove(b"Metadata");
        assert_eq!(echecs(&balise.verifier()), ["titre", "metadonnees"]);
        let info = balise
            .document
            .add_object(dictionary! { "Title" => lopdf::text_string("Guide d'accueil") });
        balise.document.trailer.set("Info", info);
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["metadonnees"]);
        assert_eq!(verification.regle("metadonnees").unwrap().exemples, ["XMP"]);

        let mut balise = pdf_balise();
        let catalogue = balise.catalogue;
        balise
            .dictionnaire(catalogue)
            .set("Lang", lopdf::text_string("français"));
        balise.dictionnaire(catalogue).remove(b"ViewerPreferences");
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["langue", "titre"]);
        assert_eq!(verification.regle("langue").unwrap().exemples, ["français"]);
        assert_eq!(
            verification.regle("titre").unwrap().exemples,
            ["DisplayDocTitle"]
        );
        // Une police Type0 sans table ToUnicode.
        let mut balise = pdf_balise();
        let page = balise.page;
        let police = balise.document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "PoliceSansTable",
            "Encoding" => "Identity-H",
            "DescendantFonts" => vec![dictionary! {
                "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "PoliceSansTable",
                "CIDSystemInfo" => dictionary! {
                    "Registry" => lopdf::text_string("Adobe"),
                    "Ordering" => lopdf::text_string("Identity"), "Supplement" => 0,
                },
            }.into()],
        });
        balise
            .dictionnaire(page)
            .get_mut(b"Resources")
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .get_mut(b"Font")
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .set("F2", police);
        let verification = balise.verifier();
        assert_eq!(echecs(&verification), ["codage"]);
        assert_eq!(
            verification.regle("codage").unwrap().exemples,
            ["PoliceSansTable"]
        );
        // Chiffré, il s'ouvre sans mot de passe : sans la permission des lecteurs d'écran, ils
        // ne peuvent pas lire son texte.
        let permis = chiffre_sans_mot_de_passe(Permissions::COPYABLE_FOR_ACCESSIBILITY);
        let verification = verifier(Arc::new(permis), "restreint.pdf").unwrap();
        assert_eq!(etat(&verification, "autorisation"), Etat::Reussi);
        let interdit = chiffre_sans_mot_de_passe(Permissions::PRINTABLE);
        let verification = verifier(Arc::new(interdit), "restreint.pdf").unwrap();
        assert_eq!(echecs(&verification), ["autorisation"]);
    }

    /// Le PDF balisé d'essai chiffré (AES-256), sans mot de passe d'ouverture, avec ces droits.
    fn chiffre_sans_mot_de_passe(droits: Permissions) -> Vec<u8> {
        use std::collections::BTreeMap;

        use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
        use lopdf::{EncryptionState, EncryptionVersion};
        let mut document = pdf_balise().document;
        let filtre: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let cle = [7u8; 32];
        let version = EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: BTreeMap::from([(b"StdCF".to_vec(), filtre)]),
            file_encryption_key: &cle,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: "proprietaire",
            user_password: "",
            permissions: droits,
        };
        document
            .encrypt(&EncryptionState::try_from(version).unwrap())
            .unwrap();
        let mut octets = Vec::new();
        document.save_to(&mut octets).unwrap();
        octets
    }

    /// Le PDF balisé d'essai, écrit pour le valider ailleurs (veraPDF, profil PDF/UA-1) :
    /// `AUTOMAT_PDF_BALISE=<fichier> cargo test --lib accessibilite::tests::ecrire_le_pdf_balise -- --ignored`.
    #[test]
    #[ignore]
    fn ecrire_le_pdf_balise() {
        let chemin = std::env::var("AUTOMAT_PDF_BALISE").expect("AUTOMAT_PDF_BALISE");
        std::fs::write(chemin, pdf_balise().octets()).unwrap();
    }

    /// Ce que la vérification trouve dans chaque PDF d'un dossier (ignoré d'office) :
    /// `AUTOMAT_ACCESSIBILITE_CORPUS=<dossier> cargo test --lib accessibilite::tests::corpus -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn corpus() {
        let dossier =
            std::env::var("AUTOMAT_ACCESSIBILITE_CORPUS").expect("AUTOMAT_ACCESSIBILITE_CORPUS");
        let mut fichiers: Vec<_> = std::fs::read_dir(dossier)
            .unwrap()
            .filter_map(|entree| entree.ok().map(|entree| entree.path()))
            .filter(|chemin| {
                chemin
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
            })
            .collect();
        fichiers.sort();
        for chemin in fichiers {
            let nom = chemin.file_name().unwrap().to_string_lossy().into_owned();
            match verifier(Arc::new(std::fs::read(&chemin).unwrap()), &nom) {
                Ok(verification) => {
                    let echecs: Vec<String> = verification
                        .regles
                        .iter()
                        .filter(|regle| regle.etat == Etat::Echec)
                        .map(|regle| {
                            format!("{} {:?} {:?}", regle.cle, regle.pages, regle.exemples)
                        })
                        .collect();
                    println!(
                        "{nom} : balisé {}, {} échec(s)",
                        verification.balise,
                        echecs.len()
                    );
                    for echec in echecs {
                        println!("    {echec}");
                    }
                }
                Err(erreur) => println!("{nom} : {}", erreur.message),
            }
        }
    }

    #[test]
    fn les_resultats_sont_les_memes_pour_un_flux_d_objets() {
        // Le même PDF, écrit avec ses objets rangés dans des flux d'objets (PDF 1.5) : les mêmes
        // résultats.
        let mut balise = pdf_balise();
        let attendue = balise.verifier();
        let mut octets = Vec::new();
        balise.document.save_modern(&mut octets).unwrap();
        let relue = verifier(Arc::new(octets), "moderne.pdf").unwrap();
        assert_eq!(relue, attendue);
    }
}
