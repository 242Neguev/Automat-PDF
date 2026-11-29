import { describe, expect, it } from "vitest";
import { detailsPieceJointe, nomDeFichierSur } from "./piecesJointes";

describe("pièces jointes du lecteur", () => {
  it("donne un nom de fichier sûr, comme le cœur", () => {
    expect(nomDeFichierSur("facture.xml")).toBe("facture.xml");
    expect(nomDeFichierSur("a/b\\c:d*e?.txt")).toBe("a_b_c_d_e_.txt");
    expect(nomDeFichierSur("CON.txt")).toBe("_CON.txt");
    expect(nomDeFichierSur("com1")).toBe("_com1");
    expect(nomDeFichierSur("rapport. ")).toBe("rapport");
    expect(nomDeFichierSur("..")).toBe("Pièce jointe");
    expect(nomDeFichierSur("\u0007")).toBe("Pièce jointe");
  });

  it("dit sa taille et sa date", () => {
    const piece = { rang: 0, nom: "facture.xml", description: null, taille: 21, modifiee: "28/11/2026 14:35", page: null, pdf: false, zone: null };
    expect(detailsPieceJointe(piece)).toBe("21 o · 28/11/2026 14:35");
    expect(detailsPieceJointe({ ...piece, taille: 2_500_000, modifiee: null })).toBe("2,4 Mo");
    expect(detailsPieceJointe({ ...piece, taille: null, modifiee: null })).toBe("");
  });
});
