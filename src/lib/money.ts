const formatter = new Intl.NumberFormat("es-CO", {
  style: "currency",
  currency: "COP",
});

/** Convierte centavos (entero) a texto de moneda. */
export function formatCents(cents: number): string {
  return formatter.format(cents / 100);
}

/** Convierte un texto/numero en pesos a centavos enteros (redondeo seguro). */
export function toCents(amount: number | string): number {
  const n = typeof amount === "string" ? Number(amount.replace(",", ".")) : amount;
  if (!Number.isFinite(n)) return 0;
  return Math.round(n * 100);
}

/**
 * Calcula el impuesto porcentual en centavos sobre la base gravable neta (subtotal - descuento)
 * usando la misma aritmética entera que el backend Rust (Art. 454 E.T.):
 * 1% = 100 bp. Si la tasa es 0 o no está definida, el impuesto es estrictamente 0.
 */
export function calculateTaxCents(
  subtotalCents: number,
  taxRateBp?: number,
  discountCents = 0
): number {
  if (!taxRateBp || taxRateBp <= 0) return 0;
  const taxableBase = Math.max(0, Math.round(subtotalCents) - Math.max(0, Math.round(discountCents)));
  return Math.floor((taxableBase * Math.round(taxRateBp) + 5000) / 10000);
}
