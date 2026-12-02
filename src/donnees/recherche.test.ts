import { describe, expect, it } from "vitest";
import { textes } from "../textes";
import { chercher, mots } from "./recherche";

type Outil = keyof typeof textes.outils;
const OUTILS = Object.keys(textes.outils) as Outil[];
const texte = (cle: Outil) => {
  const { titre, description, motsCles } = textes.outils[cle];
  return `${titre} · ${description} · ${motsCles}`;
};
const trouver = (recherche: string) => chercher(recherche, OUTILS, texte);

describe("recherche d'une tâche", () => {
  it("découpe en mots sans accents ni majuscules", () => {
    expect(mots("Réduire la TAILLE d'un PDF")).toEqual(["reduire", "la", "taille", "d", "un", "pdf"]);
  });

  it("ne cherche rien sans mot utile", () => {
    expect(trouver("")).toBeNull();
    expect(trouver("  je veux  ")).toBeNull();
  });

  it("trouve l'outil avec les mots de tous les jours", () => {
    // Signer : la signature dessinée d'abord, puis celle d'un certificat.
    expect(trouver("signer")).toEqual(["signature", "certificat"]);
    expect(trouver("alléger")).toEqual(["compresser"]);
    expect(trouver("réduire la taille")).toEqual(["compresser"]);
    // L'optimiseur détaillé (1.5.0).
    expect(trouver("pourquoi mon pdf est si lourd")).toEqual(["compresser"]);
    expect(trouver("optimiseur pdf")).toEqual(["compresser"]);
    expect(trouver("ce qui pèse")).toEqual(["compresser"]);
    expect(trouver("résolution des images")).toEqual(["compresser"]);
    expect(trouver("mot de passe")).toEqual(["motDePasse"]);
    expect(trouver("bulletins de paie")).toEqual(["parPersonne"]);
    expect(trouver("réunir")).toContain("fusionner");
    expect(trouver("numéroter les pages")).toEqual(["marques"]);
    expect(trouver("cacher un nom")).toEqual(["caviarder"]);
    expect(trouver("auteur du pdf")).toEqual(["informationsCachees"]);
    expect(trouver("métadonnées")).toEqual(["informationsCachees"]);
    expect(trouver("supprimer l'auteur du pdf")).toEqual(["informationsCachees"]);
    expect(trouver("excel")).toEqual(["officeEnPdf", "pdfEnExcel"]);
    expect(trouver("recto verso")).toEqual(["intercaler"]);
    expect(trouver("ajouter une page blanche")).toEqual(["organiser"]);
    expect(trouver("insérer une page vierge")).toEqual(["organiser"]);
    expect(trouver("remplacer une page")).toEqual(["organiser"]);
    // Les verbes de tous les jours ne font pas passer « Organiser » devant l'outil de la chose cherchée.
    expect(trouver("ajouter une signature")?.[0]).toBe("signature");
    expect(trouver("insérer une signature")).toEqual(["signature"]);
    expect(trouver("ajouter un tampon")?.[0]).toBe("marques");
    expect(trouver("pied de page")).toEqual(["marques"]);
    expect(trouver("en-tête")).toEqual(["marques"]);
    expect(trouver("numérotation bates")).toEqual(["marques"]);
    expect(trouver("filigrane logo")).toEqual(["marques"]);
  });

  it("mène au PDF/A, écrit de toutes les façons", () => {
    expect(mots("Enregistrer en PDF/A-2b")).toEqual(["enregistrer", "en", "pdfa", "2b"]);
    expect(mots("un pdf/avec")).toEqual(["un", "pdf", "avec"]);
    for (const recherche of ["pdf/a", "PDF-A", "pdfa", "archiver", "archivage d'une facture", "conserver un contrat"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("pdfa");
    }
    // Les autres conversions ne le trouvent pas.
    for (const [recherche, outil] of [
      ["pdf en word", "pdfEnWord"],
      ["pdf en texte", "pdfEnTexte"],
    ]) {
      expect(trouver(recherche)).toContain(outil);
      expect(trouver(recherche)).not.toContain("pdfa");
    }
  });

  it("mène à la comparaison de deux versions", () => {
    for (const recherche of ["comparer deux pdf", "comparer deux contrats", "différences entre deux versions", "qu'est-ce qui a changé", "voir les différences", "voir les changements d'un devis"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("comparer");
    }
    // Elle ne prend la place d'aucun autre outil.
    expect(trouver("anciennes versions")?.[0]).toBe("informationsCachees");
    expect(trouver("deux par feuille")).toEqual(["miseEnPage"]);
    expect(trouver("conserver un contrat")).toEqual(["pdfa"]);
    expect(trouver("voir les pages")?.[0]).toBe("extraire");
  });

  it("mène à la recherche dans tout un dossier", () => {
    for (const recherche of ["rechercher dans un dossier", "trouver un mot dans mes pdf", "chercher dans plusieurs pdf", "retrouver une référence", "rechercher un nom dans des pdf"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("rechercher");
    }
    // Masquer un nom reste l'affaire de « Masquer des passages » ; le texte d'un PDF, celle de « PDF en texte ».
    expect(trouver("masquer un nom")?.[0]).toBe("caviarder");
    expect(trouver("pdf en texte")).toContain("pdfEnTexte");
    expect(trouver("pdf en texte")).not.toContain("rechercher");
    expect(trouver("cacher un nom")).toEqual(["caviarder"]);
  });

  it("distingue PDF en Excel d'Office en PDF par l'ordre des mots", () => {
    for (const recherche of ["pdf en excel", "convertir un pdf en excel", "pdf vers xlsx", "relevé bancaire en tableur", "extraire un tableau", "pdf vers excel"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("pdfEnExcel");
    }
    for (const recherche of ["excel en pdf", "word en pdf", "convertir un classeur excel en pdf"]) {
      expect(trouver(recherche), recherche).toEqual(["officeEnPdf"]);
    }
    expect(trouver("pdf en word")).toEqual(["pdfEnWord"]);
  });

  it("mène à Page web en PDF", () => {
    for (const recherche of ["page web en pdf", "enregistrer un site en pdf", "html en pdf", "url en pdf", "sauvegarder une page internet", "garder une facture en ligne"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("pageWebEnPdf");
    }
    // Les conversions de fichiers restent à leur outil.
    expect(trouver("word en pdf")).toEqual(["officeEnPdf"]);
    expect(trouver("pdf en word")).toEqual(["pdfEnWord"]);
  });

  it("distingue PDF en PowerPoint de PowerPoint en PDF", () => {
    for (const recherche of ["pdf en powerpoint", "convertir un pdf en pptx", "pdf vers powerpoint", "transformer un pdf en diaporama", "pdf en présentation modifiable", "modifier les diapositives d'un pdf"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("pdfEnPowerpoint");
    }
    for (const recherche of ["powerpoint en pdf", "convertir une présentation powerpoint en pdf", "pptx en pdf"]) {
      expect(trouver(recherche), recherche).toEqual(["officeEnPdf"]);
    }
  });

  it("mène à la création d'un formulaire", () => {
    for (const recherche of ["créer un formulaire", "formulaire à remplir", "ajouter des champs", "case à cocher", "liste déroulante", "rendre un pdf remplissable"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("formulaire");
    }
    // Les signatures restent l'affaire de « Signature ou cachet ».
    expect(trouver("insérer une signature")).toEqual(["signature"]);
  });

  it("mène à l'horodatage d'un PDF", () => {
    for (const recherche of ["horodater un pdf", "horodater", "prouver la date d'un document", "date certaine", "horodatage rfc 3161"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("horodater");
    }
  });

  it("mène à la signature avec un certificat", () => {
    for (const recherche of ["signer avec un certificat", "signature numérique", "signature électronique", "certificat p12", "signer numériquement des bulletins", "certifier un pdf", "signer avec ma carte à puce", "validation à long terme", "signature ltv"]) {
      expect(trouver(recherche)?.[0], recherche).toBe("certificat");
    }
    // Une signature dessinée s'insère toujours avec « Signature ou cachet ».
    expect(trouver("insérer une signature")).toEqual(["signature"]);
  });

  it("mène à l'enchaînement de plusieurs outils (1.6.0)", () => {
    for (const recherche of ["enchaîner des outils", "chaîne d'actions", "automatiser", "plusieurs outils à la suite", "macro", "tout faire d'un coup", "traitement en série"])
      expect(trouver(recherche), recherche).toEqual(["enchainer"]);
    // Chaque outil reste trouvé par ses mots.
    expect(trouver("archiver")?.[0]).toBe("pdfa");
    expect(trouver("numéroter les pages")).toEqual(["marques"]);
  });

  it("mène à la vérification de l'accessibilité (1.6.0)", () => {
    for (const recherche of ["accessibilité", "pdf accessible", "lecteur d'écran", "malvoyant", "aveugle", "pdf/ua", "texte de remplacement", "balisage", "vérifier l'accessibilité", "rgaa", "rendre un pdf accessible", "baliser un pdf", "décrire les images"])
      expect(trouver(recherche), recherche).toEqual(["accessibilite"]);
  });

  it("accepte un début de mot et un pluriel", () => {
    expect(trouver("sign")).toEqual(["signature", "certificat"]);
    expect(trouver("signatures")).toEqual(["signature"]);
  });

  it("ne trouve rien pour un mot inconnu", () => {
    expect(trouver("xyzzy")).toEqual([]);
  });

  it("mène aussi à ce que fait le lecteur : lire à voix haute", () => {
    // Comme sur l'accueil : les outils, puis les entrées du lecteur.
    const { voix } = textes.accueil.dansLeLecteur;
    const elements = [...OUTILS.map((cle) => ({ cle: cle as string, texte: texte(cle) })), { cle: "voix", texte: `${voix.titre} · ${voix.description} · ${voix.motsCles}` }];
    const avecLeLecteur = (recherche: string) => chercher(recherche, elements, (e) => e.texte)?.map((e) => e.cle);
    expect(avecLeLecteur("lire à voix haute")).toEqual(["voix"]);
    expect(avecLeLecteur("écouter un pdf")).toEqual(["voix"]);
    expect(avecLeLecteur("synthèse vocale")).toEqual(["voix"]);
    expect(avecLeLecteur("lecture audio")).toEqual(["voix"]);
    // Les tâches restent trouvées comme avant.
    expect(avecLeLecteur("signer")).toEqual(["signature", "certificat"]);
    expect(avecLeLecteur("reconnaître le texte")).toEqual(trouver("reconnaître le texte"));
  });

  it("mène aussi à « Modifier les signets » (1.5.0)", () => {
    const { voix, signets } = textes.accueil.dansLeLecteur;
    const entree = (cle: string, e: { titre: string; description: string; motsCles: string }) => ({ cle, texte: `${e.titre} · ${e.description} · ${e.motsCles}` });
    const elements = [...OUTILS.map((cle) => ({ cle: cle as string, texte: texte(cle) })), entree("voix", voix), entree("signets", signets)];
    const avecLeLecteur = (recherche: string) => chercher(recherche, elements, (e) => e.texte)?.map((e) => e.cle);
    expect(avecLeLecteur("modifier les signets")).toEqual(["signets"]);
    expect(avecLeLecteur("ajouter un signet")).toEqual(["signets"]);
    expect(avecLeLecteur("table des matières")).toEqual(["signets"]);
    expect(avecLeLecteur("sommaire du pdf")).toEqual(["signets"]);
    expect(avecLeLecteur("signets du pdf")).toEqual(["signets"]);
    // « signer » mène toujours aux signatures ; « modifier un pdf », aux mêmes tâches, et aux signets.
    expect(avecLeLecteur("signer")).toEqual(["signature", "certificat"]);
    expect(avecLeLecteur("modifier un pdf")).toEqual([...(trouver("modifier un pdf") ?? []), "signets"]);
  });

  it("mène aussi à « Ajouter un lien » (1.5.0)", () => {
    // Toutes les entrées du lecteur, comme sur l'accueil.
    const entrees = Object.entries(textes.accueil.dansLeLecteur).map(([cle, e]) => ({ cle, texte: `${e.titre} · ${e.description} · ${e.motsCles}` }));
    const elements = [...OUTILS.map((cle) => ({ cle: cle as string, texte: texte(cle) })), ...entrees];
    const avecLeLecteur = (recherche: string) => chercher(recherche, elements, (e) => e.texte)?.map((e) => e.cle);
    for (const recherche of ["ajouter un lien", "lien hypertexte", "hyperlien", "lien vers un site", "lien vers une adresse e-mail", "modifier un lien"])
      expect(avecLeLecteur(recherche), recherche).toEqual(["liens"]);
    // Les signets et la voix restent trouvés ; une table des matières : des signets, ou des liens.
    expect(avecLeLecteur("table des matières")).toEqual(["signets", "liens"]);
    expect(avecLeLecteur("modifier les signets")).toEqual(["signets"]);
    expect(avecLeLecteur("lire à voix haute")).toEqual(["voix"]);
    expect(avecLeLecteur("signer")).toEqual(["signature", "certificat"]);
  });
});
