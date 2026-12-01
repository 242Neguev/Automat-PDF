import { describe, expect, it } from "vitest";
import { nomDePage } from "./pageWeb";

describe("page web en PDF", () => {
  it("propose un nom d'après le site et la page", () => {
    expect(nomDePage("https://www.exemple.com/articles/rapport-2026.html")).toBe("exemple.com - rapport-2026.pdf");
    expect(nomDePage("exemple.com")).toBe("exemple.com.pdf");
    expect(nomDePage(" https://boutique.exemple.fr/commande/confirmation?id=12 ")).toBe("boutique.exemple.fr - confirmation.pdf");
    expect(nomDePage("https://exemple.com/fichier%20cl%C3%A9.php")).toBe("exemple.com - fichier clé.pdf");
    expect(nomDePage("")).toBe("Page web.pdf");
    expect(nomDePage("http://")).toBe("Page web.pdf");
  });
});
