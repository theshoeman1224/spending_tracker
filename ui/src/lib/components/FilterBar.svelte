<script lang="ts">
	// The global filter bar. It edits the shared `filters` state, so a choice made on one
	// page carries to every other view.
	import { DATE_PRESETS, activeCount } from '#lib/filters.ts';
	import { filters, resetFilters } from '#lib/filters.svelte.ts';
	import { categoryOptions, lookups } from '#lib/lookups.svelte.ts';
	import MultiSelect from './MultiSelect.svelte';
	import {
		ACCOUNT_KIND_LABELS,
		TRANSACTION_KINDS,
		TRANSACTION_KIND_LABELS,
		type Account
	} from '#lib/types.ts';

	let { accounts }: { accounts: Account[] } = $props();

	const accountOptions = $derived(
		accounts.map((a) => ({
			value: a.id,
			label: `${a.alias ?? a.name}${a.last4 ? ` ··${a.last4}` : ''}${a.archived ? ' (archived)' : ''}`,
			group: ACCOUNT_KIND_LABELS[a.kind]
		}))
	);
	// "Uncategorized" rides along in the category picker as id -1.
	const UNCATEGORIZED = -1;
	const catOptions = $derived([
		{ value: UNCATEGORIZED, label: 'Uncategorized', group: '' },
		...categoryOptions(lookups.categories)
	]);
	const tagOptions = $derived(lookups.tags.map((t) => ({ value: t.id, label: t.name })));
	function getCategories() {
		return filters.uncategorized ? [UNCATEGORIZED, ...filters.categoryIds] : filters.categoryIds;
	}
	function setCategories(ids: number[]) {
		filters.uncategorized = ids.includes(UNCATEGORIZED);
		filters.categoryIds = ids.filter((id) => id !== UNCATEGORIZED);
	}

	const kindOptions = TRANSACTION_KINDS.map((k) => ({ value: k, label: TRANSACTION_KIND_LABELS[k] }));
	const active = $derived(activeCount(filters));

	// Debounce free-text search so typing doesn't fire a query per keystroke.
	let searchText = $state(filters.search);
	let timer: ReturnType<typeof setTimeout> | undefined;
	function onSearch() {
		clearTimeout(timer);
		timer = setTimeout(() => (filters.search = searchText), 250);
	}
</script>

<div class="flex flex-wrap items-center gap-2" role="search" aria-label="Filter transactions">
	<input
		type="search"
		class="field w-56"
		placeholder="Search descriptions & notes"
		bind:value={searchText}
		oninput={onSearch}
	/>

	<MultiSelect
		options={accountOptions}
		bind:selected={filters.accountIds}
		allLabel="All accounts"
		noun="accounts"
	/>

	<select class="field w-auto" bind:value={filters.preset} aria-label="Date range">
		{#each DATE_PRESETS as [value, label] (value)}
			<option {value}>{label}</option>
		{/each}
	</select>
	{#if filters.preset === 'custom'}
		<input type="date" class="field w-auto" bind:value={filters.from} aria-label="From date" />
		<span class="text-stone-400">–</span>
		<input type="date" class="field w-auto" bind:value={filters.to} aria-label="To date" />
	{/if}

	<MultiSelect
		options={catOptions}
		bind:selected={getCategories, setCategories}
		allLabel="All categories"
		noun="categories"
	/>

	{#if tagOptions.length > 0}
		<MultiSelect options={tagOptions} bind:selected={filters.tagIds} allLabel="Any tag" noun="tags" />
	{/if}

	<MultiSelect options={kindOptions} bind:selected={filters.kinds} allLabel="All types" noun="types" />

	<select class="field w-auto" bind:value={filters.direction} aria-label="Direction">
		<option value="">In &amp; out</option>
		<option value="outflow">Money out</option>
		<option value="inflow">Money in</option>
	</select>

	<div class="flex items-center gap-1">
		<input
			class="field num w-20"
			inputmode="decimal"
			placeholder="Min $"
			aria-label="Minimum amount"
			bind:value={filters.minAmount}
		/>
		<span class="text-stone-400">–</span>
		<input
			class="field num w-20"
			inputmode="decimal"
			placeholder="Max $"
			aria-label="Maximum amount"
			bind:value={filters.maxAmount}
		/>
	</div>

	<label class="flex items-center gap-1.5 text-sm text-stone-600 dark:text-stone-400">
		<input type="checkbox" class="accent-emerald-700" bind:checked={filters.needsReview} />
		Needs review
	</label>

	<label
		class="flex items-center gap-1.5 text-sm text-stone-600 dark:text-stone-400"
		title="Card payments and moves between your own accounts, matched on both sides"
	>
		<input type="checkbox" class="accent-emerald-700" bind:checked={filters.hideTransfers} />
		Hide transfers
	</label>

	<label class="flex items-center gap-1.5 text-sm text-stone-600 dark:text-stone-400">
		<input type="checkbox" class="accent-emerald-700" bind:checked={filters.subscriptionsOnly} />
		Subscriptions only
	</label>

	{#if active > 0}
		<button
			class="btn-ghost"
			onclick={() => {
				resetFilters();
				searchText = '';
			}}>Clear ({active})</button
		>
	{/if}
</div>
