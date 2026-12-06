import { describe, expect, it } from 'vitest';
import { barPath, columnPath, compactMoney, monthLabel, niceTicks } from './chart';

describe('niceTicks', () => {
	it('covers the range with round steps from zero', () => {
		expect(niceTicks(0, 950_00)).toEqual([0, 250_00, 500_00, 750_00, 1000_00]);
		expect(niceTicks(0, 3)).toEqual([0, 1, 2, 3]);
		expect(niceTicks(-120, 380)).toEqual([-200, 0, 200, 400]);
		expect(niceTicks(0, 0)).toEqual([0]);
	});
	it('includes zero for all-positive ranges', () => {
		expect(niceTicks(500, 900)[0]).toBe(0);
	});
});

describe('labels', () => {
	it('formats compact money', () => {
		expect(compactMoney(95_000)).toBe('$950');
		expect(compactMoney(123_456)).toBe('$1.2k');
		expect(compactMoney(4_500_000)).toBe('$45k');
		expect(compactMoney(-130_000_000)).toBe('−$1.3M');
		expect(compactMoney(0)).toBe('$0');
	});
	it('formats months', () => {
		expect(monthLabel('2026-10')).toBe('Oct 2026');
		expect(monthLabel('2026-10-31', 'short')).toBe('Oct');
		expect(monthLabel('2026-01', 'short')).toBe("Jan '26");
		expect(monthLabel('2026-10', 'short', true)).toBe("Oct '26");
	});
});

describe('bar paths', () => {
	it('rounds only the data end and handles empty bars', () => {
		expect(columnPath(0, 10, 100, 60)).toBe('M0,100V64Q0,60 4,60H6Q10,60 10,64V100Z');
		expect(columnPath(0, 10, 100, 100)).toBe('');
		expect(barPath(0, 50, 0, 20)).toBe('M0,0H46Q50,0 50,4V16Q50,20 46,20H0Z');
		expect(barPath(10, 10, 0, 20)).toBe('');
	});
});
