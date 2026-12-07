<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { goto } from '$app/navigation';
	import { api } from '#lib/api.ts';
	import { monthLabel } from '#lib/chart.ts';
	import CategoryBars from '#lib/components/charts/CategoryBars.svelte';
	import ChartCard from '#lib/components/charts/ChartCard.svelte';
	import MonthlyBars from '#lib/components/charts/MonthlyBars.svelte';
	import NetWorthLine from '#lib/components/charts/NetWorthLine.svelte';
	import FilterBar from '#lib/components/FilterBar.svelte';
	import { toQuery } from '#lib/filters.ts';
	import { filters } from '#lib/filters.svelte.ts';
	import { formatCents } from '#lib/money.ts';
	import type { Account, AppInfo, CategoryTotal, OverviewSummary } from '#lib/types.ts';

	let accounts = $state<Account[]>([]);
	let info = $state<AppInfo | null>(null);
	let summary = $state<OverviewSummary | null>(null);
	let loading = $state(false);
	let error = $state<AppError | string | null>(null);

	$effect(() => {
		Promise.all([api.listAccounts(true), api.appInfo()])
			.then(([a, i]) => {
				accounts = a;
				info = i;
			})
			.catch((e) => (error = toAppError(e)));
	});

	const query = $derived(toQuery(filters));
	let seq = 0;
	$effect(() => {
		const q = query;
		const mine = ++seq;
		loading = true;
		api
			.overview({ ...q, import_batch_id: null, subscription_id: null, sort: 'date_desc', limit: 0, offset: 0 })
			.then((s) => {
				if (mine === seq) {
					summary = s;
					error = null;
				}
			})
			.catch((e) => mine === seq && (error = toAppError(e)))
			.finally(() => mine === seq && (loading = false));
	});

	const netWorth = $derived(summary?.net_worth.at(-1)?.value ?? null);
	const savingsRate = $derived(
		summary && summary.income > 0 ? Math.round((summary.net / summary.income) * 100) : null
	);

	function openCategory(c: CategoryTotal) {
		if (c.id === null) {
			filters.categoryIds = [];
			filters.uncategorized = true;
		} else {
			filters.categoryIds = [c.id];
			filters.uncategorized = false;
		}
		filters.direction = '';
		goto('/transactions');
	}
	function openMerchant(name: string) {
		filters.search = name;
		goto('/transactions');
	}
</script>

<h1 class="text-xl font-semibold tracking-tight">Overview</h1>

