<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { api } from '#lib/api.ts';
	import { formatCents } from '#lib/money.ts';
	import { upcoming } from '#lib/recurring.ts';
	import { CADENCE_LABELS, type Subscription } from '#lib/types.ts';

	let subs = $state<Subscription[]>([]);
	let loaded = $state(false);
	let busy = $state(false);
	let error = $state<AppError | string | null>(null);
	let notice = $state<string | null>(null);

	async function load() {
		try {
			subs = await api.listSubscriptions();
			loaded = true;
		} catch (e) {
			error = toAppError(e);
		}
	}
	$effect(() => {
		load();
	});

	const current = $derived(subs.filter((s) => !s.dismissed && s.status !== 'ended'));
	const ended = $derived(subs.filter((s) => !s.dismissed && s.status === 'ended'));
	const dismissed = $derived(subs.filter((s) => s.dismissed));
	const monthly = $derived(current.reduce((t, s) => t + s.monthly_cost, 0));
	const yearly = $derived(current.reduce((t, s) => t + s.yearly_cost, 0));
	const next30 = $derived(upcoming(current, new Date(), 30));
	const next30Total = $derived(next30.reduce((t, u) => t + u.subscription.amount, 0));

	/** A price change in the last 120 days. */
	function recentChange(s: Subscription) {
		const last = s.price_changes.at(-1);
		if (!last) return null;
		const age = (Date.now() - new Date(last.date).getTime()) / 86_400_000;
		return age <= 120 ? last : null;
	}
	const attention = $derived(current.filter((s) => s.status === 'late' || recentChange(s)).length);

	async function rescan() {
		busy = true;
		error = null;
		try {
			const r = await api.detectSubscriptions();
			notice =
				r.new > 0
					? `Found ${r.found} recurring charges, ${r.new} of them new.`
					: `Found ${r.found} recurring charges; nothing new.`;
			await load();
		} catch (e) {
			error = toAppError(e);
		} finally {
			busy = false;
		}
	}

	async function setDismissed(s: Subscription, value: boolean) {
		try {
			await api.setSubscriptionDismissed(s.id, value);
			await load();
		} catch (e) {
			error = toAppError(e);
		}
	}

	const date = (iso: string) =>
		new Date(`${iso}T00:00:00`).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
	const shortDate = (iso: string) =>
		new Date(`${iso}T00:00:00`).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
</script>

<div class="flex items-baseline justify-between">
	<h1 class="text-xl font-semibold tracking-tight">Subscriptions</h1>
	<button class="btn-ghost" disabled={busy} onclick={rescan}>{busy ? 'Scanning…' : 'Re-scan history'}</button>
</div>
<p class="mt-1 max-w-2xl text-sm text-stone-600 dark:text-stone-400">
	Recurring charges found in your history: the same merchant on a regular schedule (weekly to yearly).
	Re-scans run automatically after each import. Hide anything that isn't really a subscription.
</p>

