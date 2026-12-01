// Page web en PDF (1.4.0) : le nom proposé pour le PDF d'une page.

/** Le nom de fichier proposé pour une page : son site (sans « www. ») et la fin de son chemin. */
export function nomDePage(adresse: string): string {
  const texte = adresse.trim();
  try {
    const url = new URL(/^[a-z][a-z0-9+.-]*:\/\//i.test(texte) ? texte : `https://${texte}`);
    const site = url.hostname.replace(/^www\./, "");
    const fin = decodeURIComponent(url.pathname.split("/").filter(Boolean).pop() ?? "").replace(/\.(html?|php|aspx?)$/i, "");
    const nom = (fin ? `${site} - ${fin}` : site).replace(/[\\/:*?"<>|]/g, "_").slice(0, 120);
    return nom ? `${nom}.pdf` : "Page web.pdf";
  } catch {
    return "Page web.pdf";
  }
}