{#if accounts.length === 0 && info}
	<div class="card mt-6 max-w-lg p-6">
		<h2 class="font-medium">Start by adding your accounts</h2>
		<p class="mt-1 text-sm text-stone-600 dark:text-stone-400">
			Add each checking account, card and loan you want to track. Statement imports attach to
			these accounts.
		</p>
		<a href="/accounts" class="btn-primary mt-4">Add accounts</a>
	</div>
{:else}
	<div class="mt-4"><FilterBar {accounts} /></div>

	<ErrorNotice error={error} class="mt-4" />

	{#if summary}
		<div class={['mt-5 grid grid-cols-2 gap-4 transition-opacity lg:grid-cols-4', loading && 'opacity-60']}>
			<div class="card p-4">
				<div class="text-xs text-stone-500">Spending</div>
				<div class="num mt-1 text-2xl">{formatCents(summary.spending)}</div>
				<div class="mt-1 text-xs text-stone-500">Purchases, fees &amp; interest, less refunds</div>
			</div>
			<div class="card p-4">
				<div class="text-xs text-stone-500">Income</div>
				<div class="num mt-1 text-2xl">{formatCents(summary.income)}</div>
				<div class="mt-1 text-xs text-stone-500">Deposits &amp; interest earned</div>
			</div>
			<div class="card p-4">
				<div class="text-xs text-stone-500">Net cash flow</div>
				<div class="num mt-1 text-2xl">{formatCents(summary.net)}</div>
				<div class="mt-1 text-xs text-stone-500">
					{savingsRate === null ? 'Income − spending' : `${savingsRate}% of income kept`}
				</div>
			</div>
			<div class="card p-4">
				<div class="text-xs text-stone-500">Net worth</div>
				<div class="num mt-1 text-2xl">{netWorth === null ? '—' : formatCents(netWorth)}</div>
				<div class="mt-1 text-xs text-stone-500">
					{filters.accountIds.length ? 'Selected accounts' : 'All accounts'}, end of range
				</div>
			</div>
		</div>

		{#if summary.transaction_count === 0}
			<div class="card mt-4 p-6 text-sm text-stone-600 dark:text-stone-400">
				No transactions in this view. Try clearing filters, or
				<a class="text-emerald-700 underline" href="/import">import a statement</a>.
			</div>
		{/if}

		<div class="mt-4 grid gap-4 xl:grid-cols-5">
			<div class="xl:col-span-3">
				<ChartCard
					title="Income vs spending"
					subtitle="By month; transfers between your accounts excluded"
					legend={[
						{ label: 'Income', color: 'var(--series-1)' },
						{ label: 'Spending', color: 'var(--series-2)' }
					]}
					{loading}
					empty={summary.monthly.length ? null : 'Nothing to chart yet.'}
				>
					{#snippet chart()}<MonthlyBars data={summary!.monthly} />{/snippet}
					{#snippet table()}
						<table class="w-full text-sm">
							<thead class="text-left text-xs text-stone-500">
								<tr><th class="py-1 font-medium">Month</th><th class="py-1 text-right font-medium">Income</th><th class="py-1 text-right font-medium">Spending</th><th class="py-1 text-right font-medium">Net</th></tr>
							</thead>
							<tbody class="divide-y divide-stone-100 dark:divide-stone-800">
								{#each summary!.monthly as m (m.month)}
									<tr>
										<td class="py-1">{monthLabel(m.month)}</td>
										<td class="num py-1 text-right">{formatCents(m.income)}</td>
										<td class="num py-1 text-right">{formatCents(m.spending)}</td>
										<td class="num py-1 text-right">{formatCents(m.income - m.spending)}</td>
									</tr>
								{/each}
							</tbody>
						</table>
					{/snippet}
				</ChartCard>
			</div>

			<div class="xl:col-span-2">
				<ChartCard
					title="Spending by category"
					subtitle="Select a category to see its transactions"
					{loading}
					empty={summary.by_category.length ? null : 'No spending in this view.'}
				>
					{#snippet chart()}
						<CategoryBars data={summary!.by_category} total={summary!.spending} onselect={openCategory} />
					{/snippet}
					{#snippet table()}
						<table class="w-full text-sm">
							<thead class="text-left text-xs text-stone-500">
								<tr><th class="py-1 font-medium">Category</th><th class="py-1 text-right font-medium">Count</th><th class="py-1 text-right font-medium">Spent</th></tr>
							</thead>
							<tbody>
								{#each summary!.by_category as c (c.id ?? 'none')}
									<tr class="border-t border-stone-100 font-medium dark:border-stone-800">
										<td class="py-1">{c.name}</td>
										<td class="num py-1 text-right">{c.count}</td>
										<td class="num py-1 text-right">{formatCents(c.total)}</td>
									</tr>
									{#each c.children as ch (ch.id)}
										<tr class="text-stone-600 dark:text-stone-400">
											<td class="py-0.5 pl-4">{ch.name}</td>
											<td class="num py-0.5 text-right">{ch.count}</td>
											<td class="num py-0.5 text-right">{formatCents(ch.total)}</td>
										</tr>
									{/each}
								{/each}
							</tbody>
						</table>
					{/snippet}
				</ChartCard>
			</div>

			<div class="xl:col-span-3">
				<ChartCard
					title="Net worth"
					subtitle="Month-end balance of {filters.accountIds.length ? 'the selected' : 'all'} accounts"
					{loading}
					empty={summary.net_worth.length > 1 ? null : 'Needs at least two months of history.'}
				>
					{#snippet chart()}<NetWorthLine data={summary!.net_worth} />{/snippet}
					{#snippet table()}
						<table class="w-full text-sm">
							<thead class="text-left text-xs text-stone-500">
								<tr><th class="py-1 font-medium">Date</th><th class="py-1 text-right font-medium">Net worth</th></tr>
							</thead>
							<tbody class="divide-y divide-stone-100 dark:divide-stone-800">
								{#each summary!.net_worth as p (p.date)}
									<tr><td class="num py-1">{p.date}</td><td class="num py-1 text-right">{formatCents(p.value)}</td></tr>
								{/each}
							</tbody>
						</table>
					{/snippet}
				</ChartCard>
			</div>

			<section class="card p-4 xl:col-span-2" aria-label="Top merchants">
				<h2 class="text-sm font-medium">Top merchants</h2>
				<p class="text-xs text-stone-500">By amount spent</p>
				{#if summary.top_merchants.length === 0}
					<p class="py-10 text-center text-sm text-stone-500">No spending in this view.</p>
				{:else}
					<table class={['mt-3 w-full text-sm transition-opacity', loading && 'opacity-50']}>
						<tbody class="divide-y divide-stone-100 dark:divide-stone-800">
							{#each summary.top_merchants as m, i (m.name)}
								<tr>
									<td class="num w-6 py-1.5 text-xs text-stone-400">{i + 1}</td>
									<td class="py-1.5">
										<button class="text-left hover:underline" onclick={() => openMerchant(m.name)}>{m.name}</button>
									</td>
									<td class="py-1.5 text-right text-xs text-stone-500">{m.count}×</td>
									<td class="num py-1.5 text-right">{formatCents(m.total)}</td>
								</tr>
							{/each}
						</tbody>
					</table>
				{/if}
			</section>
		</div>
	{/if}
{/if}

{#if info}
	<p class="mt-10 text-xs text-stone-500">
		Database: <span class="font-mono">{info.db_path}</span>
		{#if info.cipher_version}· encrypted (SQLCipher {info.cipher_version}){/if}
		· schema v{info.schema_version}
	</p>
{/if}
