// Agent face colours and monograms, shared by every view so an agent looks the
// same in the live table, lookup, profile and the match scoreboard. Agents not
// listed (new releases) get a stable colour derived from their name.
export const AGENT_COLORS: Record<string, string> = {
  Jett: "#4d7cff", Reyna: "#b56ad0", Raze: "#f0883e", Phoenix: "#ff7a3d", Yoru: "#3f6fd6",
  Neon: "#3fa9ff", Iso: "#5aa9d6", Breach: "#c8623a", Sova: "#4a7fb5", Fade: "#5b5f8c",
  Skye: "#5fb37a", KAYO: "#4a5568", Gekko: "#8fbf4d", Killjoy: "#e9c65a", Cypher: "#c9d1dc",
  Chamber: "#d4af6a", Sage: "#3fb6a8", Viper: "#3fae6a", Omen: "#5a5f9c", Brimstone: "#c1502e",
  Astra: "#8b5c9e", Harbor: "#3f9b7c", Clove: "#d98fd0", Deadlock: "#6a8caf", Vyse: "#7a5fc0",
  Tejo: "#c25a4a", Waylay: "#e0a44a",
};

export function agentColor(name: string): string {
  if (!name) return "#4b5160";
  const key = name.replace(/[^a-zA-Z]/g, "");
  if (AGENT_COLORS[key]) return AGENT_COLORS[key];
  let h = 0;
  for (let i = 0; i < name.length; i++) h = (h * 31 + name.charCodeAt(i)) & 0xffff;
  return `hsl(${h % 360} 42% 52%)`;
}

/** Two-letter face for an agent whose portrait has not loaded. */
export function monogram(name: string): string {
  return (name || "").replace(/[^a-zA-Z]/g, "").slice(0, 2).toUpperCase() || "—";
}
