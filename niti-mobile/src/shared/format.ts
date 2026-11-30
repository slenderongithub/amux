// Numbers the way people read them.

export function fmtTokens(n: number): string {
  n = Math.round(n);
  if (n < 1000) return String(n);
  if (n < 100_000) return `${(n / 1000).toFixed(1).replace(/\.0$/, "")}k`;
  if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
  if (n < 100_000_000) return `${(n / 1_000_000).toFixed(2).replace(/0$/, "").replace(/\.0$/, "")}M`;
  return `${Math.round(n / 1_000_000)}M`;
}

export function fmtCost(usd: number, known = true): string {
  if (!known && usd === 0) return "unknown";
  const s = usd >= 100 ? `$${usd.toFixed(0)}` : usd >= 1 ? `$${usd.toFixed(2)}` : usd > 0 ? `$${usd.toFixed(usd < 0.01 ? 4 : 3)}` : "$0.00";
  return known ? s : `${s}+`;
}

// The core refuses an unanswered approval on its own at expiresAt (src/approval.ts); this counts down to it.
export function fmtApprovalCountdown(expiresAt: number | undefined, now = Date.now()): string {
  if (!expiresAt) return "";
  const s = Math.max(0, Math.round((expiresAt - now) / 1000));
  return `niti will automatically deny this request in ${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}, to avoid blocking progress on an unattended session`;
}

export function basename(p: string): string {
  return p.split(/[\\/]/).filter(Boolean).pop() ?? p;
}
