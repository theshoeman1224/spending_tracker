<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { AppError, toAppError } from '#lib/errors.ts';
	import { api, inTauri } from '#lib/api.ts';
	import MultiSelect from '#lib/components/MultiSelect.svelte';
	import { EXPORT_RANGES, exportRange, parseTerms, type ExportRange } from '#lib/export.ts';
	import {
		ACCOUNT_KIND_LABELS,
		REDACTION_LABELS,
		type Account,
		type ExportBundle,
		type ExportRequest,
		type FindingKind,
		type Redaction
	} from '#lib/types.ts';

	const FINDING_LABELS: Record<FindingKind, string> = {
		account_number: 'Looks like a card or account number',
		masked_account: 'Masked account number',
		private_term: 'One of your private terms',
		email: 'Email address',
		phone: 'Phone number'
	};

	let accounts = $state<Account[]>([]);
	let accountIds = $state<number[]>([]);
	let range = $state<ExportRange>('last_12');
	let custom = $state({ from: '', to: '' });
	let termsText = $state('');
	let includeInstitutions = $state(true);
	let embedTransactions = $state(true);

	let bundle = $state<ExportBundle | null>(null);
	/** The request the shown preview was built from. */
	let previewed = $state<string | null>(null);
	let busy = $state(false);
	let error = $state<AppError | string | null>(null);
	let notice = $state<string | null>(null);
	let tab = $state<'changes' | 'report' | 'csv'>('changes');
	let only = $state<Redaction | null>(null);

	const request = $derived<ExportRequest>({
		...exportRange(range, custom),
		account_ids: accountIds,
		options: {
			private_terms: parseTerms(termsText),
			include_institutions: includeInstitutions,
			embed_transactions: embedTransactions
		}
	});
	const key = $derived(JSON.stringify(request));
	const stale = $derived(bundle !== null && previewed !== key);
	const blocked = $derived(!bundle || bundle.findings.length > 0 || stale || busy);

	const accountOptions = $derived(
		accounts.map((a) => ({
			value: a.id,
			label: `${a.alias ?? a.name}${a.archived ? ' (archived)' : ''}`,
			group: ACCOUNT_KIND_LABELS[a.kind]
		}))
	);
	const examples = $derived(
		(bundle?.examples ?? []).filter((e) => !only || e.segments.some((s) => s.redaction === only))
	);

	$effect(() => {
		(async () => {
			try {
				const [accts, opts] = await Promise.all([api.listAccounts(true), api.getExportOptions()]);
				accounts = accts;
				termsText = opts.private_terms.join('\n');
				includeInstitutions = opts.include_institutions;
				embedTransactions = opts.embed_transactions;
				if (inTauri && accts.length) await preview();
			} catch (e) {
				error = toAppError(e);
			}
		})();
	});

	async function preview() {
		busy = true;
		error = null;
		notice = null;
		const sent = key;
		try {
			bundle = await api.exportPreview(JSON.parse(sent));
			previewed = sent;
			only = null;
		} catch (e) {
			error = toAppError(e);
		} finally {
			busy = false;
		}
	}

	async function save() {
		busy = true;
		error = null;
		try {
			const r = await api.exportSave(JSON.parse(previewed!));
			notice = `Saved ${r.report_path} and ${r.csv_path}.`;
		} catch (e) {
			error = toAppError(e);
		} finally {
			busy = false;
		}
	}

	async function copy() {
		if (!bundle) return;
		try {
			await navigator.clipboard.writeText(bundle.report_md);
			notice = 'Report copied. Paste it into the AI chat of your choice.';
		} catch (e) {
			error = new AppError({
				source: 'system',
				code: 'export.clipboard',
				message: 'The report couldn’t be copied to the clipboard.',
				fix: 'Use “Save to Downloads” instead, then open the saved report and copy it from there.',
				detail: String(e)
			});
		}
	}

	const kb = (s: string) => `${Math.max(1, Math.round(new Blob([s]).size / 1024))} KB`;
	const date = (iso: string | null) =>
		iso
			? new Date(`${iso}T00:00:00`).toLocaleDateString(undefined, {
					month: 'short',
					day: 'numeric',
					year: 'numeric'
				})
			: '—';
</script>

<h1 class="text-xl font-semibold tracking-tight">AI export</h1>
<p class="mt-1 max-w-2xl text-sm text-stone-600 dark:text-stone-400">
	A report of your spending to paste into an AI assistant. Amounts stay exact; accounts become
	“Card A” or “Checking B”, and names, account numbers, locations, store and reference numbers are
	removed from descriptions. A leak scan checks the finished text, and nothing can be saved or
	copied while it finds anything. Nothing is sent anywhere by this app.
