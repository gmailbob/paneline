// Finds web links in a terminal's text. xterm knows which lines it wrapped itself, but not those
// that came wrapped: a program that fills the whole width, or a redraw from tmux. So a line that
// is full to the last column is taken to continue on the next one.
import type {
  IBufferCell,
  IBufferLine,
  ILink,
  ILinkProvider,
  Terminal,
} from "@xterm/xterm";

const URL = /https?:\/\/[^\s"'<>`{}|\\^\u0000-\u001f\u2500-\u259f]+/gi;
/** Lines looked at above and below the one under the pointer. */
const MAX_JOIN = 12;

/** Without punctuation that belongs to the sentence around the link. */
export function trimUrl(url: string): string {
  for (;;) {
    const last = url[url.length - 1];
    const count = (ch: string) => url.split(ch).length;
    const closes: Record<string, string> = { ")": "(", "]": "[" };
    if (
      ".,;:!?…".includes(last) ||
      (closes[last] && count(last) > count(closes[last]))
    )
      url = url.slice(0, -1);
    else return url;
  }
}

/** Whether the text of `line` runs on in `next`. */
function joins(
  line: IBufferLine | undefined,
  next: IBufferLine | undefined,
  cols: number,
): boolean {
  if (!line || !next) return false;
  if (next.isWrapped) return true;
  const filled = (c: IBufferCell | undefined) =>
    !!c && (c.getWidth() === 0 || c.getChars().trim() !== "");
  return filled(line.getCell(cols - 1)) && filled(next.getCell(0));
}

export function linkProvider(
  term: Terminal,
  activate: (ev: MouseEvent, url: string) => void,
  hover: (url: string | null) => void,
): ILinkProvider {
  return {
    provideLinks(y, callback) {
      const buf = term.buffer.active;
      const cols = term.cols;
      let first = y - 1;
      let last = y - 1;
      while (
        y - 1 - first < MAX_JOIN &&
        joins(buf.getLine(first - 1), buf.getLine(first), cols)
      )
        first--;
      while (
        last - (y - 1) < MAX_JOIN &&
        joins(buf.getLine(last), buf.getLine(last + 1), cols)
      )
        last++;
      // The text of these lines, and the cell each character is in.
      let text = "";
      const at: { x: number; y: number }[] = [];
      for (let row = first; row <= last; row++) {
        const line = buf.getLine(row);
        for (let x = 0; line && x < cols; x++) {
          const cell = line.getCell(x);
          if (!cell || cell.getWidth() === 0) continue;
          const chars = cell.getChars() || " ";
          for (let i = 0; i < chars.length; i++)
            at.push({ x: x + 1, y: row + 1 });
          text += chars;
        }
      }
      const links: ILink[] = [];
      for (const m of text.matchAll(URL)) {
        const url = trimUrl(m[0]);
        const start = at[m.index];
        const end = at[m.index + url.length - 1];
        if (start.y > y || end.y < y) continue;
        links.push({
          text: url,
          range: { start, end },
          activate,
          hover: () => hover(url),
          leave: () => hover(null),
        });
      }
      callback(links.length ? links : undefined);
    },
  };
}
