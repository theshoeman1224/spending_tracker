<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { api } from '#lib/api.ts';
	import { centsToInput, formatCents, parseDollars } from '#lib/money.ts';
	import {
		ACCOUNT_KINDS,
		ACCOUNT_KIND_LABELS,
		isLiability,
		type Account,
		type AccountKind,
		type Institution
	} from '#lib/types.ts';

	let accounts = $state<Account[]>([]);
	let institutions = $state<Institution[]>([]);
	let showArchived = $state(false);
	let loadError = $state<AppError | string | null>(null);

	async function reload() {
		try {
			[accounts, institutions] = await Promise.all([
				api.listAccounts(showArchived),
				api.listInstitutions()
			]);
			loadError = null;
		} catch (e) {
			loadError = toAppError(e);
		}
	}

	$effect(() => {
		void showArchived;
		reload();
	});

	const groups = $derived(
		Object.entries(Object.groupBy(accounts, (a) => a.institution_name ?? 'No institution'))
	);

	// Balances are stored with "positive = into the account", so a liability's balance is
	// negative. The form asks for "amount owed" as a positive number instead.
	const displayBalance = (a: Pick<Account, 'kind' | 'opening_balance'>) =>
		isLiability(a.kind) ? -a.opening_balance : a.opening_balance;
	const currentBalance = (a: Account) =>
		isLiability(a.kind) ? -a.current_balance : a.current_balance;

	// ---- Add / edit form ---------------------------------------------------------------
	let dialog: HTMLDialogElement | undefined = $state();
	let editingId = $state<number | null>(null);
	let form = $state(blankForm());
	let formError = $state<AppError | string | null>(null);
	let saving = $state(false);

	function blankForm() {
		return {
			institution: '',
			name: '',
			kind: 'credit_card' as AccountKind,
			alias: '',
			last4: '',
			balance: '',
			openingDate: ''
		};
	}

	function openNew() {
		editingId = null;
		form = blankForm();
		formError = null;
		dialog?.showModal();
	}

	function openEdit(a: Account) {
		editingId = a.id;
		form = {
			institution: a.institution_name ?? '',
			name: a.name,
			kind: a.kind,
			alias: a.alias ?? '',
			last4: a.last4 ?? '',
			balance: a.opening_balance === 0 ? '' : centsToInput(displayBalance(a)),
			openingDate: a.opening_date ?? ''
		};
		formError = null;
		dialog?.showModal();
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const entered = form.balance.trim() === '' ? 0 : parseDollars(form.balance);
		if (entered === null) {
			formError = 'Balance must be an amount like 1234.56';
			return;
		}
		const input = {
			institution_id: null,
			institution_name: form.institution.trim() || null,
			name: form.name,
			kind: form.kind,
			last4: form.last4.trim() || null,
			alias: form.alias.trim() || null,
			currency: 'USD',
			opening_balance: isLiability(form.kind) ? -entered : entered,
			opening_date: form.openingDate || null
		};
		saving = true;
		try {
			if (editingId === null) await api.createAccount(input);
			else await api.updateAccount(editingId, input);
			dialog?.close();
			await reload();
		} catch (e) {
			formError = toAppError(e);
		} finally {
			saving = false;
		}
	}

	// ---- Archive / delete --------------------------------------------------------------
	let actionError = $state<AppError | string | null>(null);

	async function toggleArchived(a: Account) {
		try {
			await api.setAccountArchived(a.id, !a.archived);
			await reload();
		} catch (e) {
			actionError = toAppError(e);
		}
	}

	async function remove(a: Account) {
		try {
			const n = await api.accountTransactionCount(a.id);
			const detail = n > 0 ? ` and its ${n} transaction${n === 1 ? '' : 's'}` : '';
			if (!confirm(`Permanently delete "${a.name}"${detail}? Archiving keeps the history.`)) return;
			await api.deleteAccount(a.id);
			await reload();
		} catch (e) {
			actionError = toAppError(e);
		}
	}
</script>

<div class="flex items-center justify-between">
	<h1 class="text-xl font-semibold tracking-tight">Accounts</h1>
	<div class="flex items-center gap-4">
		<label class="flex items-center gap-2 text-sm text-stone-600 dark:text-stone-400">
			<input type="checkbox" bind:checked={showArchived} class="accent-emerald-700" />
			Show archived
		</label>
		<button class="btn-primary" onclick={openNew}>Add account</button>
	</div>
</div>

<ErrorNotice error={loadError ?? actionError} class="mt-4" />