</p>

<ErrorNotice error={error} class="mt-3" />
{#if notice}
	<p class="mt-3 text-sm break-all text-emerald-800 dark:text-emerald-300" role="status">
		{notice} <button class="ml-2 text-stone-500 underline" onclick={() => (notice = null)}>Dismiss</button>
	</p>
{/if}

<div class="mt-5 grid gap-4 lg:grid-cols-[22rem_1fr]">
	<form
		class="card flex flex-col gap-4 self-start p-4"
		onsubmit={(e) => {
			e.preventDefault();
			preview();
		}}
	>
		<label>
			<span class="label">Period</span>
			<select class="field w-full" bind:value={range}>
				{#each EXPORT_RANGES as [value, label] (value)}
					<option {value}>{label}</option>
				{/each}
			</select>
		</label>
		{#if range === 'custom'}
			<div class="grid grid-cols-2 gap-2">
				<label><span class="label">From</span><input class="field w-full" type="date" bind:value={custom.from} /></label>
				<label><span class="label">To</span><input class="field w-full" type="date" bind:value={custom.to} /></label>
			</div>
		{/if}
		<div>
			<span class="label">Accounts</span>
			<MultiSelect options={accountOptions} bind:selected={accountIds} allLabel="All accounts" noun="accounts" />
		</div>
		<label>
			<span class="label">Private terms</span>
			<textarea
				class="field h-28 w-full font-mono text-xs"
				placeholder={'Your name\nFamily members\nStreet address\nEmployer'}
				bind:value={termsText}
			></textarea>
			<span class="mt-1 block text-xs text-stone-500">
				One per line. Removed wherever they appear, in any order or case, and the leak scan blocks
				any that slip through. Kept in the encrypted database.
			</span>
		</label>
		<label class="flex items-start gap-2 text-sm">
			<input type="checkbox" class="mt-1" bind:checked={includeInstitutions} />
			<span>Show bank names<span class="block text-xs text-stone-500">“Card A (Chase)”: helps with card-specific advice.</span></span>
		</label>
		<label class="flex items-start gap-2 text-sm">
			<input type="checkbox" class="mt-1" bind:checked={embedTransactions} />
			<span
				>Include transactions in the report<span class="block text-xs text-stone-500"
					>One paste has everything. Off: summary only, with the CSV as a separate file.</span
				></span
			>
		</label>
		<button class="btn-primary" disabled={busy || !inTauri}>{busy ? 'Building…' : bundle ? 'Update preview' : 'Preview'}</button>
		{#if !inTauri}<p class="text-xs text-stone-500">Export runs in the desktop app.</p>{/if}
	</form>

	<div class="min-w-0">
		{#if bundle}
			<div class={['grid grid-cols-2 gap-4 xl:grid-cols-4', stale && 'opacity-50']}>
				<div class="card p-4">
					<div class="text-xs text-stone-500">Transactions</div>
					<div class="num mt-1 text-2xl">{bundle.transaction_count.toLocaleString()}</div>
					<div class="mt-1 text-xs text-stone-500">{bundle.account_count} accounts</div>
				</div>
				<div class="card p-4">
					<div class="text-xs text-stone-500">Dates</div>
					<div class="mt-1 text-sm">{date(bundle.first_date)} –<br />{date(bundle.last_date)}</div>
				</div>
				<div class="card p-4">
					<div class="text-xs text-stone-500">Descriptions changed</div>
					<div class="num mt-1 text-2xl">{bundle.changed_descriptions.toLocaleString()}</div>
					<div class="mt-1 text-xs text-stone-500">distinct texts</div>
				</div>
				<div class="card p-4">
					<div class="text-xs text-stone-500">Size</div>
					<div class="num mt-1 text-2xl">{kb(bundle.report_md)}</div>
					<div class="mt-1 text-xs text-stone-500">report{embedTransactions ? '' : ` + ${kb(bundle.transactions_csv)} CSV`}</div>
				</div>
			</div>

			{#if stale}
				<p class="mt-3 text-sm text-amber-800 dark:text-amber-300" role="status">
					Settings changed: update the preview before saving or copying.
				</p>
			{/if}

			{#if bundle.findings.length}
				<div class="card mt-4 border-red-300 p-4 dark:border-red-900" role="alert">
					<h2 class="text-sm font-semibold text-red-800 dark:text-red-300">
						Leak scan: {bundle.findings.length} problem{bundle.findings.length === 1 ? '' : 's'}. Export blocked.
					</h2>
					<p class="mt-1 text-xs text-stone-600 dark:text-stone-400">
						Category, tag and account names are your own words, so only your private terms are
						removed from them. Rename what's flagged, or add it to the private terms.
					</p>
					<ul class="mt-2 space-y-1 text-sm">
						{#each bundle.findings.slice(0, 50) as f, i (i)}
							<li>
								<span class="text-red-800 dark:text-red-300">{FINDING_LABELS[f.kind]}</span>
								<span class="text-xs text-stone-500">({f.file}, line {f.line})</span>
								<code class="block truncate text-xs">{f.context}</code>
							</li>
						{/each}
					</ul>
				</div>
			{:else}
				<p class="mt-4 text-sm text-emerald-800 dark:text-emerald-300">
					✓ Leak scan passed: no card or account numbers, emails, phone numbers or private terms
					found.
				</p>
			{/if}

			<div class="mt-3 flex flex-wrap gap-2">
				<button class="btn-primary" disabled={blocked} onclick={save}>Save to Downloads</button>
				<button class="btn-ghost" disabled={blocked} onclick={copy}>Copy report</button>
			</div>

			<div class="mt-6 flex gap-1 border-b border-stone-200 text-sm dark:border-stone-800" role="tablist">
				{#each [['changes', 'What was removed'], ['report', 'Report'], ['csv', 'Transactions CSV']] as [value, label] (value)}
					<button
						role="tab"
						aria-selected={tab === value}
						class={[
							'-mb-px border-b-2 px-3 py-1.5',
							tab === value ? 'border-emerald-600 font-medium' : 'border-transparent text-stone-500'
						]}
						onclick={() => (tab = value as typeof tab)}>{label}</button
					>
				{/each}
			</div>

			{#if tab === 'changes'}
				{#if bundle.redaction_counts.length}
					<div class="mt-3 flex flex-wrap gap-1.5">
						{#each bundle.redaction_counts as c (c.kind)}
							<button
								class={[
									'rounded-full border px-2 py-0.5 text-xs',
									only === c.kind
										? 'border-emerald-600 bg-emerald-50 dark:bg-emerald-950'
										: 'border-stone-300 dark:border-stone-700'
								]}
								aria-pressed={only === c.kind}
								onclick={() => (only = only === c.kind ? null : c.kind)}
							>
								{REDACTION_LABELS[c.kind]} · {c.transactions.toLocaleString()}
							</button>
						{/each}
					</div>
					<div class="card mt-3 max-h-[32rem] overflow-auto">
						<table class="w-full text-sm">
							<thead class="sticky top-0 border-b border-stone-200 bg-white text-left text-xs text-stone-500 dark:border-stone-800 dark:bg-stone-900">
								<tr>
									<th class="px-3 py-2 font-medium">Bank's text <span class="font-normal">(removed parts struck out)</span></th>
									<th class="px-3 py-2 font-medium">Exported as</th>
									<th class="px-3 py-2 text-right font-medium">Times</th>
								</tr>
							</thead>
							<tbody class="divide-y divide-stone-100 font-mono text-xs dark:divide-stone-800/70">
								{#each examples as e, i (i)}
									<tr>
										<td class="px-3 py-1.5">
											{#each e.segments as s, j (j)}{#if s.redaction}<del
														class="rounded bg-red-100 px-0.5 text-red-900 decoration-red-700/60 dark:bg-red-950 dark:text-red-200"
														title={REDACTION_LABELS[s.redaction]}>{s.text}</del
													>{:else}{s.text}{/if}{/each}
										</td>
										<td class="px-3 py-1.5">{e.result}</td>
										<td class="num px-3 py-1.5 text-right">{e.count}</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
					{#if bundle.changed_descriptions > bundle.examples.length}
						<p class="mt-1 text-xs text-stone-500">
							Showing the {bundle.examples.length} most frequent of {bundle.changed_descriptions.toLocaleString()}.
						</p>
					{/if}
				{:else}
					<p class="mt-3 text-sm text-stone-500">No descriptions needed changes.</p>
				{/if}
			{:else}
				<pre class="card mt-3 max-h-[36rem] overflow-auto p-3 text-xs whitespace-pre-wrap">{tab === 'report'
						? bundle.report_md
						: bundle.transactions_csv}</pre>
			{/if}
		{:else if !busy && inTauri && accounts.length === 0}
			<div class="card max-w-lg p-6 text-sm text-stone-600 dark:text-stone-400">
				Nothing to export yet. <a class="text-emerald-700 underline" href="/import">Import a statement</a> first.
			</div>
		{/if}
	</div>
</div>
