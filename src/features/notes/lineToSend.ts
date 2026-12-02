export type LineToSend = { kind: 'ok'; line: string } | { kind: 'multiline' } | { kind: 'empty' };

const LINE_BREAKS = /[\r\n]/;
const EDGE_LINE_BREAKS = /^[\r\n]+|[\r\n]+$/g;

/** Wählt, was „Ins Terminal“ sendet: die Auswahl, ohne Auswahl die ganze Zeile unter dem Cursor.
 *  Zeilenenden am Rand fallen weg; ein Umbruch mitten in der Auswahl sperrt, weil die Shell jede Zeile
 *  einzeln ausführen würde. */
export function lineToSend(text: string, selectionStart: number, selectionEnd: number): LineToSend {
  const raw: string =
    selectionStart === selectionEnd
      ? wholeLineAt(text, selectionStart)
      : text.slice(selectionStart, selectionEnd);
  const line: string = raw.replace(EDGE_LINE_BREAKS, '');
  if (LINE_BREAKS.test(line)) {
    return { kind: 'multiline' };
  }
  if (line.trim() === '') {
    return { kind: 'empty' };
  }
  return { kind: 'ok', line };
}

function isLineBreak(char: string): boolean {
  return char === '\n' || char === '\r';
}

function wholeLineAt(text: string, position: number): string {
  let start: number = position;
  while (start > 0 && !isLineBreak(text.charAt(start - 1))) {
    start -= 1;
  }
  let end: number = position;
  while (end < text.length && !isLineBreak(text.charAt(end))) {
    end += 1;
  }
  return text.slice(start, end);
}
