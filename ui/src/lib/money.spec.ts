import { describe, expect, it } from 'vitest';
import { centsToInput, formatCents, parseDollars } from './money';

describe('formatCents', () => {
	it('formats with grouping and sign', () => {
		expect(formatCents(0)).toBe('$0.00');
		expect(formatCents(5)).toBe('$0.05');
		expect(formatCents(123456)).toBe('$1,234.56');
		expect(formatCents(-100000000)).toBe('-$1,000,000.00');
	});
	it('rejects non-integers', () => {
		expect(() => formatCents(1.5)).toThrow(RangeError);
	});
});

describe('parseDollars', () => {
	it('parses common inputs exactly', () => {
		expect(parseDollars('1,234.5')).toBe(123450);
		expect(parseDollars('$-12')).toBe(-1200);
		expect(parseDollars('-$12.01')).toBe(-1201);
		expect(parseDollars('(3.00)')).toBe(-300);
		expect(parseDollars('.99')).toBe(99);
		expect(parseDollars('0.29')).toBe(29); // 0.29 * 100 !== 29 in floats
	});
	it('rejects junk', () => {
		for (const bad of ['', 'abc', '1.234', '.', '1.2.3', '$']) {
			expect(parseDollars(bad)).toBeNull();
		}
	});
	it('round-trips through centsToInput', () => {
		for (const c of [0, 1, -1, 99, 123456, -987654321]) {
			expect(parseDollars(centsToInput(c))).toBe(c);
		}
	});
});
