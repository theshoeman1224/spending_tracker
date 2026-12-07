// Pure helpers for the AI export page.

import { isoDate } from './filters.ts';

export const EXPORT_RANGES = [
	['last_3', 'Last 3 months'],
	['last_6', 'Last 6 months'],
	['last_12', 'Last 12 months'],
	['ytd', 'Year to date'],
	['last_year', 'Last calendar year'],
	['all', 'All time'],
	['custom', 'Custom range']
] as const;
export type ExportRange = (typeof EXPORT_RANGES)[number][0];

/** Whole months: "last 3 months" on Dec 6 starts Sep 1. */
export function exportRange(
	range: ExportRange,
	custom: { from: string; to: string },
	today: Date = new Date()
): { from: string | null; to: string | null } {
	const y = today.getFullYear();
	const m = today.getMonth();
	const monthsBack = (n: number) => ({ from: isoDate(new Date(y, m - n + 1, 1)), to: null });
	switch (range) {
		case 'last_3':
			return monthsBack(3);
		case 'last_6':
			return monthsBack(6);
		case 'last_12':
			return monthsBack(12);
		case 'ytd':
			return { from: isoDate(new Date(y, 0, 1)), to: null };
		case 'last_year':
			return { from: isoDate(new Date(y - 1, 0, 1)), to: isoDate(new Date(y - 1, 11, 31)) };
		case 'all':
			return { from: null, to: null };
		case 'custom':
			return { from: custom.from || null, to: custom.to || null };
	}
}

/** One term per line (commas also separate); blanks and duplicates dropped. */
export function parseTerms(text: string): string[] {
	const seen = new Set<string>();
	const out: string[] = [];
	for (const raw of text.split(/[\n,;]/)) {
		const t = raw.trim().replace(/\s+/g, ' ');
		if (t.length < 2 || seen.has(t.toLowerCase())) continue;
		seen.add(t.toLowerCase());
		out.push(t);
	}
	return out;
}