{#if accounts.length === 0 && !loadError}
	<p class="mt-8 text-sm text-stone-500">
		No accounts yet. Add your bank accounts, credit cards and loans to get started.
	</p>
{/if}

<div class="mt-6 flex max-w-4xl flex-col gap-6">
	{#each groups as [institution, list] (institution)}
		<section>
			<h2 class="mb-2 text-xs font-semibold tracking-wide text-stone-500 uppercase">
				{institution}
			</h2>
			<div class="card divide-y divide-stone-200 dark:divide-stone-800">
				{#each list ?? [] as a (a.id)}
					<div class={['flex items-center gap-4 px-4 py-3', a.archived && 'opacity-60']}>
						<div class="min-w-0 flex-1">
							<div class="flex items-baseline gap-2">
								<span class="font-medium">{a.alias ?? a.name}</span>
								{#if a.last4}<span class="num text-xs text-stone-500">•••• {a.last4}</span>{/if}
								{#if a.archived}<span class="text-xs text-stone-500">(archived)</span>{/if}
							</div>
							<div class="text-xs text-stone-500">
								{ACCOUNT_KIND_LABELS[a.kind]}{#if a.alias}&nbsp;· {a.name}{/if}
							</div>
						</div>
						<div class="text-right">
							<div class="num text-sm">{formatCents(currentBalance(a))}</div>
							<div class="text-xs text-stone-500">
								{isLiability(a.kind) ? 'owed' : 'balance'} · {a.transaction_count.toLocaleString()} txns{#if a.last_transaction_date}, last {a.last_transaction_date}{/if}
							</div>
						</div>
						<div class="flex gap-1">
							<button class="btn-ghost" onclick={() => openEdit(a)}>Edit</button>
							<button class="btn-ghost" onclick={() => toggleArchived(a)}>
								{a.archived ? 'Unarchive' : 'Archive'}
							</button>
							<button class="btn-ghost text-red-700 dark:text-red-400" onclick={() => remove(a)}>
								Delete
							</button>
						</div>
					</div>
				{/each}
			</div>
		</section>
	{/each}
</div>

<dialog
	bind:this={dialog}
	class="card m-auto w-full max-w-md p-0 text-inherit shadow-xl backdrop:bg-stone-950/40"
>
	<form onsubmit={save} class="flex flex-col gap-4 p-6">
		<h2 class="text-lg font-semibold">{editingId === null ? 'Add account' : 'Edit account'}</h2>

		<div class="grid grid-cols-2 gap-3">
			<div class="col-span-2">
				<label class="label" for="kind">Type</label>
				<select id="kind" class="field" bind:value={form.kind}>
					{#each ACCOUNT_KINDS as k (k)}
						<option value={k}>{ACCOUNT_KIND_LABELS[k]}</option>
					{/each}
				</select>
			</div>
			<div class="col-span-2">
				<label class="label" for="institution">Bank / issuer</label>
				<input
					id="institution"
					class="field"
					list="institutions"
					placeholder="e.g. Chase"
					bind:value={form.institution}
				/>
				<datalist id="institutions">
					{#each institutions as i (i.id)}<option value={i.name}></option>{/each}
				</datalist>
			</div>
			<div class="col-span-2">
				<label class="label" for="name">Account name</label>
				<input
					id="name"
					class="field"
					required
					placeholder="e.g. Sapphire Preferred"
					bind:value={form.name}
				/>
			</div>
			<div>
				<label class="label" for="alias">Nickname (optional)</label>
				<input id="alias" class="field" placeholder="Travel card" bind:value={form.alias} />
			</div>
			<div>
				<label class="label" for="last4">Last 4 digits</label>
				<input
					id="last4"
					class="field num"
					inputmode="numeric"
					maxlength="4"
					pattern={'\\d{4}'}
					title="Exactly 4 digits"
					placeholder="1234"
					bind:value={form.last4}
				/>
			</div>
			<div>
				<label class="label" for="balance">
					{isLiability(form.kind) ? 'Amount owed' : 'Balance'} on the “as of” date
				</label>
				<input
					id="balance"
					class="field num"
					inputmode="decimal"
					placeholder="0.00"
					bind:value={form.balance}
				/>
			</div>
			<div>
				<label class="label" for="opening-date">As of</label>
				<input id="opening-date" class="field" type="date" bind:value={form.openingDate} />
			</div>
		</div>
		<p class="text-xs text-stone-500">
			The balance is your starting point: imported transactions dated after the “as of” date are
			added to it. Only the last 4 digits are stored. Never enter a full card or account number.
		</p>

		<ErrorNotice error={formError} class="" />

		<div class="flex justify-end gap-2">
			<button type="button" class="btn-ghost" onclick={() => dialog?.close()}>Cancel</button>
			<button type="submit" class="btn-primary" disabled={saving}>
				{saving ? 'Saving…' : 'Save'}
			</button>
		</div>
	</form>
</dialog>
