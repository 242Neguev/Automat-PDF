// Une page schématique dont on choisit une case : une zone de l'en-tête ou du pied de page (deux
// rangées, en haut et en bas), ou l'emplacement d'un tampon ou d'un filigrane (trois rangées).
import { Box, SimpleGrid, Tooltip, UnstyledButton } from "@mantine/core";

interface Props<T extends string> {
  /** Les cases, rangée par rangée, de haut en bas. */
  rangees: T[][];
  valeur: T;
  /** Cases qui ont déjà quelque chose (zones écrites) : teintées. */
  remplies?: ReadonlySet<T>;
  libelles: Record<T, string>;
  onValeur: (valeur: T) => void;
}

export default function ChoixEmplacement<T extends string>({ rangees, valeur, remplies, libelles, onValeur }: Props<T>) {
  return (
    <Box
      w={96}
      h={124}
      p={6}
      style={{ border: "1px solid var(--mantine-color-default-border)", borderRadius: 3, display: "flex", flexDirection: "column", justifyContent: "space-between", flexShrink: 0 }}
    >
      {rangees.map((rangee, i) => (
        <SimpleGrid key={i} cols={3} spacing={4}>
          {rangee.map((caseChoisie) => (
            <Tooltip key={caseChoisie} label={libelles[caseChoisie]} withArrow>
              <UnstyledButton
                aria-label={libelles[caseChoisie]}
                aria-pressed={caseChoisie === valeur}
                data-case={caseChoisie}
                data-remplie={remplies?.has(caseChoisie) || undefined}
                onClick={() => onValeur(caseChoisie)}
                h={18}
                style={{
                  borderRadius: 2,
                  background:
                    caseChoisie === valeur ? "var(--mantine-color-eau-6)" : remplies?.has(caseChoisie) ? "var(--mantine-color-eau-3)" : "var(--automat-neutre)",
                }}
              />
            </Tooltip>
          ))}
        </SimpleGrid>
      ))}
    </Box>
  );
}
