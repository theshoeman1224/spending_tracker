import { describe, expect, it } from 'vitest';
import { exportRange, parseTerms } from './export.ts';

const today = new Date(2026, 11, 6);
const none = { from: '', to: '' };

describe('exportRange', () => {
	it('counts whole months back, including this one', () => {
		expect(exportRange('last_3', none, today)).toEqual({ from: '2026-10-01', to: null });
		expect(exportRange('last_12', none, today)).toEqual({ from: '2026-01-01', to: null });
	});
	it('handles calendar years and custom ranges', () => {
		expect(exportRange('last_year', none, today)).toEqual({ from: '2025-01-01', to: '2025-12-31' });
		expect(exportRange('custom', { from: '2026-02-01', to: '' }, today)).toEqual({
			from: '2026-02-01',
			to: null
		});
		expect(exportRange('all', none, today)).toEqual({ from: null, to: null });
	});
});

describe('parseTerms', () => {
	it('splits, trims and dedupes', () => {
		expect(parseTerms(' Alex  Example \nalex example\n\n12 Elm Rd, Springfield; x')).toEqual([
			'Alex Example',
			'12 Elm Rd',
			'Springfield'
		]);
	});
});
