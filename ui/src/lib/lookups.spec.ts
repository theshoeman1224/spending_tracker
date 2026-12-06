import { describe, expect, it } from 'vitest';
import { groupLabel } from './lookups.svelte';

describe('groupLabel', () => {
	it('removes characters GTK would parse as markup', () => {
		expect(groupLabel('Food & dining')).toBe('Food and dining');
		expect(groupLabel('A <b> & C')).toBe('A ‹b› and C');
		expect(groupLabel('Housing')).toBe('Housing');
	});
});
