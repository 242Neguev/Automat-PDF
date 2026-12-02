import { describe, expect, it } from "vitest";
import type { ExamenPdfa, LotChaine, OutilChaine } from "../coeur";
import { textes } from "../textes";
import {
  avecChaine,
  avecOutil,
  batesRepris,
  CHAINE_DE_DEPART,
  compteRendu,
  dansLesPdf,
  dejaEnregistree,
  empechement,
  enOrdre,
  etapesDe,
  lireChainesEnregistrees,
  MODELES,
  nomTraite,
  ORDRE,
  partFaite,
  sansChaine,
  type Chaine,
} from "./chaines";
import { REGLAGES } from "./compression";
import { formaterTaille } from "./tailles";

const t = textes.chaines;

/** Une chaîne de ces outils, choisis dans cet ordre, aux réglages de départ. */
const avec = (...outils: OutilChaine[]) => outils.reduce((chaine, outil) => avecOutil(chaine, outil, true), CHAINE_DE_DEPART);

const examen = (pagesEnImage: number[]): ExamenPdfa => ({
  norme: "PDF/A-2b",
  declare: null,
  policesIncorporees: [],
  policesAbsentes: [],
  pagesEnImage,
  piecesJointes: [],
  piecesJointesGardees: false,
  actionsRetirees: 0,
  annotationsRetirees: 0,
  signe: false,
  restrictionsRetirees: false,
  couleursCmjn: false,
});

