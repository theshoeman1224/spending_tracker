// Pure helpers for the global filter bar (state lives in filters.svelte.ts).

import { parseDollars } from './money.ts';
import type { Direction, Id, TransactionFilter, TransactionKind } from './types.ts';

export const DATE_PRESETS = [
	['all', 'All time'],
	['this_month', 'This month'],
	['last_month', 'Last month'],
	['last_30', 'Last 30 days'],
	['last_90', 'Last 90 days'],
	['ytd', 'Year to date'],
	['last_year', 'Last year'],
	['custom', 'Custom range']
] as const;
export type DatePreset = (typeof DATE_PRESETS)[number][0];

export interface FilterState {
	accountIds: Id[];
	preset: DatePreset;
	/** Only used when preset is 'custom'. YYYY-MM-DD or ''. */
	from: string;
	to: string;
	kinds: TransactionKind[];
	direction: Direction | '';
	/** Dollar strings as typed; parsed when building the query. */
	minAmount: string;
	maxAmount: string;
	search: string;
	needsReview: boolean;
	categoryIds: Id[];
	uncategorized: boolean;
	tagIds: Id[];
	/** Hide matched transfers between your own accounts (card payments, savings moves). */
	hideTransfers: boolean;
	/** Only charges that belong to a detected subscription. */
	subscriptionsOnly: boolean;
}

export function defaultFilters(): FilterState {
	return {
		accountIds: [],
		preset: 'all',
		from: '',
		to: '',
		kinds: [],
		direction: '',
		minAmount: '',
		maxAmount: '',
		search: '',
		needsReview: false,
		categoryIds: [],
		uncategorized: false,
		tagIds: [],
		hideTransfers: true,
		subscriptionsOnly: false
	};
}

/** Local-calendar YYYY-MM-DD (toISOString would shift dates across UTC midnight). */
export function isoDate(d: Date): string {
	const m = String(d.getMonth() + 1).padStart(2, '0');
	const day = String(d.getDate()).padStart(2, '0');
	return `${d.getFullYear()}-${m}-${day}`;
}

export function dateRange(
	preset: DatePreset,
	custom: { from: string; to: string } = { from: '', to: '' },
	today: Date = new Date()
): { from: string | null; to: string | null } {
	const y = today.getFullYear();
	const m = today.getMonth();
	const daysAgo = (n: number) => isoDate(new Date(y, m, today.getDate() - n));
	switch (preset) {
		case 'all':
			return { from: null, to: null };
		case 'this_month':
			return { from: isoDate(new Date(y, m, 1)), to: null };
		case 'last_month':
			return {
				from: isoDate(new Date(y, m - 1, 1)),
				to: isoDate(new Date(y, m, 0))
			};
		case 'last_30':
			return { from: daysAgo(29), to: null };
		case 'last_90':
			return { from: daysAgo(89), to: null };
		case 'ytd':
			return { from: isoDate(new Date(y, 0, 1)), to: null };
		case 'last_year':
			return {
				from: isoDate(new Date(y - 1, 0, 1)),
				to: isoDate(new Date(y - 1, 11, 31))
			};
		case 'custom':
			return { from: custom.from || null, to: custom.to || null };
	}
}

/** The query-shaped part of a TransactionFilter (paging and sort are per view). */
export function toQuery(
	f: FilterState,
	today?: Date
): Omit<TransactionFilter, 'sort' | 'limit' | 'offset' | 'import_batch_id' | 'subscription_id'> {
	const { from, to } = dateRange(f.preset, f, today);
	const amount = (s: string) => {
		const c = parseDollars(s);
		return c === null ? null : Math.abs(c);
	};
	return {
		account_ids: [...f.accountIds],
		from,
		to,
		kinds: [...f.kinds],
		direction: f.direction || null,
		min_amount: amount(f.minAmount),
		max_amount: amount(f.maxAmount),
		search: f.search.trim() || null,
		needs_review: f.needsReview ? true : null,
		category_ids: [...f.categoryIds],
		uncategorized: f.uncategorized,
		tag_ids: [...f.tagIds],
		hide_transfers: f.hideTransfers,
		subscriptions_only: f.subscriptionsOnly
	};
}

/** How many filters differ from the defaults (for the "Clear (n)" button). */
export function activeCount(f: FilterState): number {
	const d = defaultFilters();
	return [
		f.accountIds.length > 0,
		f.preset !== d.preset,
		f.kinds.length > 0,
		f.direction !== '',
		f.minAmount.trim() !== '',
		f.maxAmount.trim() !== '',
		f.search.trim() !== '',
		f.needsReview,
		f.categoryIds.length > 0 || f.uncategorized,
		f.tagIds.length > 0,
		f.hideTransfers !== d.hideTransfers,
		f.subscriptionsOnly
	].filter(Boolean).length;
}
