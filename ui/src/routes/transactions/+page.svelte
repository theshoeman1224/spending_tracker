<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import FilterBar from '#lib/components/FilterBar.svelte';
	import { toQuery } from '#lib/filters.ts';
	import { filters } from '#lib/filters.svelte.ts';
	import { formatCents } from '#lib/money.ts';
	import {
		TRANSACTION_KINDS,
		TRANSACTION_KIND_LABELS,
		type Account,
		type TransactionKind,
		type TransactionPage,
		type TransactionRow,
		type TransactionSort
	} from '#lib/types.ts';

	const PAGE_SIZE = 100;

	let accounts = $state<Account[]>([]);
	let result = $state<TransactionPage | null>(null);
	let error = $state<string | null>(null);
	let loading = $state(false);
	let sort = $state<TransactionSort>('date_desc');
	let offset = $state(0);

	// ?batch=<id> narrows to one import (linked from import history).
	const batchId = $derived(Number(page.url.searchParams.get('batch')) || null);

	$effect(() => {
		api.listAccounts(true).then((a) => (accounts = a), (e: Error) => (error = e.message));
	});

	// Any filter change goes back to the first page.
	const queryKey = $derived(JSON.stringify([toQuery(filters), sort, batchId]));
	let lastKey = '';
	$effect(() => {
		if (queryKey !== lastKey) {
			lastKey = queryKey;
			offset = 0;
		}
	});

	let requestSeq = 0;
	async function load() {
		const seq = ++requestSeq;
		loading = true;
		try {
			const r = await api.listTransactions({
				...toQuery(filters),
				import_batch_id: batchId,
				sort,
				limit: PAGE_SIZE,
				offset
			});
			if (seq === requestSeq) {
				result = r;
				error = null;
			}
		} catch (e) {
			if (seq === requestSeq) error = (e as Error).message;
		} finally {
			if (seq === requestSeq) loading = false;
		}
	}

	$effect(() => {
		void queryKey;
		void offset;
		load();
	});

	function toggleSort(column: 'date' | 'amount') {
		sort =
			sort === `${column}_desc`
				? (`${column}_asc` as TransactionSort)
				: (`${column}_desc` as TransactionSort);
	}
	const arrow = (column: 'date' | 'amount') =>
		sort === `${column}_desc` ? '↓' : sort === `${column}_asc` ? '↑' : '';

	// ---- Row edits -----------------------------------------------------------------
	function replaceRow(row: TransactionRow) {
		if (result) result.rows = result.rows.map((r) => (r.id === row.id ? row : r));
	}

	async function setKind(row: TransactionRow, kind: TransactionKind) {
		try {
			replaceRow(await api.updateTransaction(row.id, { kind }));
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function toggleReview(row: TransactionRow) {
		try {
			replaceRow(await api.updateTransaction(row.id, { needs_review: !row.needs_review }));
		} catch (e) {
			error = (e as Error).message;
		}
	}

	let editingNotes = $state<number | null>(null);
	let notesDraft = $state('');
	function startNotes(row: TransactionRow) {
		editingNotes = row.id;
		notesDraft = row.notes ?? '';
	}
	async function saveNotes(row: TransactionRow) {
		if (editingNotes !== row.id) return;
		editingNotes = null;
		if (notesDraft.trim() === (row.notes ?? '')) return;
		try {
			replaceRow(await api.updateTransaction(row.id, { notes: notesDraft }));
		} catch (e) {
			error = (e as Error).message;
		}
	}

	async function remove(row: TransactionRow) {
		if (!confirm(`Delete "${row.description}" (${formatCents(row.amount)}) on ${row.posted_date}?`))
			return;
		try {
			await api.deleteTransaction(row.id);
			await load();
		} catch (e) {
			error = (e as Error).message;
		}
	}

	const focus = (el: HTMLElement) => el.focus();
</script>

<div class="flex items-baseline justify-between">
	<h1 class="text-xl font-semibold tracking-tight">Transactions</h1>
	<a href="/import" class="btn-primary">Import statement</a>
</div>

<div class="mt-4">
	<FilterBar {accounts} />
</div>

{#if batchId}
	<div class="mt-3 flex items-center gap-2 text-sm">
		<span class="rounded-full bg-emerald-100 px-3 py-1 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-200">
			Showing one import only
		</span>
		<button class="btn-ghost" onclick={() => goto('/transactions')}>Show all</button>
	</div>
{/if}

{#if error}<p class="mt-4 text-sm text-red-700" role="alert">{error}</p>{/if}

{#if result}
	<div class="mt-4 flex flex-wrap gap-x-6 gap-y-1 text-sm" aria-live="polite">
		<span><span class="font-medium">{result.total_count.toLocaleString()}</span> transactions</span>
		<span>In <span class="num text-emerald-700 dark:text-emerald-400">{formatCents(result.inflow)}</span></span>
		<span>Out <span class="num">{formatCents(result.outflow)}</span></span>
		<span>Net <span class="num font-medium">{formatCents(result.net)}</span></span>
		{#if loading}<span class="text-stone-400">Loading…</span>{/if}
	</div>

	{#if result.total_count === 0}
		<div class="card mt-4 p-6 text-sm text-stone-600 dark:text-stone-400">
			{#if accounts.length === 0}
				Add an account first, then import a statement.
			{:else}
				No transactions match. Try clearing filters, or <a class="text-emerald-700 underline" href="/import"
					>import a statement</a
				>.
			{/if}
		</div>
	{:else}
		<div class="card mt-3 overflow-x-auto">
			<table class="w-full text-sm">
				<thead class="border-b border-stone-200 text-left text-xs text-stone-500 dark:border-stone-800">
					<tr>
						<th class="px-3 py-2 font-medium">
							<button class="hover:text-stone-900 dark:hover:text-stone-100" onclick={() => toggleSort('date')}
								>Date {arrow('date')}</button
							>
						</th>
						<th class="px-3 py-2 font-medium">Account</th>
						<th class="px-3 py-2 font-medium">Description</th>
						<th class="px-3 py-2 font-medium">Type</th>
						<th class="px-3 py-2 text-right font-medium">
							<button class="hover:text-stone-900 dark:hover:text-stone-100" onclick={() => toggleSort('amount')}
								>Amount {arrow('amount')}</button
							>
						</th>
						<th class="w-24 px-3 py-2"><span class="sr-only">Actions</span></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
					{#each result.rows as row (row.id)}
						<tr class={['group align-top', row.needs_review && 'bg-amber-50/60 dark:bg-amber-950/20']}>
							<td class="num px-3 py-2 whitespace-nowrap text-stone-600 dark:text-stone-400">{row.posted_date}</td>
							<td class="px-3 py-2 whitespace-nowrap">{row.account_label}</td>
							<td class="max-w-md px-3 py-2">
								<div class="truncate" title={row.raw_description}>{row.description}</div>
								{#if editingNotes === row.id}
									<input
										class="field mt-1 py-0.5 text-xs"
										placeholder="Add a note"
										bind:value={notesDraft}
										use:focus
										onblur={() => saveNotes(row)}
										onkeydown={(e) => {
											if (e.key === 'Enter') saveNotes(row);
											if (e.key === 'Escape') editingNotes = null;
										}}
									/>
								{:else if row.notes}
									<button class="mt-0.5 block text-left text-xs text-stone-500 italic" onclick={() => startNotes(row)}
										>{row.notes}</button
									>
								{/if}
								{#if row.bank_category}
									<div class="text-xs text-stone-400">{row.bank_category}</div>
								{/if}
							</td>
							<td class="px-3 py-1.5">
								<select
									class="rounded border-0 bg-transparent py-0.5 pr-6 pl-1 text-sm hover:bg-stone-100 dark:hover:bg-stone-800"
									value={row.kind}
									onchange={(e) => setKind(row, e.currentTarget.value as TransactionKind)}
									aria-label="Transaction type"
								>
									{#each TRANSACTION_KINDS as k (k)}
										<option value={k}>{TRANSACTION_KIND_LABELS[k]}</option>
									{/each}
								</select>
							</td>
							<td
								class={[
									'num px-3 py-2 text-right whitespace-nowrap',
									row.amount > 0 && 'text-emerald-700 dark:text-emerald-400'
								]}>{formatCents(row.amount)}</td
							>
							<td class="px-2 py-1.5 whitespace-nowrap">
								<div class="flex justify-end gap-0.5 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
									<button class="btn-ghost px-1.5 py-0.5 text-xs" title="Add or edit note" onclick={() => startNotes(row)}
										>Note</button
									>
									<button
										class={['btn-ghost px-1.5 py-0.5 text-xs', row.needs_review && 'text-amber-700']}
										title={row.needs_review ? 'Mark reviewed' : 'Flag for review'}
										onclick={() => toggleReview(row)}>{row.needs_review ? 'Unflag' : 'Flag'}</button
									>
									<button
										class="btn-ghost px-1.5 py-0.5 text-xs text-red-700 dark:text-red-400"
										title="Delete transaction"
										onclick={() => remove(row)}>✕</button
									>
								</div>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>

		{#if result.total_count > PAGE_SIZE}
			<div class="mt-3 flex items-center justify-end gap-3 text-sm">
				<span class="text-stone-500">
					{offset + 1}–{Math.min(offset + PAGE_SIZE, result.total_count)} of {result.total_count.toLocaleString()}
				</span>
				<button class="btn-ghost" disabled={offset === 0} onclick={() => (offset = Math.max(0, offset - PAGE_SIZE))}
					>Previous</button
				>
				<button
					class="btn-ghost"
					disabled={offset + PAGE_SIZE >= result.total_count}
					onclick={() => (offset += PAGE_SIZE)}>Next</button
				>
			</div>
		{/if}
	{/if}
{/if}
