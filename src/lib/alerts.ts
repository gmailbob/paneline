// Finds "needs attention" signals in a pane's raw output stream, independent of xterm (panes
// that were never shown have no terminal yet, only buffered output):
// - BEL (0x07) outside escape strings: the terminal bell.
// - OSC 9 ; <text> (iTerm2 / ConEmu): a notification with text. "9;4;..." is ConEmu's
//   progress report, not a notification, and is ignored.
// - OSC 777 ; notify ; <title> ; <body> (urxvt / foot / Ghostty).
// - The same wrapped for tmux (DCS tmux; ... ST with every ESC doubled), as programs send them when
//   they know they run inside it. tmux hands that to us as it is.
// One scanner per pane; state carries across chunk boundaries.

export interface Alert {
  /** Notification text from OSC 9 / 777; null for a plain bell. */
  title: string | null;
  body: string | null;
}

const ESC = 0x1b;
const BEL = 0x07;
const MAX_OSC = 2048;
const TMUX = "tmux;";

const enum S {
  Normal,
  Esc,
  /** Inside an OSC string, collecting it. */
  Osc,
  OscEsc,
  /** Inside DCS / SOS / PM / APC: skipped (a BEL there is not a bell), except tmux's. */
  Str,
  StrEsc,
}

const decoder = new TextDecoder();

export class AlertScanner {
  private s = S.Normal;
  private osc: number[] = [];
  /** Contents of the current DCS, as far as needed. */
  private str: number[] = [];
  private inner: AlertScanner | null = null;

  /** Feed a chunk of pane output; returns the alerts it completes (usually none). */
  feed(bytes: Uint8Array): Alert[] {
    let out: Alert[] | null = null;
    const push = (a: Alert | null) => {
      if (a) (out ??= []).push(a);
    };
    for (let i = 0; i < bytes.length; i++) {
      const b = bytes[i];
      switch (this.s) {
        case S.Normal:
          if (b === BEL) push({ title: null, body: null });
          else if (b === ESC) this.s = S.Esc;
          break;
        case S.Esc:
          if (b === 0x5d /* ] */) {
            this.s = S.Osc;
            this.osc = [];
          } else if (
            b === 0x50 /* P */ ||
            b === 0x58 /* X */ ||
            b === 0x5e /* ^ */ ||
            b === 0x5f /* _ */
          ) {
            this.s = S.Str;
            this.str = [];
          } else this.s = b === ESC ? S.Esc : S.Normal;
          break;
        case S.Osc:
          if (b === BEL) {
            push(this.finishOsc());
            this.s = S.Normal;
          } else if (b === ESC) this.s = S.OscEsc;
          else if (this.osc.length < MAX_OSC) this.osc.push(b);
          break;
        case S.OscEsc:
          if (b === 0x5c /* \ */) {
            push(this.finishOsc());
            this.s = S.Normal;
          } else {
            // Not ST: the OSC was abandoned; treat this byte as following a fresh ESC.
            this.osc = [];
            this.s = S.Esc;
            i--;
          }
          break;
        case S.Str:
          if (b === ESC) this.s = S.StrEsc;
          else if (b === BEL && !this.forTmux())
            this.s = S.Normal; // some programs end strings with BEL
          else if (this.str.length < MAX_OSC) this.str.push(b);
          break;
        case S.StrEsc:
          if (b === 0x5c) {
            if (this.forTmux()) {
              this.inner ??= new AlertScanner();
              const body = new Uint8Array(this.str.slice(TMUX.length));
              for (const a of this.inner.feed(body)) push(a);
            }
            this.str = [];
            this.s = S.Normal;
          } else {
            // ESC ESC stands for one ESC in a string for tmux.
            if (this.str.length < MAX_OSC) this.str.push(ESC);
            if (b !== ESC && this.str.length < MAX_OSC) this.str.push(b);
            this.s = S.Str;
          }
          break;
      }
    }
    return out ?? [];
  }

  private forTmux(): boolean {
    return [...TMUX].every((ch, i) => this.str[i] === ch.charCodeAt(0));
  }

  private finishOsc(): Alert | null {
    const text = decoder.decode(new Uint8Array(this.osc));
    this.osc = [];
    if (text.startsWith("9;")) {
      const msg = text.slice(2);
      if (/^4;/.test(msg)) return null; // ConEmu progress
      return { title: null, body: msg.trim() || null };
    }
    if (text.startsWith("777;notify;")) {
      const [title, ...rest] = text.slice("777;notify;".length).split(";");
      return {
        title: title.trim() || null,
        body: rest.join(";").trim() || null,
      };
    }
    return null;
  }
}
