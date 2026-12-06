// Pure helpers shared by the SVG chart components.

/** Round, evenly spaced axis ticks covering [min, max] (always including 0 in range). */
export function niceTicks(min: number, max: number, target = 4): number[] {
	const lo = Math.min(0, min);
	const hi = Math.max(0, max);
	if (hi === lo) return [0];
	const raw = (hi - lo) / target;
	const mag = 10 ** Math.floor(Math.log10(raw));
	const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) ?? 10 * mag;
	const ticks: number[] = [];
	for (let t = Math.floor(lo / step) * step; t <= hi + step * 1e-9; t += step) {
		ticks.push(Math.round(t / step) * step);
		if (t >= hi) break;
	}
	if (ticks[ticks.length - 1] < hi) ticks.push(ticks[ticks.length - 1] + step);
	return ticks;
}

/** Short axis label for cents: $950, $1.2k, $45k, $1.3M. */
export function compactMoney(cents: number): string {
	const d = cents / 100;
	const abs = Math.abs(d);
	const sign = d < 0 ? '−' : '';
	if (abs >= 1e6) return `${sign}$${trim(abs / 1e6)}M`;
	if (abs >= 1e3) return `${sign}$${trim(abs / 1e3)}k`;
	return `${sign}$${Math.round(abs)}`;
}
function trim(n: number): string {
	return n >= 100 ? Math.round(n).toString() : n.toFixed(1).replace(/\.0$/, '');
}

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** '2026-10' or '2026-10-31' → 'Oct 2026' (long) or 'Oct' / "Jan '26" (short: year on January and the first label). */
export function monthLabel(iso: string, style: 'long' | 'short' = 'long', first = false): string {
	const [y, m] = iso.split('-');
	const name = MONTHS[Number(m) - 1];
	if (style === 'long') return `${name} ${y}`;
	return m === '01' || first ? `${name} '${y.slice(2)}` : name;
}

/** Path for a vertical bar from the baseline up to `top`, rounded only at its data end. */
export function columnPath(x: number, w: number, baseline: number, top: number, r = 4): string {
	const h = baseline - top;
	if (h <= 0) return '';
	const rr = Math.min(r, w / 2, h);
	return `M${x},${baseline}V${top + rr}Q${x},${top} ${x + rr},${top}H${x + w - rr}Q${x + w},${top} ${x + w},${top + rr}V${baseline}Z`;
}

/** Path for a horizontal bar from the left baseline out to `right`, rounded at its data end. */
export function barPath(left: number, right: number, y: number, h: number, r = 4): string {
	const w = right - left;
	if (w <= 0) return '';
	const rr = Math.min(r, h / 2, w);
	return `M${left},${y}H${right - rr}Q${right},${y} ${right},${y + rr}V${y + h - rr}Q${right},${y + h} ${right - rr},${y + h}H${left}Z`;
}
