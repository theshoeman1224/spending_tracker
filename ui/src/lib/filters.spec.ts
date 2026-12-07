import { describe, expect, it } from 'vitest';
import { activeCount, dateRange, defaultFilters, toQuery } from './filters';

const today = new Date(2026, 2, 15); // 15 March 2026, local time

describe('dateRange', () => {
	it('computes presets in local time', () => {
		expect(dateRange('all', undefined, today)).toEqual({
			from: null,
			to: null
		});
		expect(dateRange('this_month', undefined, today)).toEqual({
			from: '2026-03-01',
			to: null
		});
		expect(dateRange('last_month', undefined, today)).toEqual({
			from: '2026-02-01',
			to: '2026-02-28'
		});
		expect(dateRange('last_30', undefined, today)).toEqual({
			from: '2026-02-14',
			to: null
		});
		expect(dateRange('ytd', undefined, today)).toEqual({
			from: '2026-01-01',
			to: null
		});
		expect(dateRange('last_year', undefined, today)).toEqual({
			from: '2025-01-01',
			to: '2025-12-31'
		});
		expect(dateRange('custom', { from: '2026-01-05', to: '' }, today)).toEqual({
			from: '2026-01-05',
			to: null
		});
	});

	it('handles January rolling back a year', () => {
		expect(dateRange('last_month', undefined, new Date(2026, 0, 10))).toEqual({
			from: '2025-12-01',
			to: '2025-12-31'
		});
	});
});

describe('toQuery', () => {
	it('converts form state to a backend filter', () => {
		const f = {
			...defaultFilters(),
			accountIds: [2, 5],
			preset: 'this_month' as const,
			direction: 'outflow' as const,
			minAmount: '$-1,000',
			maxAmount: 'junk',
			search: '  coffee ',
			needsReview: true,
			categoryIds: [7],
			uncategorized: true,
			hideTransfers: false
		};
		expect(toQuery(f, today)).toEqual({
			account_ids: [2, 5],
			from: '2026-03-01',
			to: null,
			kinds: [],
			direction: 'outflow',
			min_amount: 100000,
			max_amount: null,
			search: 'coffee',
			needs_review: true,
			category_ids: [7],
			uncategorized: true,
			tag_ids: [],
			hide_transfers: false,
			subscriptions_only: false
		});
		expect(activeCount(f)).toBe(9);
		expect(activeCount(defaultFilters())).toBe(0);
	});
});
