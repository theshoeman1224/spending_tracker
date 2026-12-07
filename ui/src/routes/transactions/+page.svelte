<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import FilterBar from '#lib/components/FilterBar.svelte';
	import { toQuery } from '#lib/filters.ts';
	import { filters } from '#lib/filters.svelte.ts';
	import { groupLabel, lookups, refreshLookups } from '#lib/lookups.svelte.ts';
	import { formatCents } from '#lib/money.ts';
	import {
		CATEGORY_SOURCE_LABELS,
		TRANSACTION_KINDS,
		TRANSACTION_KIND_LABELS,
		type Account,
		type Id,
		type TransactionKind,
		type TransactionPage,
		type TransactionRow,
		type TransactionSort
	} from '#lib/types.ts';

	const PAGE_SIZE = 100;

	let accounts = $state<Account[]>([]);
	let result = $state<TransactionPage | null>(null);
	let error = $state<AppError | string | null>(null);
	let loading = $state(false);
	let sort = $state<TransactionSort>('date_desc');
	let offset = $state(0);

	// ?batch=<id> narrows to one import (linked from import history).
	const batchId = $derived(Number(page.url.searchParams.get('batch')) || null);
	// ?subscription=<id> narrows to one subscription's charges (linked from Subscriptions).
	const subscriptionId = $derived(Number(page.url.searchParams.get('subscription')) || null);

	$effect(() => {
		api.listAccounts(true).then((a) => (accounts = a), (e) => (error = toAppError(e)));
	});

	// Any filter change goes back to the first page.
	const queryKey = $derived(JSON.stringify([toQuery(filters), sort, batchId, subscriptionId]));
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
				subscription_id: subscriptionId,
				sort,
				limit: PAGE_SIZE,
				offset
			});
			if (seq === requestSeq) {
				result = r;
				error = null;
			}
		} catch (e) {
			if (seq === requestSeq) error = toAppError(e);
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
			error = toAppError(e);
		}
	}

	// ---- Category ---------------------------------------------------------------------
	const parents = $derived(lookups.categories.filter((c) => c.parent_id === null));
	const childrenOf = (id: Id) => lookups.categories.filter((c) => c.parent_id === id);

	/** After a manual category change: offer a rule for the same merchant. */
	let suggest = $state<{ merchant: string; categoryId: Id; categoryName: string } | null>(null);
	let notice = $state<string | null>(null);

	async function setCategory(row: TransactionRow, value: string) {
		const id = value === '' ? null : Number(value);
		try {
			const updated = await api.updateTransaction(
				row.id,
				id === null ? { clear_category: true } : { category_id: id }
			);
			replaceRow(updated);
			if (id !== null && updated.category_name) {
				suggest = { merchant: row.description, categoryId: id, categoryName: updated.category_name };
			}
		} catch (e) {
			error = toAppError(e);
		}
	}

	async function createSuggestedRule() {
		if (!suggest) return;
		const s = suggest;
		suggest = null;
		try {
			await api.saveRule(null, {
				name: null,
				priority: 100,
				enabled: true,
				match_text: s.merchant,
				match_mode: 'equals',
				account_id: null,
				direction: null,
				min_amount: null,
				max_amount: null,
				set_category_id: s.categoryId,
				set_kind: null,
				set_merchant: null,
				add_tag_id: null
			});
			const r = await api.applyRules();
			notice = `Rule created: “${s.merchant}” → ${s.categoryName}. ${r.updated.toLocaleString()} transactions updated.`;
			await load();
		} catch (e) {
			error = toAppError(e);
		}
	}

	// ---- Tags -------------------------------------------------------------------------
	let editingTags = $state<Id | null>(null);
	let newTag = $state('');
	async function toggleTag(row: TransactionRow, tagId: Id) {
		const ids = row.tags.some((t) => t.id === tagId)
			? row.tags.filter((t) => t.id !== tagId).map((t) => t.id)
			: [...row.tags.map((t) => t.id), tagId];
		try {
			await api.setTransactionTags(row.id, ids);
			replaceRow({ ...row, tags: lookups.tags.filter((t) => ids.includes(t.id)) });
		} catch (e) {
			error = toAppError(e);
		}
	}
	async function addNewTag(row: TransactionRow) {
		const name = newTag.trim();
		if (!name) return;
		try {
			const tag = await api.createTag(name);
			await refreshLookups();
			newTag = '';
			if (!row.tags.some((t) => t.id === tag.id)) await toggleTag(row, tag.id);
		} catch (e) {
			error = toAppError(e);
		}
	}

	// ---- Transfers --------------------------------------------------------------------
	async function unpair(row: TransactionRow) {
		if (
			!confirm(
				'Unpair this transfer? Both sides will count as normal transactions again and won’t be re-matched automatically.'
			)
		)
			return;
		try {
			await api.unpairTransfer(row.id);
			await load();
		} catch (e) {
			error = toAppError(e);
		}
	}

	async function toggleReview(row: TransactionRow) {
		try {
			replaceRow(await api.updateTransaction(row.id, { needs_review: !row.needs_review }));
		} catch (e) {
			error = toAppError(e);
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
			error = toAppError(e);
		}
	}

	async function remove(row: TransactionRow) {
		if (!confirm(`Delete "${row.description}" (${formatCents(row.amount)}) on ${row.posted_date}?`))
			return;
		try {
			await api.deleteTransaction(row.id);
			await load();
		} catch (e) {
			error = toAppError(e);
		}
	}

	const focus = (el: HTMLElement) => el.focus();

	function categoryTitle(row: TransactionRow): string {
		const bank = row.bank_category ? `\nBank category: ${row.bank_category}` : '';
		if (!row.category_source || !row.category_name) return `Uncategorized${bank}`;
		const path = row.category_group ? `${row.category_group} › ${row.category_name}` : row.category_name;
		return `${path} — ${CATEGORY_SOURCE_LABELS[row.category_source]}${bank}`;
	}
