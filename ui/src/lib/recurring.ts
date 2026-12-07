// Calendar helpers for recurring charges (mirrors Cadence::advance in Rust).

import { isoDate } from './filters.ts';
import type { Cadence, Subscription } from './types.ts';

function parse(iso: string): Date {
	const [y, m, d] = iso.split('-').map(Number);
	return new Date(y, m - 1, d);
}

/** Add whole months, clamping to the month's last day (Jan 31 + 1 month = Feb 28). */
function addMonths(d: Date, n: number): Date {
	const target = new Date(d.getFullYear(), d.getMonth() + n, 1);
	const last = new Date(target.getFullYear(), target.getMonth() + 1, 0).getDate();
	target.setDate(Math.min(d.getDate(), last));
	return target;
}

export function advance(iso: string, cadence: Cadence): string {
	const d = parse(iso);
	switch (cadence) {
		case 'weekly':
			return isoDate(new Date(d.getFullYear(), d.getMonth(), d.getDate() + 7));
		case 'biweekly':
			return isoDate(new Date(d.getFullYear(), d.getMonth(), d.getDate() + 14));
		case 'monthly':
			return isoDate(addMonths(d, 1));
		case 'quarterly':
			return isoDate(addMonths(d, 3));
		case 'semiannual':
			return isoDate(addMonths(d, 6));
		case 'annual':
			return isoDate(addMonths(d, 12));
	}
}

export interface UpcomingCharge {
	subscription: Subscription;
	date: string;
}

/**
 * Expected charges from `today` through `days` ahead for active subscriptions, soonest
 * first. A late subscription's overdue charge is not repeated.
 */
export function upcoming(subs: Subscription[], today: Date, days = 30): UpcomingCharge[] {
	const from = isoDate(today);
	const to = isoDate(new Date(today.getFullYear(), today.getMonth(), today.getDate() + days));
	const out: UpcomingCharge[] = [];
	for (const s of subs) {
		if (s.dismissed || s.status !== 'active') continue;
		let date = s.next_expected;
		while (date < from) date = advance(date, s.cadence);
		for (; date <= to; date = advance(date, s.cadence)) out.push({ subscription: s, date });
	}
	return out.sort(
		(a, b) =>
			a.date.localeCompare(b.date) || a.subscription.merchant.localeCompare(b.subscription.merchant)
	);
}
