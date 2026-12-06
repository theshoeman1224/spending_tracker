// Categories and tags, loaded once and shared by the filter bar and every page that
// picks a category or tag. Call `refreshLookups()` after changing them.

import { api } from './api.ts';
import type { Category, Id, Tag } from './types.ts';

export const lookups = $state({
	categories: [] as Category[],
	tags: [] as Tag[],
	loaded: false
});

export async function refreshLookups() {
	const [categories, tags] = await Promise.all([api.listCategories(), api.listTags()]);
	lookups.categories = categories;
	lookups.tags = tags;
	lookups.loaded = true;
}

export interface CategoryOption {
	value: Id;
	label: string;
	group: string;
}

/**
 * Categories as grouped options: each top-level category heads its group (listed as
 * "All <name>") followed by its sub-categories. Order follows the backend's.
 */
export function categoryOptions(categories: Category[]): CategoryOption[] {
	const parents = categories.filter((c) => c.parent_id === null);
	return parents.flatMap((p) => [
		{ value: p.id, label: `All ${p.name.toLowerCase()}`, group: p.name },
		...categories
			.filter((c) => c.parent_id === p.id)
			.map((c) => ({ value: c.id, label: c.name, group: p.name }))
	]);
}

/** "Food & dining › Groceries" style label for a category id. */
export function categoryLabel(categories: Category[], id: Id | null): string {
	if (id === null) return 'Uncategorized';
	const c = categories.find((x) => x.id === id);
	if (!c) return 'Unknown';
	const parent = categories.find((x) => x.id === c.parent_id);
	return parent ? `${parent.name} › ${c.name}` : c.name;
}

/**
 * Text for an `<optgroup label>`. WebKitGTK (the Linux webview) draws group headers by
 * passing the label to GTK as Pango markup without escaping it, so "Food & dining"
 * fails to parse. Escaping would show a literal "&amp;" on other platforms, so swap
 * the markup characters for look-alikes instead.
 */
export function groupLabel(name: string): string {
	return name.replaceAll('&', 'and').replaceAll('<', '‹').replaceAll('>', '›');
}