<ErrorNotice error={error} class="mt-3" />
{#if notice}
	<p class="mt-3 text-sm text-emerald-800 dark:text-emerald-300" role="status">
		{notice} <button class="ml-2 text-stone-500 underline" onclick={() => (notice = null)}>Dismiss</button>
	</p>
{/if}

{#if loaded && subs.length === 0}
	<div class="card mt-6 max-w-lg p-6 text-sm text-stone-600 dark:text-stone-400">
		No recurring charges found yet. Detection needs at least three monthly charges (two for yearly
		ones), so import a few months of statements.
		<a class="text-emerald-700 underline" href="/import">Import a statement</a>.
	</div>
{:else if loaded}
	<div class="mt-5 grid grid-cols-2 gap-4 lg:grid-cols-4">
		<div class="card p-4">
			<div class="text-xs text-stone-500">Per month</div>
			<div class="num mt-1 text-2xl">{formatCents(monthly)}</div>
			<div class="mt-1 text-xs text-stone-500">{current.length} active</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Per year</div>
			<div class="num mt-1 text-2xl">{formatCents(yearly)}</div>
			<div class="mt-1 text-xs text-stone-500">At current prices</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Due in the next 30 days</div>
			<div class="num mt-1 text-2xl">{formatCents(next30Total)}</div>
			<div class="mt-1 text-xs text-stone-500">{next30.length} charges expected</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Needs a look</div>
			<div class="num mt-1 text-2xl">{attention}</div>
			<div class="mt-1 text-xs text-stone-500">Late or recent price change</div>
		</div>
	</div>

	{#if current.length}
		<div class="card mt-4 overflow-x-auto">
			<table class="w-full text-sm">
				<thead class="border-b border-stone-200 text-left text-xs text-stone-500 dark:border-stone-800">
					<tr>
						<th class="px-3 py-2 font-medium">Merchant</th>
						<th class="px-3 py-2 font-medium">How often</th>
						<th class="px-3 py-2 text-right font-medium">Charge</th>
						<th class="px-3 py-2 text-right font-medium">Per month</th>
						<th class="px-3 py-2 font-medium">Next charge</th>
						<th class="px-3 py-2 font-medium">Account</th>
						<th class="w-40 px-3 py-2"><span class="sr-only">Actions</span></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
					{#each current as s (s.id)}
						{@const change = recentChange(s)}
						<tr class="group align-top">
							<td class="px-3 py-2">
								<div class="flex flex-wrap items-center gap-1.5">
									<span class="font-medium">{s.merchant}</span>
									{#if s.is_new}
										<span class="rounded-full bg-stone-200/70 px-1.5 text-[11px] dark:bg-stone-800">New</span>
									{/if}
								</div>
								<div class="text-xs text-stone-500">
									{s.category_name ?? 'Uncategorized'} · since {date(s.first_date)} · {s.charge_count} charges
								</div>
							</td>
							<td class="px-3 py-2 whitespace-nowrap">{CADENCE_LABELS[s.cadence]}</td>
							<td class="px-3 py-2 text-right whitespace-nowrap">
								<span class="num">{formatCents(s.amount)}</span>
								{#if change}
									<div class="text-xs text-amber-800 dark:text-amber-300" title="Price changed on {date(change.date)}">
										{change.to > change.from ? '▲ up' : '▼ down'} from <span class="num">{formatCents(change.from)}</span>
									</div>
								{/if}
							</td>
							<td class="num px-3 py-2 text-right">{formatCents(s.monthly_cost)}</td>
							<td class="px-3 py-2 whitespace-nowrap">
								{#if s.status === 'late'}
									<span class="text-amber-800 dark:text-amber-300" title="Cancelled, moved to another card, or not imported yet?">
										⚠ Late: expected {shortDate(s.next_expected)}
									</span>
								{:else}
									{shortDate(s.next_expected)}
								{/if}
							</td>
							<td class="px-3 py-2 text-stone-600 dark:text-stone-400">{s.account_labels.join(', ')}</td>
							<td class="px-3 py-1.5 text-right whitespace-nowrap">
								<a class="btn-ghost px-1.5 py-0.5 text-xs" href="/transactions?subscription={s.id}">Charges</a>
								<button
									class="btn-ghost px-1.5 py-0.5 text-xs"
									title="Not a subscription: hide it from this list and the Subscriptions filter"
									onclick={() => setDismissed(s, true)}>Hide</button
								>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}

	{#if next30.length}
		<section class="mt-6" aria-labelledby="upcoming-h">
			<h2 id="upcoming-h" class="text-sm font-semibold">Coming up</h2>
			<ul class="card mt-2 divide-y divide-stone-100 text-sm dark:divide-stone-800/70">
				{#each next30 as u (`${u.subscription.id}-${u.date}`)}
					<li class="flex justify-between gap-4 px-3 py-1.5">
						<span><span class="num inline-block w-16 text-stone-500">{shortDate(u.date)}</span>{u.subscription.merchant}</span>
						<span class="num">{formatCents(u.subscription.amount)}</span>
					</li>
				{/each}
			</ul>
		</section>
	{/if}

	{#if ended.length}
		<details class="mt-6">
			<summary class="cursor-pointer text-sm font-semibold">Ended ({ended.length})</summary>
			<p class="mt-1 text-xs text-stone-500">No charge for over two periods: probably cancelled.</p>
			<ul class="card mt-2 divide-y divide-stone-100 text-sm dark:divide-stone-800/70">
				{#each ended as s (s.id)}
					<li class="flex items-center justify-between gap-4 px-3 py-1.5">
						<span>
							{s.merchant}
							<span class="text-xs text-stone-500">
								· {CADENCE_LABELS[s.cadence].toLowerCase()} {formatCents(s.amount)} · last charged {date(s.last_date)}
							</span>
						</span>
						<span class="flex gap-1">
							<a class="btn-ghost px-1.5 py-0.5 text-xs" href="/transactions?subscription={s.id}">Charges</a>
							<button class="btn-ghost px-1.5 py-0.5 text-xs" onclick={() => setDismissed(s, true)}>Hide</button>
						</span>
					</li>
				{/each}
			</ul>
		</details>
	{/if}

	{#if dismissed.length}
		<details class="mt-4">
			<summary class="cursor-pointer text-sm font-semibold">Hidden ({dismissed.length})</summary>
			<ul class="card mt-2 divide-y divide-stone-100 text-sm dark:divide-stone-800/70">
				{#each dismissed as s (s.id)}
					<li class="flex items-center justify-between gap-4 px-3 py-1.5">
						<span>
							{s.merchant}
							<span class="text-xs text-stone-500">· {CADENCE_LABELS[s.cadence].toLowerCase()} {formatCents(s.amount)}</span>
						</span>
						<button class="btn-ghost px-1.5 py-0.5 text-xs" onclick={() => setDismissed(s, false)}>Restore</button>
					</li>
				{/each}
			</ul>
		</details>
	{/if}
{/if}
