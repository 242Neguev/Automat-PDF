import { describe, expect, it } from "vitest";
import { cadresDuPassage, cleRib, ibanValide, passagesDuMotif, passagesDuTerme, sourceMotif, sourceTerme, termesSaisis, trouver, uniques, type MotPlace } from "./masquage";

const A4 = { largeur: 595, hauteur: 842 };

/** Les mots de lignes de texte, comme le cœur les donne : 6 points par lettre, 4 entre deux mots. */
function page(...lignes: string[]): MotPlace[] {
  return lignes.flatMap((ligne, rang) => {
    let x = 72;
    return ligne.split(" ").map((texte, i) => {
      const mot = { texte, x, y: 100 + rang * 20, longueur: texte.length * 6, taille: 12, sens: 0, debutLigne: i === 0 };
      x += texte.length * 6 + 4;
      return mot;
    });
  });
}

/** Le texte de chaque passage trouvé. */
const textes = (passages: { texte: string }[]) => passages.map((p) => p.texte);

describe("rechercher et masquer : un mot, un nom, une expression", () => {
  it("prend plusieurs termes à la fois, séparés par des points-virgules ; la virgule reste dans le terme", () => {
    expect(termesSaisis("Dupont ; Martin;; 2 345,67 ;  ")).toEqual(["Dupont", "Martin", "2 345,67"]);
    expect(termesSaisis(" ; ")).toEqual([]);
  });

  it("trouve le terme sans tenir compte des majuscules ni des accents ; un morceau de mot couvre le mot", () => {
    const mots = page("M. DUPONT et Mme Dupônt,", "les Durand-Dupont");
    expect(textes(passagesDuTerme(mots, "dupont", false))).toEqual(["DUPONT", "Dupônt,", "Durand-Dupont"]);
    expect(passagesDuTerme(mots, "  ", false)).toEqual([]);
  });

  it("en mots entiers, « Paul » ne trouve pas « Paulette »", () => {
    const mots = page("Paul, Paulette et Jean-Paul");
    expect(textes(passagesDuTerme(mots, "Paul", false))).toEqual(["Paul,", "Paulette", "Jean-Paul"]);
    expect(textes(passagesDuTerme(mots, "Paul", true))).toEqual(["Paul,", "Jean-Paul"]);
  });

  it("une expression peut passer à la ligne : un cadre par ligne", () => {
    const mots = page("Salarié : Jean", "Dupont, matricule 12");
    const [passage] = passagesDuTerme(mots, "jean dupont", true);
    expect(passage).toEqual({ rangs: [2, 3], texte: "Jean Dupont," });
    const zones = cadresDuPassage(mots, passage.rangs, A4);
    expect(zones).toHaveLength(2);
    // « Jean » : x 72 + 6 × 7 + 4 + 6 + 4 = 128, 24 points de long, ligne en haut à 100 ; débord de 1,2 point.
    expect(zones[0].x * 595).toBeCloseTo(126.8);
    expect(zones[0].largeur * 595).toBeCloseTo(26.4);
    expect(zones[0].y * 842).toBeCloseTo(98.8);
    expect(zones[0].hauteur * 842).toBeCloseTo(14.4);
    expect(zones[1].y * 842).toBeCloseTo(118.8);
  });

  it("réunit les mots d'une même ligne en un seul cadre", () => {
    const mots = page("IBAN : FR76 3000 6000 0112 3456 7890 189");
    const [passage] = passagesDuMotif(mots, "iban");
    const zones = cadresDuPassage(mots, passage.rangs, A4);
    expect(zones).toHaveLength(1);
    expect(zones[0].x * 595).toBeCloseTo(mots[2].x - 1.2);
    expect((zones[0].x + zones[0].largeur) * 595).toBeCloseTo(mots[8].x + mots[8].longueur + 1.2);
  });

  it("suit le sens d'écriture d'un mot tourné, et reste dans la page", () => {
    const tourne: MotPlace = { texte: "Secret", x: 300, y: 200, longueur: 36, taille: 12, sens: 1, debutLigne: true };
    const [zone] = cadresDuPassage([tourne], [0], A4);
    expect(zone.x * 595).toBeCloseTo(286.8);
    expect(zone.y * 842).toBeCloseTo(198.8);
    expect(zone.largeur * 595).toBeCloseTo(14.4);
    expect(zone.hauteur * 842).toBeCloseTo(38.4);
    const auBord: MotPlace = { texte: "Bord", x: 0, y: 0, longueur: 24, taille: 12, sens: 0, debutLigne: true };
    expect(cadresDuPassage([auBord], [0], A4)[0]).toMatchObject({ x: 0, y: 0 });
  });
});

