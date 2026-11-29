import { describe, expect, it } from "vitest";
import type { CalquesPdf } from "../coeur";
import { basculer, choixPourLeCoeur, lignesCalques, nombreDeCalques, visibilitesDOrigine } from "./calques";

// Comme le PDF d'essai du cœur (essais::pdf_calques) : « Murs », et sous lui « Cotes » (masqué), puis
// un groupe « Langue » de deux calques exclusifs, « Anglais » masqué et verrouillé.
const CALQUES: CalquesPdf = {
  elements: [
    { sorte: "calque", repere: "4 0", nom: "Murs", visible: true, verrouille: false, enfants: [{ sorte: "calque", repere: "5 0", nom: "Cotes", visible: false, verrouille: false, enfants: [] }] },
    {
      sorte: "groupe",
      titre: "Langue",
      enfants: [
        { sorte: "calque", repere: "6 0", nom: "Français", visible: true, verrouille: false, enfants: [] },
        { sorte: "calque", repere: "7 0", nom: "Anglais", visible: false, verrouille: true, enfants: [] },
      ],
    },
  ],
  exclusifs: [["6 0", "7 0"]],
};

describe("calques du lecteur", () => {
  it("met le panneau à plat, chaque calque à son niveau", () => {
    expect(lignesCalques(CALQUES.elements).map((l) => (l.sorte === "calque" ? `${l.niveau} ${l.nom}` : `${l.niveau} [${l.titre}]`))).toEqual([
      "0 Murs",
      "1 Cotes",
      "0 [Langue]",
      "1 Français",
      "1 Anglais",
    ]);
    expect(nombreDeCalques(CALQUES)).toBe(4);
    expect(nombreDeCalques({ elements: [], exclusifs: [] })).toBe(0);
  });

  it("montre et masque, un seul calque à la fois dans un groupe exclusif", () => {
    const origine = visibilitesDOrigine(CALQUES);
    expect(origine).toEqual({ "4 0": true, "5 0": false, "6 0": true, "7 0": false });
    const sansMurs = basculer(origine, CALQUES, "4 0", false);
    expect(sansMurs["4 0"]).toBe(false);
    expect(choixPourLeCoeur(sansMurs, origine)).toEqual([{ repere: "4 0", visible: false }]);
    // L'anglais montré masque le français.
    const anglais = basculer(origine, CALQUES, "7 0", true);
    expect(anglais).toMatchObject({ "6 0": false, "7 0": true });
    // Revenu à l'état du PDF : le cœur n'a rien à changer.
    expect(choixPourLeCoeur(basculer(sansMurs, CALQUES, "4 0", true), origine)).toBeNull();
  });
});
