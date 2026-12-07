import { describe, expect, it } from 'vitest';
import { advance, upcoming } from './recurring';
import type { Subscription } from './types';

const sub = (over: Partial<Subscription>): Subscription => ({
	id: 1,
	merchant: 'Netflix',
	cadence: 'monthly',
	dismissed: false,
	category_name: null,
	account_labels: [],
	amount: 1549,
	average: 1549,
	monthly_cost: 1549,
	yearly_cost: 18588,
	first_date: '2026-01-15',
	last_date: '2026-11-15',
	next_expected: '2026-12-15',
	charge_count: 11,
	total_spent: 17039,
	status: 'active',
	is_new: false,
	price_changes: [],
	...over
});

describe('advance', () => {
	it('steps by cadence, clamping month ends', () => {
		expect(advance('2026-01-31', 'monthly')).toBe('2026-02-28');
		expect(advance('2026-12-29', 'weekly')).toBe('2027-01-05');
		expect(advance('2026-11-30', 'quarterly')).toBe('2027-02-28');
		expect(advance('2024-02-29', 'annual')).toBe('2025-02-28');
	});
});

describe('upcoming', () => {
	it('lists charges due in the window, repeating short cadences', () => {
		const today = new Date(2026, 11, 1); // 1 Dec 2026
		const list = upcoming(
			[
				sub({}),
				sub({ id: 2, merchant: 'Gym', cadence: 'weekly', next_expected: '2026-12-03' }),
				sub({ id: 3, merchant: 'Late', status: 'late', next_expected: '2026-11-20' }),
				sub({ id: 4, merchant: 'Hidden', dismissed: true }),
				sub({ id: 5, merchant: 'Yearly', cadence: 'annual', next_expected: '2027-06-01' })
			],
			today
		);
		expect(list.map((u) => `${u.subscription.merchant} ${u.date}`)).toEqual([
			'Gym 2026-12-03',
			'Gym 2026-12-10',
			'Netflix 2026-12-15',
			'Gym 2026-12-17',
			'Gym 2026-12-24',
			'Gym 2026-12-31'
		]);
	});
});
