const BYTES_PER_KB = 1024;
const BYTES_PER_MB = 1024 * 1024;

/** Größe für Chips: `812 B`, `48 KB`, `1,5 MB`. */
export function formatBytes(bytes: number): string {
  if (bytes < BYTES_PER_KB) {
    return `${String(bytes)} B`;
  }
  if (Math.round(bytes / BYTES_PER_KB) < BYTES_PER_KB) {
    return `${String(Math.round(bytes / BYTES_PER_KB))} KB`;
  }
  return `${(bytes / BYTES_PER_MB).toFixed(1).replace('.', ',')} MB`;
}

/** Ab 1 KB mit einer Nachkommastelle: `1,5 KB`, `1,0 MB`. Gerundet wird vor der Wahl der Einheit. */
export function sizeFromKilobytes(bytes: number): string {
  const kilobytes: string = (bytes / BYTES_PER_KB).toFixed(1);
  if (Number(kilobytes) < BYTES_PER_KB) {
    return `${kilobytes.replace('.', ',')} KB`;
  }
  return `${(bytes / BYTES_PER_MB).toFixed(1).replace('.', ',')} MB`;
}