describe("rechercher et masquer : les numéros reconnus à leur forme", () => {
  it("adresses e-mail", () => {
    const mots = page("Écrire à jean.dupont@exemple.fr. ou à", "rh@société-exemple.com");
    expect(textes(passagesDuMotif(mots, "email"))).toEqual(["jean.dupont@exemple.fr.", "rh@société-exemple.com"]);
  });

  it("numéros de téléphone, d'ici et d'ailleurs", () => {
    const mots = page(
      "Tél. : 01 23 45 67 89 - Fax : 01.23.45.67.90",
      "Portable +33 6 12 34 56 78 ou 0612345678",
      "Brazzaville +242 06 612 34 56 ou 06 612 34 56",
      "Dakar 77 123 45 67 et (01) 44 55 66 77",
    );
    expect(textes(passagesDuMotif(mots, "telephone"))).toEqual([
      "01 23 45 67 89",
      "01.23.45.67.90",
      "+33 6 12 34 56 78",
      "0612345678",
      "+242 06 612 34 56",
      "06 612 34 56",
      "77 123 45 67",
      "(01) 44 55 66 77",
    ]);
  });

  it("pas de téléphone dans un montant, une date, un SIRET ou un numéro de sécurité sociale", () => {
    const mots = page(
      "Total 1 234 567 890 et 2 345,67 le 01.02.2026 ou 28/11/2026",
      "SIRET 123 456 789 00012 ; n° 1 85 05 75 123 456 73",
      "Deux numéros collés 01 23 45 67 89 06 12 34 56 78",
    );
    // Deux numéros à la suite, sans rien entre eux, ne se distinguent pas d'un seul : rien plutôt qu'un morceau.
    expect(textes(passagesDuMotif(mots, "telephone"))).toEqual([]);
  });

  it("IBAN et RIB, clés vérifiées", () => {
    expect(ibanValide("FR7630006000011234567890189")).toBe(true);
    expect(ibanValide("FR7630006000011234567890188")).toBe(false);
    expect(cleRib("30006", "00001", "12345678901")).toBe(89);
    expect(cleRib("30006", "00001", "1234567890A")).toBe(cleRib("30006", "00001", "12345678901"));
    const mots = page(
      "IBAN : FR76 3000 6000 0112 3456 7890 189 BIC : BNPAFRPP",
      "Mauvaise clé FR76 3000 6000 0112 3456 7890 188",
      "Collé FR7630006000011234567890189",
      "RIB 30006 00001 12345678901 89 ; faux 30006 00001 12345678901 88",
    );
    expect(textes(passagesDuMotif(mots, "iban"))).toEqual(["FR76 3000 6000 0112 3456 7890 189", "FR7630006000011234567890189", "30006 00001 12345678901 89"]);
  });

  it("numéros de sécurité sociale, clé vérifiée quand elle est là", () => {
    const mots = page("N° SS 1 85 05 75 123 456 73 ; 1850575123456", "Corse 2 69 05 2A 123 456 88 ; faux 1 85 05 75 123 456 74 ; 1 85 15 75 123 456");
    expect(textes(passagesDuMotif(mots, "secu"))).toEqual(["1 85 05 75 123 456 73", "1850575123456", "2 69 05 2A 123 456 88"]);
  });

  it("un numéro ne passe pas d'une ligne à l'autre", () => {
    const mots = page("Appeler le 01 23 45", "67 89 demain");
    expect(passagesDuMotif(mots, "telephone")).toEqual([]);
  });
});

describe("rechercher et masquer : tout le document", () => {
  it("donne chaque passage trouvé, page par page, avec ses cadres et une clé stable", () => {
    const pages = [
      { mots: page("Dupont : jean@exemple.fr"), format: A4 },
      { mots: page("Rien ici"), format: A4 },
      { mots: page("Encore DUPONT"), format: A4 },
    ];
    const trouves = trouver(pages, { termes: ["Dupont", "dupont ", ""], motifs: ["email"], entiers: true });
    expect(trouves.map((t) => [t.page, t.source, t.texte])).toEqual([
      [0, sourceTerme("Dupont"), "Dupont"],
      [0, sourceMotif("email"), "jean@exemple.fr"],
      [2, sourceTerme("Dupont"), "DUPONT"],
    ]);
    expect(trouves[0].cle).toBe("0|0");
    expect(trouves[0].zones).toHaveLength(1);
    expect(trouver(pages, { termes: ["Dupont"], motifs: [], entiers: true })[0].cle).toBe(trouves[0].cle);
  });

  it("un passage trouvé par deux recherches n'est masqué et compté qu'une fois", () => {
    const pages = [{ mots: page("Écrire à jean.dupont@exemple.fr"), format: A4 }];
    const trouves = trouver(pages, { termes: ["dupont"], motifs: ["email"], entiers: false });
    expect(trouves.map((t) => t.source)).toEqual([sourceTerme("dupont"), sourceMotif("email")]);
    expect(trouves[0].cle).toBe(trouves[1].cle);
    expect(uniques(trouves)).toEqual([trouves[0]]);
  });
});
