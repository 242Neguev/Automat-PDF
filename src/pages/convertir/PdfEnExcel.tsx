import { useState } from "react";
import { Checkbox, Stack } from "@mantine/core";
import { pdfEnExcel } from "../../coeur";
import { textes } from "../../textes";
import ConversionFichiers from "./ConversionFichiers";

const t = textes.conversion.excel;
const tt = textes.conversion.texte;

/**
 * PDF en Excel : les tableaux de PDF dans des classeurs, une feuille par page ou une seule ;
 * celui des pages numérisées est reconnu.
 */
export default function PdfEnExcel() {
  const [uneFeuille, setUneFeuille] = useState(false);
  const [reconnaitre, setReconnaitre] = useState(true);
  return (
    <ConversionFichiers
      outil="pdfEnExcel"
      filtre={{ nom: textes.pdf.filtre, extensions: ["pdf"] }}
      deposer={t.deposer}
      deposerDetail={t.deposerDetail}
      aide={t.aide}
      convertir={(fichiers, dossier) => pdfEnExcel(fichiers, dossier, { uneFeuille, reconnaitre })}
      options={
        <Stack gap="sm">
          <Checkbox
            label={t.uneFeuille}
            description={t.uneFeuilleAide}
            checked={uneFeuille}
            onChange={(evenement) => setUneFeuille(evenement.currentTarget.checked)}
            data-une-feuille
          />
          <Checkbox
            label={tt.reconnaitre}
            description={tt.reconnaitreAide}
            checked={reconnaitre}
            onChange={(evenement) => setReconnaitre(evenement.currentTarget.checked)}
            data-reconnaitre-pages
          />
        </Stack>
      }
      libelles={{ bouton: t.bouton, choisirDossier: t.choisirDossier, cree: t.cree, aucun: t.aucun, echecs: t.echecs, progressionPages: tt.progression }}
    />
  );
}
