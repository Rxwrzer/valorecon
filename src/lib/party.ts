// One palette for party groups, so group 1 has the same colour in the live
// table, the party chip and the match scoreboard. Five colours cover the
// worst case: ten players in groups of two.
export const PARTY_COLORS = ["#5b8cff", "#ff9f43", "#a66bff", "#2dd4bf", "#f472b6"];

/** Colour for a party group number (1, 2, …); empty for solo players. */
export function partyColor(group: number): string {
  return group > 0 ? PARTY_COLORS[(group - 1) % PARTY_COLORS.length] : "";
}
