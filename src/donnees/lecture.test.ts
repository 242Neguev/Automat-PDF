import { describe, expect, it } from "vitest";
import { decouper, libelleVoix, motAuCaractere, voixParDefaut, voixProposees, type MotALire, type Voix } from "./lecture";

/** Des mots, une ligne par chaîne. */
const lignes = (...texte: string[]): MotALire[] =>
  texte.flatMap((ligne) => ligne.split(" ").map((mot, rang) => ({ texte: mot, debutLigne: rang === 0 })));

describe("lire à voix haute", () => {
  it("dit le texte phrase par phrase, les lignes à la suite", () => {
    const phrases = decouper(lignes("Le bailleur donne en location", "un local de 120 m². Il est situé", "au premier étage."));
    expect(phrases.map((p) => p.texte)).toEqual(["Le bailleur donne en location un local de 120 m².", "Il est situé au premier étage."]);
    // Chaque mot de la page garde sa place dans le texte dit.
    const [premiere, seconde] = phrases;
    expect(premiere.reperes.slice(0, 3)).toEqual([
      { mot: 0, debut: 0 },
      { mot: 1, debut: 3 },
      { mot: 2, debut: 12 },
    ]);
    expect(seconde.reperes[0]).toEqual({ mot: 10, debut: 0 });
  });

  it("recolle un mot coupé en fin de ligne, en gardant un vrai trait d'union", () => {
    const phrases = decouper(lignes("Le docu-", "ment est signé par Jean-", "Pierre Martin."));
    expect(phrases[0].texte).toBe("Le document est signé par Jean-Pierre Martin.");
    // « docu- » et « ment » : un seul mot dit ; la voix le signale à son début, le premier morceau.
    expect(motAuCaractere(phrases[0], 3)).toBe(1);
    expect(motAuCaractere(phrases[0], 12)).toBe(3);
  });

  it("garde les guillemets et parenthèses qui ferment une phrase", () => {
    const phrases = decouper(lignes("Il dit « oui. » Puis (enfin !) il signe."));
    expect(phrases.map((p) => p.texte)).toEqual(["Il dit « oui. »", "Puis (enfin !)", "il signe."]);
  });

  it("ne coupe pas après « M. », et fait d'un titre une phrase", () => {
    const titre = (texte: string, taille: number, gras = false): MotALire[] => texte.split(" ").map((mot, rang) => ({ texte: mot, debutLigne: rang === 0, taille, gras }));
    const mots = [...titre("CONTRAT DE LOCATION", 20, true), ...titre("Local à usage de bureaux", 12), ...titre("représentée par M. Paul OKOMBI, son gérant.", 11)];
    expect(decouper(mots).map((p) => p.texte)).toEqual(["CONTRAT DE LOCATION", "Local à usage de bureaux", "représentée par M. Paul OKOMBI, son gérant."]);
  });

  it("dit une phrase trop longue en plusieurs fois, entre deux mots", () => {
    const longue = Array.from({ length: 60 }, (_, i) => `mot${i}`).join(" ");
    const phrases = decouper(lignes(longue), 100);
    expect(phrases.length).toBeGreaterThan(2);
    expect(phrases.every((p) => p.texte.length <= 100 + 6)).toBe(true);
    expect(phrases.map((p) => p.texte).join(" ")).toBe(longue);
  });

  it("ne dit rien d'une page sans texte", () => {
    expect(decouper([])).toEqual([]);
    expect(decouper([{ texte: " ", debutLigne: true }])).toEqual([]);
  });

  it("retrouve le mot prononcé d'après sa place dans la phrase", () => {
    const [phrase] = decouper(lignes("Bonjour à tous."));
    expect([0, 3, 8, 9, 10, 14].map((i) => motAuCaractere(phrase, i))).toEqual([0, 0, 1, 1, 2, 2]);
  });

  it("ne propose que les voix de l'ordinateur, les françaises d'abord", () => {
    const voix: Voix[] = [
      { name: "Samantha", lang: "en-US", localService: true, default: true },
      { name: "Microsoft Denise Online (Natural)", lang: "fr-FR", localService: false, default: false },
      { name: "Amélie", lang: "fr-CA", localService: true, default: false },
      { name: "Thomas", lang: "fr-FR", localService: true, default: false },
    ];
    const proposees = voixProposees(voix);
    expect(proposees.map((v) => v.name)).toEqual(["Thomas", "Amélie", "Samantha"]);
    expect(voixParDefaut(proposees, null)?.name).toBe("Thomas");
    expect(voixParDefaut(proposees, "Samantha")?.name).toBe("Samantha");
    expect(voixParDefaut(proposees, "Microsoft Denise Online (Natural)")?.name).toBe("Thomas");
    expect(voixParDefaut([], null)).toBeNull();
    expect(libelleVoix(proposees[0])).toBe("Thomas — français (France)");
    // Les noms de Windows et de macOS, sans ce qui répète la langue.
    const nommer = (name: string, lang: string) => libelleVoix({ name, lang, localService: true, default: false });
    expect(nommer("Microsoft Hortense - French (France)", "fr-FR")).toBe("Hortense — français (France)");
    expect(nommer("Microsoft Hortense Desktop - French", "fr-FR")).toBe("Hortense Desktop — français (France)");
    expect(nommer("Eddy (français (France))", "fr-FR")).toBe("Eddy — français (France)");
    expect(nommer("Grand-mère (français (Canada))", "fr-CA")).toBe("Grand-mère — français (Canada)");
    expect(nommer("Aurélie", "fr_FR")).toBe("Aurélie — français (France)");
    expect(nommer("Aurélie (Améliorée)", "fr-FR")).toBe("Aurélie (Améliorée) — français (France)");
    expect(nommer("Reed (French (Canada))", "fr-CA")).toBe("Reed — français (Canada)");
    expect(voixProposees([{ name: "A", lang: "en-US", localService: true, default: false }, { name: "B", lang: "fr_FR", localService: true, default: false }]).map((v) => v.name)).toEqual(["B", "A"]);
  });
});
