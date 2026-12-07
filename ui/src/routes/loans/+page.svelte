<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import ChartCard from '#lib/components/charts/ChartCard.svelte';
	import TimeLines from '#lib/components/charts/TimeLines.svelte';
	import { isoDate } from '#lib/filters.ts';
	import { centsToInput, formatCents, parseDollars } from '#lib/money.ts';
	import type { Account, Id, LoanDetail, LoanInput, WhatIf } from '#lib/types.ts';

	let loans = $state<LoanDetail[]>([]);
	let accounts = $state<Account[]>([]);
	let loaded = $state(false);
	let error = $state<AppError | string | null>(null);

	async function load() {
		try {
			[loans, accounts] = await Promise.all([api.listLoans(), api.listAccounts(true)]);
			loaded = true;
		} catch (e) {
			error = toAppError(e);
		}
	}
	$effect(() => {
		load();
	});

	const selectedId = $derived(Number(page.url.searchParams.get('id')) || null);
	const selected = $derived(loans.find((l) => l.loan.id === selectedId) ?? null);
	// Loan accounts that don't have terms yet can be picked when adding a loan.
	const freeLoanAccounts = $derived(
		accounts.filter((a) => a.kind === 'loan' && !loans.some((l) => l.loan.account_id === a.id))
	);

	const date = (iso: string) =>
		new Date(`${iso}T00:00:00`).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });
	const monthYear = (iso: string) =>
		new Date(`${iso}T00:00:00`).toLocaleDateString(undefined, { month: 'short', year: 'numeric' });
	const years = (months: number) => {
		const y = Math.floor(months / 12);
		const m = months % 12;
		return [y && `${y} yr`, m && `${m} mo`].filter(Boolean).join(' ') || '0 mo';
	};
	const paidShare = (d: LoanDetail) =>
		Math.min(1, Math.max(0, 1 - d.progress.balance / d.loan.terms.principal));

	// ---- Add / edit form -------------------------------------------------------------
	interface Draft {
		id: Id | null;
		accountId: Id | null;
		accountName: string;
		institution: string;
		principal: string;
		rate: string;
		term: string;
		termUnit: 'years' | 'months';
		firstPayment: string;
		payment: string;
		escrow: string;
		paymentMatch: string;
	}
	let draft = $state<Draft | null>(null);
	let saving = $state(false);
	let formError = $state<AppError | string | null>(null);

	function newDraft() {
		formError = null;
		draft = {
			id: null,
			accountId: null,
			accountName: '',
			institution: '',
			principal: '',
			rate: '',
			term: '30',
			termUnit: 'years',
			firstPayment: '',
			payment: '',
			escrow: '',
			paymentMatch: ''
		};
	}
	function editDraft(d: LoanDetail) {
		formError = null;
		const t = d.loan.terms;
		const wholeYears = t.term_months % 12 === 0;
		draft = {
			id: d.loan.id,
			accountId: d.loan.account_id,
			accountName: d.loan.account_label,
			institution: '',
			principal: centsToInput(t.principal),
			rate: t.annual_rate,
			term: String(wholeYears ? t.term_months / 12 : t.term_months),
			termUnit: wholeYears ? 'years' : 'months',
			firstPayment: t.first_payment_date,
			payment: t.payment === null ? '' : centsToInput(t.payment),
			escrow: t.escrow ? centsToInput(t.escrow) : '',
			paymentMatch: d.loan.payment_match ?? ''
		};
	}

	function toInput(d: Draft): LoanInput | string {
		const principal = parseDollars(d.principal);
		if (principal === null || principal <= 0) return 'Enter the amount borrowed.';
		const rate = d.rate.trim().replace('%', '');
		if (!/^\d+(\.\d+)?$/.test(rate)) return 'Enter the interest rate as a number, like 6.5.';
		const n = Number(d.term);
		if (!Number.isInteger(n) || n <= 0) return 'Enter the term as a whole number.';
		if (!d.firstPayment) return 'Enter the date of the first payment.';
		const payment = d.payment.trim() ? parseDollars(d.payment) : null;
		if (d.payment.trim() && (payment === null || payment <= 0)) return 'The monthly payment must be an amount.';
		const escrow = d.escrow.trim() ? parseDollars(d.escrow) : 0;
		if (escrow === null || escrow < 0) return 'Escrow must be an amount.';
		if (d.id === null && d.accountId === null && !d.accountName.trim()) return 'Give the loan a name.';
		return {
			account_id: d.accountId,
			account_name: d.accountId === null ? d.accountName.trim() : null,
			institution_name: d.institution.trim() || null,
			terms: {
				principal,
				annual_rate: rate,
				term_months: d.termUnit === 'years' ? n * 12 : n,
				first_payment_date: d.firstPayment,
				payment,
				escrow
			},
			payment_match: d.paymentMatch.trim() || null
		};
	}

	async function save() {
		if (!draft) return;
		const input = toInput(draft);
		if (typeof input === 'string') {
			formError = input;
			return;
		}
		saving = true;
		formError = null;
		try {
			const loan = draft.id === null ? await api.createLoan(input) : await api.updateLoan(draft.id, input);
			draft = null;
			await load();
			goto(`/loans?id=${loan.id}`);
		} catch (e) {
			formError = toAppError(e);
		} finally {
			saving = false;
		}
	}

	async function remove(d: LoanDetail) {
		if (
			!confirm(
				`Remove the loan terms for “${d.loan.account_label}”? The account and its transactions stay; delete the account on Accounts if you want it gone too.`
			)
		)
			return;
		try {
			await api.deleteLoan(d.loan.id);
			await load();
			goto('/loans');
		} catch (e) {
			error = toAppError(e);
		}
	}

	// ---- What-if ---------------------------------------------------------------------
	let extraMonthly = $state('');
	let lumpSum = $state('');
	let whatIf = $state<WhatIf | null>(null);
	let whatIfError = $state<AppError | string | null>(null);
	let timer: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		const id = selected?.loan.id;
		const extra = Math.max(0, parseDollars(extraMonthly) ?? 0);
		const lump = Math.max(0, parseDollars(lumpSum) ?? 0);
		clearTimeout(timer);
		if (!id || (extra === 0 && lump === 0)) {
			whatIf = null;
			return;
		}
		timer = setTimeout(() => {
			api.loanWhatIf(id, extra, lump).then(
				(w) => ((whatIf = w), (whatIfError = null)),
				(e) => (whatIfError = toAppError(e))
			);
		}, 250);
	});

	// ---- Chart data ------------------------------------------------------------------
	function chartSeries(d: LoanDetail) {
		const origination = shiftMonth(d.loan.terms.first_payment_date, -1);
		const start = { date: origination, value: d.loan.terms.principal };
		return [
			{
				label: 'Scheduled',
				color: 'var(--series-1)',
				points: [start, ...d.progress.schedule.map((r) => ({ date: r.date, value: r.balance }))]
			},
			{
				label: 'Actual',
				color: 'var(--series-2)',
				points: [start, ...d.progress.payments.map((p) => ({ date: p.date, value: p.balance_after }))]
			}
		];
	}
	function shiftMonth(iso: string, n: number): string {
		const [y, m, day] = iso.split('-').map(Number);
		const target = new Date(y, m - 1 + n, 1);
		const last = new Date(target.getFullYear(), target.getMonth() + 1, 0).getDate();
		target.setDate(Math.min(day, last));
		return `${target.getFullYear()}-${String(target.getMonth() + 1).padStart(2, '0')}-${String(target.getDate()).padStart(2, '0')}`;
	}
	const scheduledAt = (d: LoanDetail, iso: string) =>
		d.progress.schedule.filter((r) => r.date <= iso).at(-1)?.balance ?? d.loan.terms.principal;
	const today = isoDate(new Date());
