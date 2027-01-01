// Finds web links in a terminal's text. xterm knows which lines it wrapped itself, but not those
// that came wrapped: by a program that fills the whole width, or in a redraw from tmux. So a link
// that runs to the last column may go on in the next line, also after a small indent, if what is
// there looks like part of a link rather than the next word of a text.
import type {
  IBufferCell,
  IBufferLine,
  ILink,
  ILinkProvider,
  Terminal,
} from "@xterm/xterm";

const URL =
  /https?:\/\/[^\s"'<>`{}|\\^\u0000-\u001f\u2500-\u259f，。；：、！？（）「」『』【】《》]+/gi;
/** Lines looked at above and below the one under the pointer. */
const MAX_JOIN = 12;
/** A continuation may be indented this far (programs indent what they quote or answer). */
const MAX_INDENT = 8;

/** Without punctuation that belongs to the sentence around the link. */
export function trimUrl(url: string): string {
  for (;;) {
    const last = url[url.length - 1];
    const count = (ch: string) => url.split(ch).length;
    const closes: Record<string, string> = { ")": "(", "]": "[" };
    if (
      ".,;:!?…*_~".includes(last) ||
      (closes[last] && count(last) > count(closes[last]))
    )
      url = url.slice(0, -1);
    else return url;
  }
}

const filled = (c: IBufferCell | undefined) =>
  !!c && (c.getWidth() === 0 || c.getChars().trim() !== "");

/** First cell of `line` with text, if that is near its start. */
function indent(line: IBufferLine): number | null {
  for (let x = 0; x <= MAX_INDENT; x++) if (filled(line.getCell(x))) return x;
  return null;
}

/** Whether the text of `line` could run on in `next`. */
function joins(
  line: IBufferLine | undefined,
  next: IBufferLine | undefined,
  cols: number,
): boolean {
  if (!line || !next) return false;
  if (next.isWrapped) return true;
  return filled(line.getCell(cols - 1)) && indent(next) !== null;
}

/** The start of a line: more of a link, or just a word? */
function linkPart(text: string): boolean {
  const word = /^\S*/.exec(text)![0];
  return (
    word.length >= 12 ||
    /[/?=&%#@+._~\d-]/.test(word.replace(/[.,;:!?)\]]+$/, ""))
  );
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
        let from = 0;
        if (line && row > first && !line.isWrapped) {
          from = indent(line) ?? 0;
          const rest = line.translateToString(true, from);
          if (!/https?:\/\/\S*$/i.test(text) || !linkPart(rest)) {
            text += " "; // not the same link
            at.push({ x: 1, y: row + 1 });
            from = 0;
          }
        }
        for (let x = from; line && x < cols; x++) {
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
