<script lang="ts">
	import { api } from '#lib/api.ts';
	import { formatCents } from '#lib/money.ts';
	import { ACCOUNT_KIND_LABELS, isLiability, type Account, type AppInfo } from '#lib/types.ts';

	let accounts = $state<Account[]>([]);
	let info = $state<AppInfo | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		Promise.all([api.listAccounts(false), api.appInfo()])
			.then(([a, i]) => {
				accounts = a;
				info = i;
			})
			.catch((e: Error) => (error = e.message));
	});

	// Opening balances only until transactions arrive in milestone 2.
	const assets = $derived(
		accounts.filter((a) => !isLiability(a.kind)).reduce((s, a) => s + a.opening_balance, 0)
	);
	const liabilities = $derived(
		accounts.filter((a) => isLiability(a.kind)).reduce((s, a) => s + a.opening_balance, 0)
	);
	const byKind = $derived(
		Object.entries(Object.groupBy(accounts, (a) => a.kind)).map(([kind, list]) => ({
			kind: kind as Account['kind'],
			count: list?.length ?? 0
		}))
	);
</script>

<h1 class="text-xl font-semibold tracking-tight">Overview</h1>

{#if error}
	<p class="mt-4 text-sm text-red-700">{error}</p>
{:else if accounts.length === 0}
	<div class="card mt-6 max-w-lg p-6">
		<h2 class="font-medium">Start by adding your accounts</h2>
		<p class="mt-1 text-sm text-stone-600 dark:text-stone-400">
			Add each checking account, card and loan you want to track. Statement imports attach to
			these accounts.
		</p>
		<a href="/accounts" class="btn-primary mt-4">Add accounts</a>
	</div>
{:else}
	<div class="mt-6 grid max-w-3xl grid-cols-3 gap-4">
		<div class="card p-4">
			<div class="text-xs text-stone-500">Assets (opening)</div>
			<div class="num mt-1 text-2xl">{formatCents(assets)}</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Owed (opening)</div>
			<div class="num mt-1 text-2xl">{formatCents(-liabilities)}</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Net worth (opening)</div>
			<div class="num mt-1 text-2xl">{formatCents(assets + liabilities)}</div>
		</div>
	</div>
	<p class="mt-2 text-xs text-stone-500">
		Figures use opening balances until statement imports land (milestone 2).
	</p>
	<ul class="mt-6 flex gap-2 text-sm">
		{#each byKind as k (k.kind)}
			<li class="rounded-full bg-stone-200/70 px-3 py-1 dark:bg-stone-800">
				{ACCOUNT_KIND_LABELS[k.kind]} · {k.count}
			</li>
		{/each}
	</ul>
{/if}

{#if info}
	<p class="mt-10 text-xs text-stone-500">
		Database: <span class="font-mono">{info.db_path}</span>
		{#if info.cipher_version}· encrypted (SQLCipher {info.cipher_version}){/if}
		· schema v{info.schema_version}
	</p>
{/if}
