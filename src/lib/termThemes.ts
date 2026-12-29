/** Terminal colour schemes: plain, classical ones, no pictures. */
export interface TermColors {
  background: string; foreground: string; cursor?: string; cursorAccent: string; selectionBackground?: string;
  black: string; brightBlack: string; red: string; brightRed: string; green: string; brightGreen: string;
  yellow: string; brightYellow: string; blue: string; brightBlue: string; magenta: string; brightMagenta: string;
  cyan: string; brightCyan: string; white: string; brightWhite: string;
}

const scheme = (background: string, foreground: string, c: string): TermColors => {
  const [black, brightBlack, red, brightRed, green, brightGreen, yellow, brightYellow, blue, brightBlue, magenta, brightMagenta, cyan, brightCyan, white, brightWhite] = c.split(" ");
  return { background, foreground, cursorAccent: background, black, brightBlack, red, brightRed, green, brightGreen, yellow, brightYellow, blue, brightBlue, magenta, brightMagenta, cyan, brightCyan, white, brightWhite };
};

const ORBITAL_DARK = scheme("#141a25", "#e6eaf2", "#1a2130 #4a5670 #e5645a #ff8a80 #4fbf8b #7fd1b9 #f2b544 #f6c362 #8fb4ff #b3ccff #c79bff #dcc2ff #7fd1b9 #a8e6d4 #a9b3c7 #ffffff");
const ORBITAL_LIGHT = scheme("#fbfcfd", "#1a2130", "#1a2130 #6b7689 #c0392b #d9534f #1e8a57 #2fa36b #a8700a #c98a12 #2f5fb3 #4a7bd0 #8a4fc7 #a46ad9 #1b8a7a #2aa391 #c3cbd8 #e8ecf2");

export const SCHEMES = {
  dark: { label: "Dark", colors: scheme("#1e1e1e", "#d4d4d4", "#000000 #666666 #cd3131 #f14c4c #0dbc79 #23d18b #e5e510 #f5f543 #2472c8 #3b8eea #bc3fbc #d670d6 #11a8cd #29b8db #e5e5e5 #ffffff") },
  black: { label: "Black", colors: scheme("#000000", "#e6e6e6", "#000000 #5c5c5c #ff5c57 #ff8480 #5af78e #86faad #f3f99d #f8fcc0 #57c7ff #8ad8ff #ff6ac1 #ff9bd6 #9aedfe #c2f4ff #c7c7c7 #ffffff") },
  // The values of Warp's "Bilibili Dark" (warpdotdev/themes, standard/bilibili_dark.yaml).
  bilibili: { label: "Bilibili Dark", colors: scheme("#000000", "#ffffff", "#616161 #696a66 #e23d3d #f85a54 #2ac864 #5fd689 #ffb027 #ffc65d #00aeec #40c5f1 #ff6699 #ff8cb0 #14c4bf #4fd3d1 #f1f1f1 #ffffff") },
  oneDark: { label: "One Dark", colors: scheme("#282c34", "#abb2bf", "#282c34 #5c6370 #e06c75 #e88b93 #98c379 #b0d296 #e5c07b #ecd09c #61afef #8ac4f3 #c678dd #d59ae6 #56b6c2 #7fc8d1 #abb2bf #ffffff") },
  nord: { label: "Nord", colors: scheme("#2e3440", "#d8dee9", "#3b4252 #4c566a #bf616a #d08770 #a3be8c #b5cea0 #ebcb8b #f0d9a7 #81a1c1 #9bb6d1 #b48ead #c6a5c0 #88c0d0 #8fbcbb #e5e9f0 #eceff4") },
  solarized: { label: "Solarized Dark", colors: scheme("#002b36", "#93a1a1", "#073642 #586e75 #dc322f #cb4b16 #859900 #a0b800 #b58900 #d6a200 #268bd2 #4ea6e0 #d33682 #6c71c4 #2aa198 #3fc1b7 #eee8d5 #fdf6e3") },
  gruvbox: { label: "Gruvbox Dark", colors: scheme("#282828", "#ebdbb2", "#282828 #928374 #cc241d #fb4934 #98971a #b8bb26 #d79921 #fabd2f #458588 #83a598 #b16286 #d3869b #689d6a #8ec07c #a89984 #ebdbb2") },
} as const;

export type TermThemeName = "orbital" | keyof typeof SCHEMES;
export const TERM_THEME_NAMES: TermThemeName[] = ["orbital", ...(Object.keys(SCHEMES) as (keyof typeof SCHEMES)[])];
export const themeLabel = (n: TermThemeName) => (n === "orbital" ? "Orbital" : SCHEMES[n].label);

export type TermText = "theme" | "white" | "green" | "amber" | "blue";
export const TERM_TEXT: { id: TermText; label: string; color?: string }[] = [
  { id: "theme", label: "As the theme" },
  { id: "white", label: "White", color: "#f5f5f5" },
  { id: "green", label: "Green", color: "#7ee787" },
  { id: "amber", label: "Amber", color: "#ffc46b" },
  { id: "blue", label: "Blue", color: "#9ecbff" },
];

/** `--term-bg` of each of the app's dark styles (styles.css; tested). */
export const APP_TERM_BG = { orbital: "#141a25", midnight: "#05070b", graphite: "#191a1c", nord: "#232831", mono: "#171717" } as const;

/**
 * The colours to draw with. "Orbital" follows the app's light or dark theme.
 * `appBackground` replaces a scheme's background while the app is dark.
 */
export function termColors(name: TermThemeName, app: "light" | "dark", text: TermText, appBackground?: string): TermColors {
  const base = name === "orbital" || !(name in SCHEMES) ? (app === "light" ? ORBITAL_LIGHT : ORBITAL_DARK) : SCHEMES[name as keyof typeof SCHEMES].colors;
  const color = TERM_TEXT.find((t) => t.id === text)?.color;
  // Light letters on Orbital's light background couldn't be read.
  const light = base === ORBITAL_LIGHT;
  const back = appBackground && app === "dark" ? { background: appBackground, cursorAccent: appBackground } : {};
  return color && !light ? { ...base, ...back, foreground: color } : { ...base, ...back };
}
