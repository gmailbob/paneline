// Terminal font choices. A web view can't list the Mac's fonts, so this is a fixed list of
// popular coding fonts; the picker shows only the ones installed on this Mac (see `installed`).
// Ids are lowercase slugs persisted in settings.json via api.setTerminalFont; `null` there means
// the default (the system monospace, SF Mono, which WebKit exposes only as `ui-monospace`).

export interface TerminalFont {
  id: string;
  name: string;
  /** CSS font-family list. */
  css: string;
  /** Ships with macOS, so no install check is needed. */
  builtIn?: boolean;
}

export const DEFAULT_FONT_ID = "system";
export const FONT_SIZE_MIN = 10;
export const FONT_SIZE_MAX = 20;
export const FONT_SIZE_DEFAULT = 13;

export const FONTS: readonly TerminalFont[] = [
  {
    id: "system",
    name: "SF Mono (system)",
    css: 'ui-monospace, "SF Mono", Menlo, monospace',
    builtIn: true,
  },
  { id: "menlo", name: "Menlo", css: "Menlo, monospace", builtIn: true },
  {
    id: "monaco",
    name: "Monaco",
    css: "Monaco, Menlo, monospace",
    builtIn: true,
  },
  {
    id: "jetbrains-mono",
    name: "JetBrains Mono",
    css: '"JetBrains Mono", ui-monospace, monospace',
  },
  {
    id: "fira-code",
    name: "Fira Code",
    css: '"Fira Code", ui-monospace, monospace',
  },
  {
    id: "cascadia-code",
    name: "Cascadia Code",
    css: '"Cascadia Code", ui-monospace, monospace',
  },
  {
    id: "source-code-pro",
    name: "Source Code Pro",
    css: '"Source Code Pro", ui-monospace, monospace',
  },
  {
    id: "ibm-plex-mono",
    name: "IBM Plex Mono",
    css: '"IBM Plex Mono", ui-monospace, monospace',
  },
  { id: "hack", name: "Hack", css: "Hack, ui-monospace, monospace" },
  {
    id: "meslolgs-nf",
    name: "MesloLGS NF",
    css: '"MesloLGS NF", ui-monospace, monospace',
  },
];

const DEFAULT_FONT = FONTS.find((f) => f.id === DEFAULT_FONT_ID)!;

/** The font for a saved id; `null`, unknown or removed ids fall back to the default. */
export function fontById(id: string | null | undefined): TerminalFont {
  return FONTS.find((f) => f.id === id) ?? DEFAULT_FONT;
}

/** A saved size, clamped to the offered range; `null` = the default. */
export function fontSize(n: number | null | undefined): number {
  if (n == null || !Number.isFinite(n)) return FONT_SIZE_DEFAULT;
  return Math.min(FONT_SIZE_MAX, Math.max(FONT_SIZE_MIN, Math.round(n)));
}

/** The family name a font entry is checked by: the first quoted or bare name in its CSS. */
function familyName(f: TerminalFont): string {
  return f.css.split(",")[0].trim().replace(/^"|"$/g, "");
}

let cache: Set<string> | null = null;

/**
 * Ids of the fonts usable on this Mac. A font counts as installed when text set in it measures
 * differently from a generic fallback alone (the usual canvas check; document.fonts.check() can't
 * tell for local fonts). Built-in fonts are always included.
 */
export function installedFonts(): Set<string> {
  if (cache) return cache;
  const out = new Set<string>();
  const ctx =
    typeof document === "undefined"
      ? null
      : document.createElement("canvas").getContext("2d");
  const sample = "mmmmmmmmmlli1WQ@{}0O";
  const width = (family: string) => {
    ctx!.font = `48px ${family}`;
    return ctx!.measureText(sample).width;
  };
  const fallbacks = ["monospace", "serif", "sans-serif"];
  const base = ctx ? fallbacks.map(width) : [];
  for (const f of FONTS) {
    if (f.builtIn) {
      out.add(f.id);
      continue;
    }
    if (!ctx) continue;
    const name = familyName(f);
    if (fallbacks.some((g, i) => width(`"${name}", ${g}`) !== base[i]))
      out.add(f.id);
  }
  cache = out;
  return out;
}
