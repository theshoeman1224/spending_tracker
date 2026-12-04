import type { Cents } from './types';

const grouping = new Intl.NumberFormat('en-US');

/** Format integer cents as `-$1,234.56` without going through floating point. */
export function formatCents(cents: Cents): string {
	if (!Number.isSafeInteger(cents)) throw new RangeError(`not integer cents: ${cents}`);
	const sign = cents < 0 ? '-' : '';
	const abs = Math.abs(cents);
	const dollars = Math.trunc(abs / 100);
	const rem = abs % 100;
	return `${sign}$${grouping.format(dollars)}.${String(rem).padStart(2, '0')}`;
}

/**
 * Parse user-typed dollars (`1,234.5`, `$-12`, `(3.00)`) into integer cents using
 * string arithmetic only. Returns `null` for anything that isn't a clean amount.
 */
export function parseDollars(input: string): Cents | null {
	let s = input.trim().replaceAll(',', '');
	if (s === '') return null;
	let negative = false;
	if (s.startsWith('(') && s.endsWith(')')) {
		negative = true;
		s = s.slice(1, -1).trim();
	}
	if (s.startsWith('-')) {
		negative = !negative;
		s = s.slice(1).trim();
	}
	if (s.startsWith('$')) s = s.slice(1).trim();
	if (s.startsWith('-')) {
		negative = !negative;
		s = s.slice(1).trim();
	}
	const m = /^(\d*)(?:\.(\d{0,2}))?$/.exec(s);
	if (!m || (m[1] === '' && (m[2] ?? '') === '')) return null;
	const cents = Number(m[1] || '0') * 100 + Number((m[2] ?? '').padEnd(2, '0'));
	if (!Number.isSafeInteger(cents)) return null;
	return negative ? -cents : cents;
}

/** Cents → plain editable string (`-1234.50`). */
export function centsToInput(cents: Cents): string {
	const sign = cents < 0 ? '-' : '';
	const abs = Math.abs(cents);
	return `${sign}${Math.trunc(abs / 100)}.${String(abs % 100).padStart(2, '0')}`;
}