describe("enchaîner des outils", () => {
  it("range les outils dans l'ordre de la chaîne, celui du cœur, quel que soit l'ordre du choix", () => {
    expect(ORDRE).toEqual(["ocr", "marques", "informationsCachees", "compresser", "pdfa", "horodater", "motDePasse"]);
    const chaine = avec("motDePasse", "compresser", "ocr");
    expect(chaine.outils).toEqual(["ocr", "compresser", "motDePasse"]);
    expect(avecOutil(chaine, "compresser", false).outils).toEqual(["ocr", "motDePasse"]);
    expect(enOrdre(["pdfa", "inconnu", "ocr", "pdfa"])).toEqual(["ocr", "pdfa"]);
  });

  it("n'ajoute pas un mot de passe à un PDF/A ni à un horodatage, ni l'inverse", () => {
    const pdfa = avec("pdfa");
    expect(empechement(pdfa.outils, "motDePasse")).toBe("pdfa");
    expect(avecOutil(pdfa, "motDePasse", true)).toBe(pdfa);
    const protege = avec("motDePasse");
    expect(empechement(protege.outils, "horodater")).toBe("horodater");
    expect(empechement(protege.outils, "pdfa")).toBe("pdfa");
    expect(empechement(protege.outils, "compresser")).toBeNull();
    expect(empechement(avec("horodater").outils, "motDePasse")).toBe("horodater");
    expect(empechement(avec("pdfa", "horodater").outils, "ocr")).toBeNull();
  });

  it("prépare les étapes du cœur, dans l'ordre, avec les réglages de chaque outil", () => {
    const preparees = etapesDe(avec("motDePasse", "compresser", "marques", "ocr", "informationsCachees"), "Secret 2026", "02/12/2026");
    if (!("etapes" in preparees)) throw new Error(preparees.raison);
    expect(preparees.etapes.map((etape) => etape.outil)).toEqual(["ocr", "marques", "informationsCachees", "compresser", "motDePasse"]);
    // D'office, « Page 3 sur 12 » en bas au centre, sans numéros Bates, sur toutes les pages.
    expect(preparees.etapes[1]).toEqual({
      outil: "marques",
      options: {
        enTete: { zones: [{ position: "bas-centre", texte: "Page {{Page}} sur {{Total}}" }], taille: 10, premier: 1, margeMm: 10, date: "02/12/2026", bates: null },
        tampon: null,
        pages: [],
      },
      regle: { sorte: "toutes" },
    });
    expect(preparees.etapes[2]).toEqual({ outil: "informationsCachees", choix: CHAINE_DE_DEPART.informations });
    expect(preparees.etapes[3]).toEqual({ outil: "compresser", reglages: REGLAGES.moyenne });
    expect(preparees.etapes[4]).toEqual({ outil: "motDePasse", options: { motDePasse: "Secret 2026", proprietaire: "", impression: true, copie: false, modification: false } });
  });

  it("dit ce qui manque pour lancer la chaîne", () => {
    expect(etapesDe(CHAINE_DE_DEPART, "", "")).toEqual({ raison: "outils" });
    expect(etapesDe(avec("motDePasse"), "", "")).toEqual({ raison: "motDePasse" });
    const marques = avec("marques");
    expect(etapesDe({ ...marques, marques: { ...marques.marques, avecEnTete: false } }, "", "")).toEqual({ raison: "marques" });
    expect(etapesDe({ ...marques, marques: { ...marques.marques, zones: { ...marques.marques.zones, "bas-centre": " " } } }, "", "")).toEqual({ raison: "marques" });
    expect(etapesDe({ ...marques, marques: { ...marques.marques, avecTampon: true, enImage: true } }, "", "")).toEqual({ raison: "image" });
    const plages = etapesDe({ ...marques, marques: { ...marques.marques, pages: "certaines", plages: "5-2" } }, "", "");
    expect(plages).toMatchObject({ raison: "pages", message: expect.stringContaining("5-2") });
    const informations = avec("informationsCachees");
    const rien = Object.fromEntries(Object.keys(informations.informations).map((cle) => [cle, false])) as Chaine["informations"];
    expect(etapesDe({ ...informations, informations: rien }, "", "")).toEqual({ raison: "informations" });
    for (const raison of ["outils", "motDePasse", "marques", "image", "pages", "informations"] as const) expect(t.raisons[raison]).toBeTruthy();
  });

  it("propose des chaînes prêtes à l'emploi, que le cœur accepte", () => {
    for (const { cle, chaine } of MODELES) {
      expect(etapesDe(chaine, "Secret", "02/12/2026"), cle).toHaveProperty("etapes");
      expect(enOrdre(chaine.outils), cle).toEqual(chaine.outils);
      for (const outil of chaine.outils) expect(empechement(chaine.outils, outil), cle).toBeNull();
      expect(t.modeles[cle].nom).toBeTruthy();
    }
    const modele = (cle: string) => MODELES.find((m) => m.cle === cle)!.chaine;
    expect(etapesDe(modele("archiver"), "", "")).toMatchObject({ etapes: [{ outil: "ocr" }, { outil: "compresser" }, { outil: "pdfa" }] });
    expect(etapesDe(modele("envoyer"), "", "")).toMatchObject({ etapes: [{ outil: "informationsCachees" }, { outil: "compresser", reglages: REGLAGES.forte }] });
    // Le filigrane « COPIE », puis le mot de passe, à taper à chaque fois.
    expect(etapesDe(modele("copie"), "", "")).toEqual({ raison: "motDePasse" });
    expect(etapesDe(modele("copie"), "Secret", "")).toMatchObject({
      etapes: [{ outil: "marques", options: { enTete: null, tampon: { texte: "COPIE", style: "filigrane", image: null } } }, { outil: "informationsCachees" }, { outil: "motDePasse" }],
    });
    // Les numéros Bates des pièces, en bas à droite, puis l'horodatage.
    expect(etapesDe(modele("pieces"), "", "")).toMatchObject({
      etapes: [{ outil: "marques", options: { enTete: { zones: [{ position: "bas-droite", texte: "{{Bates}}" }], bates: { prefixe: "PIECE-", chiffres: 4 } } } }, { outil: "horodater", valider: false }],
    });
  });

  it("reprend une chaîne enregistrée, même ancienne ou abîmée", () => {
    const copies = avec("marques", "motDePasse");
    const enregistree = {
      ...copies,
      nom: "  Copies  ",
      marques: { ...copies.marques, avecTampon: true, enImage: true, tampon: { ...copies.marques.tampon, image: "C:\\Cachets\\cachet.png", angle: 8 } },
    };
    const ancienne = { nom: "Ancienne", outils: ["compresser", "inconnu", "ocr"], niveau: "extreme", marques: { pages: "cette", tampon: { angle: "penché" } } };
    const lues = lireChainesEnregistrees(JSON.stringify([enregistree, { nom: " " }, "abîmé", ancienne]));
    expect(lues.map((lue) => lue.nom)).toEqual(["Copies", "Ancienne"]);
    expect(lues[0].outils).toEqual(["marques", "motDePasse"]);
    expect(lues[0].marques.tampon).toMatchObject({ image: "C:\\Cachets\\cachet.png", angle: 8 });
    expect(lues[0].droits).toEqual(CHAINE_DE_DEPART.droits);
    expect(lues[1].outils).toEqual(["ocr", "compresser"]);
    expect(lues[1].niveau).toBe("moyenne");
    expect(lues[1].compression).toEqual(REGLAGES.moyenne);
    expect(lues[1].marques.pages).toBe("toutes");
    expect(lues[1].marques.tampon).toMatchObject({ image: null, angle: null, texte: "COPIE" });
    expect(lireChainesEnregistrees("")).toEqual([]);
    expect(lireChainesEnregistrees("{pas du json")).toEqual([]);
    expect(lireChainesEnregistrees("{}")).toEqual([]);
  });

  it("enregistre une chaîne, remplace celle du même nom, en supprime une ; jamais de mot de passe", () => {
    const archives = { ...avec("ocr"), nom: "Archives" };
    const deux = avecChaine([archives], { ...avec("compresser"), nom: "E-mail" });
    expect(deux.map((chaine) => chaine.nom)).toEqual(["Archives", "E-mail"]);
    const remplacee = avecChaine(deux, { ...avec("pdfa"), nom: "archives" });
    expect(remplacee.map((chaine) => [chaine.nom, chaine.outils])).toEqual([
      ["archives", ["pdfa"]],
      ["E-mail", ["compresser"]],
    ]);
    expect(dejaEnregistree(remplacee, " ARCHIVES ")).toBe(true);
    expect(dejaEnregistree(remplacee, "Copies")).toBe(false);
    expect(sansChaine(remplacee, "Archives").map((chaine) => chaine.nom)).toEqual(["E-mail"]);
    // Le mot de passe n'est pas une donnée de la chaîne : il ne peut pas être écrit avec elle.
    expect(JSON.stringify(avecChaine([], { ...avec("motDePasse"), nom: "Protégée" }))).not.toMatch(/motDePasse"\s*:/);
  });

  it("reprend les numéros Bates à la suite du dernier PDF numéroté de la même façon", () => {
    const bates = { prefixe: "PIECE-", chiffres: 4, suffixe: "", premier: 1 };
    const suite = { prefixe: "PIECE-", chiffres: 4, suffixe: "", suivant: 48, fichier: "Pièce 12.pdf", dernier: "PIECE-0047" };
    expect(batesRepris(bates, suite).premier).toBe(48);
    expect(batesRepris(bates, { ...suite, prefixe: "DOSSIER-" }).premier).toBe(1);
    expect(batesRepris(bates, null)).toBe(bates);
  });

  it("dit ce que la chaîne a fait, et ce qui demande d'y regarder", () => {
    const lot: LotChaine = {
      crees: ["Un.pdf", "Deux.pdf", "Trois.pdf"],
      echecs: [],
      bates: null,
      rapports: [
        {
          rang: 0,
          avant: 2_000_000,
          apres: 500_000,
          faits: [{ outil: "ocr", pagesLues: 3, pagesReconnues: 2, mots: 1200 }, { outil: "informationsCachees", calquesRestants: [1] }, { outil: "pdfa", ...examen([2, 3]) }, { outil: "horodater" }],
        },
        {
          rang: 1,
          avant: 1_000_000,
          apres: 500_000,
          faits: [{ outil: "ocr", pagesLues: 0, pagesReconnues: 0, mots: 0 }, { outil: "informationsCachees", calquesRestants: [] }, { outil: "pdfa", ...examen([]) }, { outil: "horodater" }],
        },
        {
          rang: 2,
          avant: 1_000_000,
          apres: 1_000_000,
          faits: [{ outil: "ocr", pagesLues: 1, pagesReconnues: 1, mots: 300 }, { outil: "informationsCachees", calquesRestants: [] }, { outil: "pdfa", ...examen([]) }, { outil: "horodater" }],
        },
      ],
    };
    const noms = ["Un.pdf", "Deux.pdf", "Trois.pdf"];
    expect(compteRendu(lot, noms)).toEqual({
      details: [
        t.compteRendu.texte(3, 1500),
        t.compteRendu.dejaTexte(1),
        t.compteRendu.sansTexte(1, "dans « Un.pdf »"),
        t.compteRendu.calques("dans « Un.pdf »"),
        t.compteRendu.pdfa("PDF/A-2b"),
        t.compteRendu.pagesEnImage(2, "dans « Un.pdf »"),
        t.compteRendu.horodates(3),
        t.compteRendu.taille(formaterTaille(4_000_000), formaterTaille(2_000_000), 50),
      ],
      attention: true,
    });
    expect(t.compteRendu.texte(3, 1500)).toMatch(/^Texte reconnu sur 3 pages \(1.500 mots\)\.$/);
    // Un PDF protégé, plus lourd qu'avant : rien à regarder de près.
    const protege: LotChaine = { crees: ["Un.pdf"], echecs: [], bates: null, rapports: [{ rang: 0, avant: 1000, apres: 1200, faits: [{ outil: "motDePasse" }] }] };
    expect(compteRendu(protege, ["Un.pdf"])).toEqual({ details: [t.compteRendu.proteges(1), t.compteRendu.taille(formaterTaille(1000), formaterTaille(1200), -20)], attention: false });
    expect(t.compteRendu.taille("1 Ko", "1,2 Ko", -20)).toBe("Taille : 1 Ko → 1,2 Ko.");
    expect(compteRendu({ crees: [], echecs: [{ rang: 0, message: "illisible" }], bates: null, rapports: [] }, ["Un.pdf"])).toEqual({ details: [], attention: false });
    expect(t.compteRendu.pagesEnImage(1, "dans « Facture fournisseur.pdf »")).toBe("Une page enregistrée en image dans « Facture fournisseur.pdf » : une police n'a pas pu être incorporée.");
  });

  it("nomme les PDF où regarder, sans en faire une liste trop longue", () => {
    expect(dansLesPdf(["A.pdf"])).toBe("dans « A.pdf »");
    expect(dansLesPdf(["A.pdf", "B.pdf"])).toBe("dans « A.pdf » et « B.pdf »");
    expect(dansLesPdf(["A.pdf", "B.pdf", "C.pdf"])).toBe("dans « A.pdf », « B.pdf » et 1 autre");
    expect(dansLesPdf(["A.pdf", "B.pdf", "C.pdf", "D.pdf"])).toBe("dans « A.pdf », « B.pdf » et 2 autres");
  });

  it("compte l'avancement : les PDF faits, puis les étapes et les pages du PDF en cours", () => {
    expect(partFaite({ fait: 0, total: 2, etape: 0, page: 0, pages: 0 }, 4)).toBe(0);
    expect(partFaite({ fait: 1, total: 2, etape: 2, page: 0, pages: 0 }, 4)).toBe(0.75);
    expect(partFaite({ fait: 0, total: 1, etape: 0, page: 5, pages: 10 }, 2)).toBe(0.25);
    expect(partFaite({ fait: 2, total: 2, etape: 0, page: 0, pages: 0 }, 4)).toBe(1);
  });

  it("nomme les PDF écrits", () => {
    expect(nomTraite("Contrat.PDF", " - traité")).toBe("Contrat - traité.pdf");
    expect(nomTraite("Scan", " - archivé")).toBe("Scan - archivé.pdf");
  });
});
