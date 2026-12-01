import { describe, expect, it } from "vitest";
import { titreDe } from "./medias";

describe("vidéos et sons d'un PDF", () => {
  it("dit ce que fait le clic sur chacun", () => {
    expect(titreDe({ nom: "Visite.mp4", sorte: "video", source: "lisible" })).toBe("Lire la vidéo « Visite.mp4 »");
    expect(titreDe({ nom: "Son", sorte: "son", source: "lisible" })).toBe("Écouter le son « Son »");
    expect(titreDe({ nom: "vieux.flv", sorte: "video", source: "format" })).toMatch(/^Enregistrer « vieux\.flv »… Automat-PDF ne lit pas ce format/);
    expect(titreDe({ nom: "video.mp4", sorte: "video", source: "internet" })).toBe("Ouvrir « video.mp4 » sur Internet");
    expect(titreDe({ nom: "ancien.avi", sorte: "video", source: "absent" })).toMatch(/n'est pas dans le PDF/);
  });
});