</script>

<div class="flex items-baseline justify-between">
	<h1 class="text-xl font-semibold tracking-tight">
		{#if selected}
			<a href="/loans" class="text-stone-500 hover:text-stone-900 dark:hover:text-stone-100">Loans</a>
			<span class="text-stone-400">/</span> {selected.loan.account_label}
		{:else}
			Loans
		{/if}
	</h1>
	{#if !draft}
		{#if selected}
			<div class="flex gap-2">
				<button class="btn-ghost" onclick={() => editDraft(selected)}>Edit terms</button>
				<button class="btn-ghost text-red-700 dark:text-red-400" onclick={() => remove(selected)}>Remove</button>
			</div>
		{:else}
			<button class="btn-primary" onclick={newDraft}>Add a loan</button>
		{/if}
	{/if}
</div>

<ErrorNotice error={error} class="mt-3" />

{#if draft}
	<form
		class="card mt-4 max-w-3xl p-4"
		onsubmit={(e) => {
			e.preventDefault();
			save();
		}}
	>
		<h2 class="font-medium">{draft.id === null ? 'Add a loan' : 'Edit loan terms'}</h2>
		<p class="mt-1 text-xs text-stone-500">
			From your loan paperwork or the lender's website. Payments are matched from your transactions to
			show interest paid and where you stand against the schedule.
		</p>

		{#if draft.id === null}
			<div class="mt-4 grid grid-cols-2 gap-3">
				{#if freeLoanAccounts.length}
					<label class="col-span-2"
						><span class="label">Account</span>
						<select class="field" bind:value={draft.accountId}>
							<option value={null}>Create a new loan account</option>
							{#each freeLoanAccounts as a (a.id)}<option value={a.id}>{a.alias ?? a.name}</option>{/each}
						</select>
					</label>
				{/if}
				{#if draft.accountId === null}
					<label><span class="label">Name</span><input class="field" placeholder="e.g. Mortgage, Car loan" bind:value={draft.accountName} /></label>
					<label><span class="label">Lender (optional)</span><input class="field" bind:value={draft.institution} /></label>
				{/if}
			</div>
		{/if}

		<div class="mt-3 grid grid-cols-2 gap-3 sm:grid-cols-4">
			<label class="col-span-2 sm:col-span-1"
				><span class="label">Amount borrowed</span><input class="field num" inputmode="decimal" placeholder="$" bind:value={draft.principal} /></label
			>
			<label
				><span class="label">Interest rate (APR %)</span><input class="field num" inputmode="decimal" placeholder="6.5" bind:value={draft.rate} /></label
			>
			<div>
				<span class="label">Term</span>
				<div class="flex gap-1">
					<input class="field num w-16" inputmode="numeric" aria-label="Term length" bind:value={draft.term} />
					<select class="field w-auto" aria-label="Term unit" bind:value={draft.termUnit}>
						<option value="years">years</option>
						<option value="months">months</option>
					</select>
				</div>
			</div>
			<label><span class="label">First payment due</span><input type="date" class="field" bind:value={draft.firstPayment} /></label>
			<label
				><span class="label">Monthly payment (optional)</span>
				<input class="field num" inputmode="decimal" placeholder="Calculated" bind:value={draft.payment} />
			</label>
			<label
				><span class="label">Escrow per month (optional)</span>
				<input class="field num" inputmode="decimal" placeholder="$0" bind:value={draft.escrow} />
			</label>
			<label class="col-span-2"
				><span class="label">Payments from other accounts contain</span>
				<input class="field" placeholder="e.g. ROCKET MORTGAGE" bind:value={draft.paymentMatch} />
			</label>
		</div>
		<p class="mt-1 text-xs text-stone-500">
			Monthly payment means principal + interest only; leave it blank to use the standard amount for the
			term. For the matching text, copy a word or two from how the payment appears in your checking account.
			Payments recorded in the loan account itself (from imported loan statements) are always used.
		</p>
		<ErrorNotice error={formError} class="mt-3" />
		<div class="mt-4 flex justify-end gap-2">
			<button type="button" class="btn-ghost" onclick={() => (draft = null)}>Cancel</button>
			<button class="btn-primary" disabled={saving}>{draft.id === null ? 'Add loan' : 'Save'}</button>
		</div>
	</form>
{/if}

{#if loaded && loans.length === 0 && !draft}
	<div class="card mt-6 max-w-lg p-6 text-sm text-stone-600 dark:text-stone-400">
		Track mortgages, car and student loans: interest paid, how far ahead or behind schedule you are, and
		what extra payments would save.
		<div><button class="btn-primary mt-4" onclick={newDraft}>Add a loan</button></div>
	</div>
{/if}

{#if !selected && loans.length}
	<div class="mt-5 grid gap-4 md:grid-cols-2 xl:grid-cols-3">
		{#each loans as d (d.loan.id)}
			{@const share = paidShare(d)}
			<a href="/loans?id={d.loan.id}" class="card block p-4 hover:border-stone-400 dark:hover:border-stone-600">
				<div class="flex items-baseline justify-between gap-2">
					<h2 class="font-medium">{d.loan.account_label}</h2>
					<span class="text-xs text-stone-500">{d.loan.terms.annual_rate}% · {years(d.loan.terms.term_months)}</span>
				</div>
				<div class="num mt-2 text-2xl">{formatCents(d.progress.balance)}</div>
				<div class="text-xs text-stone-500">owed of {formatCents(d.loan.terms.principal)}</div>
				<div
					class="mt-3 h-2 overflow-hidden rounded-full bg-[var(--chart-grid)]"
					role="meter"
					aria-valuemin={0}
					aria-valuemax={100}
					aria-valuenow={Math.round(share * 100)}
					aria-label="Share of principal paid"
				>
					<div class="h-full rounded-full bg-[var(--series-1)]" style:width="{share * 100}%"></div>
				</div>
				<div class="mt-1 flex justify-between text-xs text-stone-500">
					<span>{Math.round(share * 100)}% paid off</span>
					<span>{d.progress.payoff ? `Paid off ${monthYear(d.progress.payoff.payoff_date)}` : 'Paid off'}</span>
				</div>
				<div class="mt-3 text-sm">
					{formatCents(d.progress.total_payment)}/month{#if d.progress.next_due}
						· next due {date(d.progress.next_due)}{/if}
				</div>
			</a>
		{/each}
	</div>
{/if}

{#if selected && !draft}
	{@const d = selected}
	{@const p = d.progress}
	{@const diff = p.scheduled_balance - p.balance}
	<p class="mt-1 text-sm text-stone-600 dark:text-stone-400">
		{formatCents(d.loan.terms.principal)} at {d.loan.terms.annual_rate}% over {years(d.loan.terms.term_months)} ·
		{formatCents(p.payment_pi)} principal &amp; interest{#if d.loan.terms.escrow}
			+ {formatCents(d.loan.terms.escrow)} escrow{/if} per month
	</p>

	{#if !d.loan.has_statements && !d.loan.payment_match}
		<p class="mt-3 rounded-md border border-amber-300 bg-amber-50 p-3 text-sm text-amber-900 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-200">
			⚠ No payments can be found yet. Use <button class="underline" onclick={() => editDraft(d)}>Edit terms</button>
			to add text that matches the payment in your checking account, or import the loan's own statements.
		</p>
	{/if}

	<div class="mt-5 grid grid-cols-2 gap-4 lg:grid-cols-4">
		<div class="card p-4">
			<div class="text-xs text-stone-500">Balance owed</div>
			<div class="num mt-1 text-2xl">{formatCents(p.balance)}</div>
			<div class="mt-1 text-xs text-stone-500">
				{d.loan.has_statements ? 'Split estimated; balance from statements' : 'Estimated from terms and payments'}
			</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Paid off by</div>
			<div class="num mt-1 text-2xl">{p.payoff ? monthYear(p.payoff.payoff_date) : '—'}</div>
			<div class="mt-1 text-xs text-stone-500">
				{p.payoff ? `${years(p.payoff.months)} left at the scheduled payment` : 'No balance left'}
			</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Interest paid</div>
			<div class="num mt-1 text-2xl">{formatCents(p.interest_paid)}</div>
			<div class="mt-1 text-xs text-stone-500">
				<span class="num">{formatCents(p.interest_paid_this_year)}</span> this year ·
				<span class="num">{formatCents(p.payoff?.total_interest ?? 0)}</span> still to come
			</div>
		</div>
		<div class="card p-4">
			<div class="text-xs text-stone-500">Against the schedule</div>
			<div class="num mt-1 text-2xl">
				{Math.abs(diff) < 100 ? 'On track' : diff > 0 ? 'Ahead' : 'Behind'}
			</div>
			<div class="mt-1 text-xs text-stone-500">
				{#if Math.abs(diff) >= 100}<span class="num">{formatCents(Math.abs(diff))}</span>
					{diff > 0 ? 'less' : 'more'} owed than planned ·
				{/if}
				{p.payments_made} of {p.payments_due} payments
			</div>
		</div>
	</div>

	<div class="mt-4 grid gap-4 xl:grid-cols-5">
		<div class="xl:col-span-3">
			<ChartCard
				title="Balance owed"
				subtitle="The original schedule against your actual payments"
				legend={[
					{ label: 'Scheduled', color: 'var(--series-1)' },
					{ label: 'Actual', color: 'var(--series-2)' }
				]}
			>
				{#snippet chart()}<TimeLines series={chartSeries(d)} />{/snippet}
				{#snippet table()}
					<table class="w-full text-sm">
						<thead class="text-left text-xs text-stone-500">
							<tr
								><th class="py-1 font-medium">Payment date</th><th class="py-1 text-right font-medium">Actual</th><th
									class="py-1 text-right font-medium">Scheduled</th
								></tr
							>
						</thead>
						<tbody class="divide-y divide-stone-100 dark:divide-stone-800">
							{#each p.payments as pay (pay.transaction_id)}
								<tr>
									<td class="num py-1">{pay.date}</td>
									<td class="num py-1 text-right">{formatCents(pay.balance_after)}</td>
									<td class="num py-1 text-right">{formatCents(scheduledAt(d, pay.date))}</td>
								</tr>
							{:else}
								<tr><td colspan="3" class="py-2 text-stone-500">No payments found yet.</td></tr>
							{/each}
						</tbody>
					</table>
				{/snippet}
			</ChartCard>
		</div>

		<section class="card p-4 xl:col-span-2" aria-labelledby="whatif-h">
			<h2 id="whatif-h" class="text-sm font-medium">What if you paid more?</h2>
			<p class="text-xs text-stone-500">Extra goes straight to principal.</p>
			<div class="mt-3 grid grid-cols-2 gap-3">
				<label><span class="label">Extra each month</span><input class="field num" inputmode="decimal" placeholder="$0" bind:value={extraMonthly} /></label>
				<label><span class="label">One-time payment now</span><input class="field num" inputmode="decimal" placeholder="$0" bind:value={lumpSum} /></label>
			</div>
			<div class="mt-4 text-sm" aria-live="polite">
				{#if whatIfError}
					<ErrorNotice error={whatIfError} />
				{:else if whatIf}
					{#if whatIf.scenario}
						<p>
							Paid off <span class="font-medium">{monthYear(whatIf.scenario.payoff_date)}</span>
							{#if whatIf.months_saved > 0}({years(whatIf.months_saved)} sooner){/if}
						</p>
					{:else}
						<p class="font-medium">That pays the loan off.</p>
					{/if}
					<p>
						Saves <span class="num font-medium">{formatCents(whatIf.interest_saved)}</span> in interest
					</p>
				{:else}
					<p class="text-stone-500">Enter an amount to see the payoff date and interest saved.</p>
				{/if}
			</div>
		</section>
	</div>

	<section class="mt-6" aria-labelledby="payments-h">
		<h2 id="payments-h" class="text-sm font-semibold">Payments</h2>
		<p class="text-xs text-stone-500">
			Interest and principal are worked out from your terms{#if d.loan.payment_match}; payments from other
				accounts match “{d.loan.payment_match}”{/if}.
		</p>
		{#if p.payments.length}
			<div class="card mt-2 max-h-96 overflow-auto">
				<table class="w-full text-sm">
					<thead class="sticky top-0 border-b border-stone-200 bg-white text-left text-xs text-stone-500 dark:border-stone-800 dark:bg-stone-900">
						<tr>
							<th class="px-3 py-2 font-medium">Date</th>
							<th class="px-3 py-2 text-right font-medium">Paid</th>
							<th class="px-3 py-2 text-right font-medium">Interest</th>
							<th class="px-3 py-2 text-right font-medium">Principal</th>
							<th class="px-3 py-2 text-right font-medium">Escrow</th>
							<th class="px-3 py-2 text-right font-medium">Balance after</th>
						</tr>
					</thead>
					<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
						{#each [...p.payments].reverse() as pay (pay.transaction_id)}
							<tr>
								<td class="num px-3 py-1.5">{pay.date}</td>
								<td class="num px-3 py-1.5 text-right">{formatCents(pay.amount)}</td>
								<td class="num px-3 py-1.5 text-right">{formatCents(pay.interest)}</td>
								<td class="num px-3 py-1.5 text-right">{formatCents(pay.principal)}</td>
								<td class="num px-3 py-1.5 text-right">{formatCents(pay.escrow)}</td>
								<td class="num px-3 py-1.5 text-right">{formatCents(pay.balance_after)}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{:else}
			<p class="mt-2 text-sm text-stone-500">None found yet.</p>
		{/if}
	</section>

	<details class="mt-6">
		<summary class="cursor-pointer text-sm font-semibold">
			Original schedule ({p.schedule.length} payments · {formatCents(p.original_interest)} total interest)
		</summary>
		<div class="card mt-2 max-h-[32rem] overflow-auto">
			<table class="w-full text-sm">
				<thead class="sticky top-0 border-b border-stone-200 bg-white text-left text-xs text-stone-500 dark:border-stone-800 dark:bg-stone-900">
					<tr>
						<th class="px-3 py-2 font-medium">#</th>
						<th class="px-3 py-2 font-medium">Due</th>
						<th class="px-3 py-2 text-right font-medium">Payment</th>
						<th class="px-3 py-2 text-right font-medium">Interest</th>
						<th class="px-3 py-2 text-right font-medium">Principal</th>
						<th class="px-3 py-2 text-right font-medium">Balance</th>
					</tr>
				</thead>
				<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
					{#each p.schedule as r (r.number)}
						<tr class={[r.date <= today ? 'text-stone-500' : '', p.next_due === r.date && 'bg-emerald-50 dark:bg-emerald-950/40']}>
							<td class="num px-3 py-1">{r.number}</td>
							<td class="num px-3 py-1">{r.date}</td>
							<td class="num px-3 py-1 text-right">{formatCents(r.payment)}</td>
							<td class="num px-3 py-1 text-right">{formatCents(r.interest)}</td>
							<td class="num px-3 py-1 text-right">{formatCents(r.principal)}</td>
							<td class="num px-3 py-1 text-right">{formatCents(r.balance)}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</details>
{/if}