</script>

<div class="flex items-baseline justify-between">
	<h1 class="text-xl font-semibold tracking-tight">Transactions</h1>
	<a href="/import" class="btn-primary">Import statement</a>
</div>

<div class="mt-4">
	<FilterBar {accounts} />
</div>

{#if subscriptionId}
	<div class="mt-3 flex items-center gap-2 text-sm">
		<span
			class="rounded-full bg-emerald-100 px-3 py-1 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-200"
		>
			Showing one subscription's charges
		</span>
		<button class="btn-ghost" onclick={() => goto('/transactions')}>Show all</button>
		<a class="btn-ghost" href="/subscriptions">Back to subscriptions</a>
	</div>
{/if}

{#if batchId}
	<div class="mt-3 flex items-center gap-2 text-sm">
		<span class="rounded-full bg-emerald-100 px-3 py-1 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-200">
			Showing one import only
		</span>
		<button class="btn-ghost" onclick={() => goto('/transactions')}>Show all</button>
	</div>
{/if}

<ErrorNotice error={error} class="mt-4" />
{#if notice}
	<p class="mt-3 text-sm text-emerald-800 dark:text-emerald-300" role="status">
		{notice} <button class="ml-2 text-stone-500 underline" onclick={() => (notice = null)}>Dismiss</button>
	</p>
{/if}
{#if suggest}
	<div class="card mt-3 flex flex-wrap items-center gap-3 px-4 py-2 text-sm" role="status">
		<span>
			Always put <span class="font-medium">{suggest.merchant}</span> in
			<span class="font-medium">{suggest.categoryName}</span>?
		</span>
		<button class="btn-primary py-1" onclick={createSuggestedRule}>Create rule</button>
		<button class="btn-ghost py-1" onclick={() => (suggest = null)}>Just this one</button>
	</div>
{/if}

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
						<th class="px-3 py-2 font-medium">Category</th>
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
								<div class="flex items-center gap-1.5">
									<span class="truncate" title={row.raw_description}>{row.description}</span>
									{#if row.subscription_id !== null}
										<a
											href="/transactions?subscription={row.subscription_id}"
											class="shrink-0 rounded-full bg-stone-200/70 px-1.5 text-[11px] text-stone-600 hover:bg-stone-300 dark:bg-stone-800 dark:text-stone-400"
											title="Recurring charge: show every charge of this subscription"
											>↻ recurring</a
										>
									{/if}
								</div>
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
								{#if row.tags.length || editingTags === row.id}
									<div class="mt-1 flex flex-wrap gap-1">
										{#each row.tags as t (t.id)}
											<span class="rounded-full bg-stone-200/70 px-2 text-xs dark:bg-stone-800">{t.name}</span>
										{/each}
									</div>
								{/if}
								{#if editingTags === row.id}
									<div class="card mt-1 p-2 text-xs">
										<div class="flex flex-wrap gap-x-3 gap-y-1">
											{#each lookups.tags as t (t.id)}
												<label class="flex items-center gap-1">
													<input
														type="checkbox"
														class="accent-emerald-700"
														checked={row.tags.some((x) => x.id === t.id)}
														onchange={() => toggleTag(row, t.id)}
													/>{t.name}
												</label>
											{/each}
										</div>
										<form
											class="mt-1.5 flex gap-1"
											onsubmit={(e) => {
												e.preventDefault();
												addNewTag(row);
											}}
										>
											<input class="field py-0.5 text-xs" placeholder="New tag" bind:value={newTag} use:focus />
											<button class="btn-ghost px-2 py-0.5 text-xs">Add</button>
											<button type="button" class="btn-ghost px-2 py-0.5 text-xs" onclick={() => (editingTags = null)}>Done</button>
										</form>
									</div>
								{/if}
							</td>
							<td class="px-3 py-1.5">
								{#if row.transfer_pair_id !== null}
									<span class="inline-flex items-center gap-1 rounded-full bg-stone-200/70 px-2 py-0.5 text-xs whitespace-nowrap dark:bg-stone-800">
										↔ Transfer {row.amount < 0 ? 'to' : 'from'} {row.transfer_account_label}
										<button class="text-stone-500 hover:text-stone-900 dark:hover:text-stone-100" title="Unpair" aria-label="Unpair transfer" onclick={() => unpair(row)}>×</button>
									</span>
								{:else}
									<select
										class={[
											'max-w-44 rounded border-0 bg-transparent py-0.5 pr-6 pl-1 text-sm hover:bg-stone-100 dark:hover:bg-stone-800',
											row.category_id === null && 'text-stone-400'
										]}
										value={row.category_id === null ? '' : String(row.category_id)}
										onchange={(e) => setCategory(row, e.currentTarget.value)}
										aria-label="Category"
										title={categoryTitle(row)}
									>
										<option value="">Uncategorized</option>
										{#each parents as p (p.id)}
											<optgroup label={groupLabel(p.name)}>
												<option value={String(p.id)}>{p.name}</option>
												{#each childrenOf(p.id) as c (c.id)}<option value={String(c.id)}>{c.name}</option>{/each}
											</optgroup>
										{/each}
									</select>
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
										class="btn-ghost px-1.5 py-0.5 text-xs"
										title="Tags"
										onclick={() => ((editingTags = editingTags === row.id ? null : row.id), (newTag = ''))}>Tags</button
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
