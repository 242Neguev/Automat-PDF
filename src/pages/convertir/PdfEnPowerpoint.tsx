import { pdfEnPowerpoint } from "../../coeur";
import { textes } from "../../textes";
import ConversionFichiers from "./ConversionFichiers";

const t = textes.conversion.powerpoint;

/**
 * PDF en PowerPoint : chaque PDF devient une présentation modifiable, une diapositive par page,
 * sans PowerPoint.
 */
export default function PdfEnPowerpoint() {
  return (
    <ConversionFichiers
      outil="pdfEnPowerpoint"
      filtre={{ nom: textes.pdf.filtre, extensions: ["pdf"] }}
      deposer={t.deposer}
      deposerDetail={t.deposerDetail}
      aide={t.aide}
      convertir={pdfEnPowerpoint}
      libelles={{ bouton: t.bouton, choisirDossier: t.choisirDossier, cree: t.cree, aucun: t.aucun, echecs: t.echecs, progressionPages: t.progression }}
    />
  );
}
