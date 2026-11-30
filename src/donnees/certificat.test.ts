import { describe, expect, it } from "vitest";
import { agrandir, dateAffichee, dateCourte, deplacer, libelleCertificat, PLACE_PAR_DEFAUT, type Place } from "./certificat";

/** Deux places égales, aux arrondis près. */
function memePlace(lue: Place, attendue: Place) {
  for (const cle of ["x", "y", "largeur", "hauteur"] as const) expect(lue[cle], cle).toBeCloseTo(attendue[cle], 9);
}

describe("signer avec un certificat", () => {
  it("écrit les dates à la française", () => {
    expect(dateAffichee(new Date(2026, 10, 30, 14, 5))).toBe("30/11/2026 à 14:05");
    expect(dateCourte("2036-11-27T13:31:18Z")).toBe("27/11/2036");
    expect(dateCourte(null)).toBe("?");
  });

  it("garde la signature visible sur la page", () => {
    memePlace(deplacer(PLACE_PAR_DEFAUT, 0.5, 0.5), { ...PLACE_PAR_DEFAUT, x: 0.58, y: 0.915 });
    memePlace(deplacer(PLACE_PAR_DEFAUT, -1, -1), { ...PLACE_PAR_DEFAUT, x: 0, y: 0 });
    // Ni plus grande que la page, ni minuscule.
    memePlace(agrandir(PLACE_PAR_DEFAUT, 1, 1), { ...PLACE_PAR_DEFAUT, largeur: 0.48, hauteur: 0.16 });
    memePlace(agrandir(PLACE_PAR_DEFAUT, -1, -1), { ...PLACE_PAR_DEFAUT, largeur: 0.12, hauteur: 0.03 });
  });

  it("désigne un certificat de l'ordinateur par son titulaire, son autorité et sa validité", () => {
    const c = { nom: "Jeanne Martin", emetteur: "Autorité d'essai", fin: "2036-11-27T13:31:18Z", expire: false, pasEncoreValable: false };
    expect(libelleCertificat(c)).toBe("Jeanne Martin — Autorité d'essai, jusqu'au 27/11/2036");
    expect(libelleCertificat({ ...c, expire: true })).toBe("Jeanne Martin — Autorité d'essai, expiré le 27/11/2036");
    expect(libelleCertificat({ ...c, pasEncoreValable: true })).toBe("Jeanne Martin — Autorité d'essai, pas encore valable");
    // Émis par lui-même : l'autorité n'est pas répétée.
    expect(libelleCertificat({ ...c, emetteur: "Jeanne Martin" })).toBe("Jeanne Martin, jusqu'au 27/11/2036");
  });
});
