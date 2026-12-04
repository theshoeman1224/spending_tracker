// The global filter: one shared, reactive state used by every view, persisted between
// sessions in localStorage (it holds no financial data, only filter choices).

import { defaultFilters, type FilterState } from './filters.ts';

const KEY = 'spending-tracker:filters:v1';

function load(): FilterState {
	try {
		const raw = typeof localStorage === 'undefined' ? null : localStorage.getItem(KEY);
		return raw ? { ...defaultFilters(), ...JSON.parse(raw) } : defaultFilters();
	} catch {
		return defaultFilters();
	}
}

export const filters: FilterState = $state(load());

export function saveFilters() {
	localStorage.setItem(KEY, JSON.stringify(filters));
}

export function resetFilters() {
	Object.assign(filters, defaultFilters());
}
