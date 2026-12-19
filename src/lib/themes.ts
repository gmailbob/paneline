// Terminal colour presets (terminal area only; the app chrome stays light). Ids are lowercase
// slugs persisted in settings.json via api.setTerminalTheme; `null` there means the default.
// Palettes are the published ones of each theme: the 16 ANSI colours, background, foreground
// and cursor as the theme ships them for terminals. Selection colours are translucent so text
// stays readable under them.
import type { ITheme } from "@xterm/xterm";

export interface TerminalPreset {
  id: string;
  name: string;
  isDark: boolean;
  theme: ITheme;
}

export const DEFAULT_THEME_ID = "paneline-light";

export const PRESETS: readonly TerminalPreset[] = [
  {
    id: "paneline-light",
    name: "Paneline Light",
    isDark: false,
    theme: {
      background: "#ffffff",
      foreground: "#1f2328",
      cursor: "#1f2328",
      cursorAccent: "#ffffff",
      selectionBackground: "rgba(37, 99, 235, 0.18)",
      selectionInactiveBackground: "rgba(110, 119, 129, 0.16)",
      black: "#1f2328",
      red: "#c4314b",
      green: "#1a7f37",
      yellow: "#9a6700",
      blue: "#0969da",
      magenta: "#8250df",
      cyan: "#1b7c83",
      white: "#6e7781",
      brightBlack: "#57606a",
      brightRed: "#a40e26",
      brightGreen: "#116329",
      brightYellow: "#7d4e00",
      brightBlue: "#0550ae",
      brightMagenta: "#6639ba",
      brightCyan: "#136061",
      brightWhite: "#8c959f",
    },
  },
  {
    // GitHub Light Default (primer/github-vscode-theme).
    id: "github-light",
    name: "GitHub Light",
    isDark: false,
    theme: {
      background: "#ffffff",
      foreground: "#1f2328",
      cursor: "#0969da",
      cursorAccent: "#ffffff",
      selectionBackground: "rgba(9, 105, 218, 0.2)",
      selectionInactiveBackground: "rgba(9, 105, 218, 0.1)",
      black: "#24292f",
      red: "#cf222e",
      green: "#116329",
      yellow: "#4d2d00",
      blue: "#0969da",
      magenta: "#8250df",
      cyan: "#1b7c83",
      white: "#6e7781",
      brightBlack: "#57606a",
      brightRed: "#a40e26",
      brightGreen: "#1a7f37",
      brightYellow: "#633c01",
      brightBlue: "#218bff",
      brightMagenta: "#a475f9",
      brightCyan: "#3192aa",
      brightWhite: "#8c959f",
    },
  },
  {
    // Solarized (Ethan Schoonover), light background: base3 / base00, standard ANSI mapping.
    id: "solarized-light",
    name: "Solarized Light",
    isDark: false,
    theme: {
      background: "#fdf6e3",
      foreground: "#657b83",
      cursor: "#586e75",
      cursorAccent: "#fdf6e3",
      selectionBackground: "rgba(7, 54, 66, 0.14)",
      selectionInactiveBackground: "rgba(7, 54, 66, 0.08)",
      black: "#073642",
      red: "#dc322f",
      green: "#859900",
      yellow: "#b58900",
      blue: "#268bd2",
      magenta: "#d33682",
      cyan: "#2aa198",
      white: "#eee8d5",
      brightBlack: "#002b36",
      brightRed: "#cb4b16",
      brightGreen: "#586e75",
      brightYellow: "#657b83",
      brightBlue: "#839496",
      brightMagenta: "#6c71c4",
      brightCyan: "#93a1a1",
      brightWhite: "#fdf6e3",
    },
  },
  {
    // One Dark Pro (Binaryify/OneDark-Pro) terminal colours.
    id: "one-dark",
    name: "One Dark",
    isDark: true,
    theme: {
      background: "#282c34",
      foreground: "#abb2bf",
      cursor: "#528bff",
      cursorAccent: "#282c34",
      selectionBackground: "rgba(103, 118, 150, 0.38)",
      selectionInactiveBackground: "rgba(103, 118, 150, 0.22)",
      black: "#3f4451",
      red: "#e05561",
      green: "#8cc265",
      yellow: "#d18f52",
      blue: "#4aa5f0",
      magenta: "#c162de",
      cyan: "#42b3c2",
      white: "#d7dae0",
      brightBlack: "#4f5666",
      brightRed: "#ff616e",
      brightGreen: "#a5e075",
      brightYellow: "#f0a45d",
      brightBlue: "#4dc4ff",
      brightMagenta: "#de73ff",
      brightCyan: "#4cd1e0",
      brightWhite: "#e6e6e6",
    },
  },
  {
    // Tokyo Night (folke/tokyonight.nvim, "night" style, extras/xterm).
    id: "tokyo-night",
    name: "Tokyo Night",
    isDark: true,
    theme: {
      background: "#1a1b26",
      foreground: "#c0caf5",
      cursor: "#c0caf5",
      cursorAccent: "#1a1b26",
      selectionBackground: "rgba(51, 70, 124, 0.7)",
      selectionInactiveBackground: "rgba(51, 70, 124, 0.4)",
      black: "#15161e",
      red: "#f7768e",
      green: "#9ece6a",
      yellow: "#e0af68",
      blue: "#7aa2f7",
      magenta: "#bb9af7",
      cyan: "#7dcfff",
      white: "#a9b1d6",
      brightBlack: "#414868",
      brightRed: "#f7768e",
      brightGreen: "#9ece6a",
      brightYellow: "#e0af68",
      brightBlue: "#7aa2f7",
      brightMagenta: "#bb9af7",
      brightCyan: "#7dcfff",
      brightWhite: "#c0caf5",
    },
  },
  {
    // Solarized (Ethan Schoonover), dark background: base03 / base0, standard ANSI mapping.
    id: "solarized-dark",
    name: "Solarized Dark",
    isDark: true,
    theme: {
      background: "#002b36",
      foreground: "#839496",
      cursor: "#93a1a1",
      cursorAccent: "#002b36",
      selectionBackground: "rgba(147, 161, 161, 0.22)",
      selectionInactiveBackground: "rgba(147, 161, 161, 0.12)",
      black: "#073642",
      red: "#dc322f",
      green: "#859900",
      yellow: "#b58900",
      blue: "#268bd2",
      magenta: "#d33682",
      cyan: "#2aa198",
      white: "#eee8d5",
      brightBlack: "#002b36",
      brightRed: "#cb4b16",
      brightGreen: "#586e75",
      brightYellow: "#657b83",
      brightBlue: "#839496",
      brightMagenta: "#6c71c4",
      brightCyan: "#93a1a1",
      brightWhite: "#fdf6e3",
    },
  },
];

const DEFAULT_PRESET = PRESETS.find((p) => p.id === DEFAULT_THEME_ID)!;

/** The preset for a saved id; `null`, unknown or removed ids fall back to the default. */
export function presetById(id: string | null | undefined): TerminalPreset {
  return PRESETS.find((p) => p.id === id) ?? DEFAULT_PRESET;
}
