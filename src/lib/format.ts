// Binary sizes (1024-based), as `free` and `systemctl status` report them.
export function formatBytes(bytes: number): string {
  if (bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const value = bytes / Math.pow(1024, i);
  return `${i === 0 ? value : value.toFixed(value < 10 ? 2 : 1)} ${units[i]}`;
}

// "3 minutes ago" / "hace 3 minutos"; Intl follows the locale, so it needs no
// strings of its own.
export function formatRelativeTime(unixSeconds: number, locale: string): string {
  const diff = unixSeconds - Math.floor(Date.now() / 1000);
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: "auto" });
  const units: [Intl.RelativeTimeFormatUnit, number][] = [
    ["year", 31536000],
    ["month", 2592000],
    ["week", 604800],
    ["day", 86400],
    ["hour", 3600],
    ["minute", 60],
  ];
  for (const [unit, size] of units) {
    if (Math.abs(diff) >= size) return rtf.format(Math.round(diff / size), unit);
  }
  return rtf.format(diff, "second");
}

// "12 h", "15 min", "2 d": Intl follows the locale, so it needs no strings of its own.
export function formatInterval(secs: number, locale: string): string {
  const [value, unit] = secs < 60 ? [secs, "second"] : secs < 3600 ? [secs / 60, "minute"] : secs < 86400 ? [secs / 3600, "hour"] : [secs / 86400, "day"];
  return new Intl.NumberFormat(locale, { style: "unit", unit, unitDisplay: "short", maximumFractionDigits: 1 }).format(value);
}

// 3725 -> "1 h 2 min"; 90000 -> "1 d 1 h"
export function formatUptime(secs: number): string {
  const d = Math.floor(secs / 86400);
  const h = Math.floor((secs % 86400) / 3600);
  const m = Math.floor((secs % 3600) / 60);
  return d ? `${d} d ${h} h` : h ? `${h} h ${m} min` : `${m} min`;
}
