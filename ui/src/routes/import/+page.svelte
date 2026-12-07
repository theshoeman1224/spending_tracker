<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { api } from '#lib/api.ts';
	import { formatCents } from '#lib/money.ts';
	import {
		ACCOUNT_KIND_LABELS,
		TRANSACTION_KIND_LABELS,
		type Account,
		type ColumnMapping,
		type ImportBatch,
		type ImportPreview,
		type ImportProfile,
		type ImportResult
	} from '#lib/types.ts';

	const ACCEPT = '.csv,.tsv,.txt,.xlsx,.xlsm,.xls,.ods,.pdf';
	const PREVIEW_ROWS = 200;

	let accounts = $state<Account[]>([]);
	let history = $state<ImportBatch[]>([]);
	let profiles = $state<ImportProfile[]>([]);
	let error = $state<AppError | string | null>(null);

	let accountId = $state<number | null>(null);
	let file = $state<{ name: string; bytes: Uint8Array } | null>(null);
	let preview = $state<ImportPreview | null>(null);
	let mapping = $state<ColumnMapping | null>(null);
	let busy = $state(false);
	let result = $state<ImportResult | null>(null);
	let showMapping = $state(false);
	let saveProfile = $state(false);
	let profileName = $state('');
	let dragging = $state(false);

	const account = $derived(accounts.find((a) => a.id === accountId) ?? null);
	const pdf = $derived(preview?.pdf ?? null);

	async function refreshLists() {
		try {
			[history, profiles] = await Promise.all([api.listImports(), api.listImportProfiles()]);
		} catch (e) {
			error = toAppError(e);
		}
	}

	$effect(() => {
		api.listAccounts(false).then(
			(a) => {
				accounts = a;
				if (accountId === null && a.length === 1) accountId = a[0].id;
			},
			(e) => (error = toAppError(e))
		);
		refreshLists();
	});

	async function runPreview(withMapping: ColumnMapping | null) {
		if (!file || accountId === null) return;
		busy = true;
		error = null;
		try {
			const p = await api.importPreview({
				accountId,
				fileName: file.name,
				bytes: file.bytes,
				mapping: withMapping
			});
			preview = p;
			mapping = p.mapping ? structuredClone($state.snapshot(p.mapping)) : blankMapping(p.headers);
			if (withMapping === null) {
				showMapping = p.mapping_source !== 'profile' && !p.pdf;
				saveProfile = false;
				profileName = account?.institution_name ?? '';
			}
		} catch (e) {
			error = toAppError(e);
			preview = null;
		} finally {
			busy = false;
		}
	}

	function blankMapping(headers: string[]): ColumnMapping {
		return {
			date: headers[0] ?? '',
			description: headers[1] ?? '',
			amount: { mode: 'single', column: headers[2] ?? '', negate: false },
			external_id: null,
			category: null,
			date_format: null
		};
	}

	async function pickFile(f: File | undefined) {
		if (!f) return;
		result = null;
		file = { name: f.name, bytes: new Uint8Array(await f.arrayBuffer()) };
		await runPreview(null);
	}

	// Re-run the preview whenever the account changes for a loaded file.
	let lastAccount: number | null = null;
	$effect(() => {
		if (accountId !== lastAccount) {
			lastAccount = accountId;
			if (file) runPreview(null);
		}
	});

	function applyMapping() {
		if (mapping) runPreview($state.snapshot(mapping) as ColumnMapping);
	}

	function setAmountMode(mode: 'single' | 'debit_credit') {
		if (!mapping || !preview) return;
		const h = preview.headers;
		mapping.amount =
			mode === 'single'
				? { mode, column: h.find((x) => /amount/i.test(x)) ?? h[0], negate: false }
				: {
						mode,
						debit: h.find((x) => /debit|withdraw/i.test(x)) ?? h[0],
						credit: h.find((x) => /credit|deposit/i.test(x)) ?? h[0]
					};
		applyMapping();
	}

	const newRows = $derived(preview?.rows.filter((r) => !r.duplicate) ?? []);
	const newIn = $derived(newRows.filter((r) => r.amount > 0).reduce((s, r) => s + r.amount, 0));
	const newOut = $derived(newRows.filter((r) => r.amount < 0).reduce((s, r) => s + r.amount, 0));

	async function commit() {
		if (!file || !preview || !mapping || accountId === null) return;
		busy = true;
		error = null;
		try {
			result = await api.importCommit({
				accountId,
				fileName: file.name,
				bytes: file.bytes,
				mapping: $state.snapshot(mapping) as ColumnMapping,
				profileLabel: preview.profile_name,
				saveProfile:
					saveProfile && profileName.trim()
						? { name: profileName.trim(), institution: account?.institution_name ?? null }
						: null
			});
			preview = null;
			file = null;
			await refreshLists();
		} catch (e) {
			error = toAppError(e);
		} finally {
			busy = false;
		}
	}

	function reset() {
		file = null;
		preview = null;
		result = null;
		error = null;
	}

	async function undo(b: ImportBatch) {
		if (
			!confirm(
				`Undo the import of ${b.file_name ?? 'this file'} into ${b.account_label}? ` +
					`This deletes the ${b.rows_remaining} transaction(s) it added.`
			)
		)
			return;
		try {
			await api.undoImport(b.id);
			await refreshLists();
		} catch (e) {
			error = toAppError(e);
		}
	}

	async function deleteProfile(p: ImportProfile) {
		if (!confirm(`Forget the saved layout "${p.name}"?`)) return;
		try {
			await api.deleteImportProfile(p.id);
			await refreshLists();
		} catch (e) {
			error = toAppError(e);
		}
	}

	const sourceNote = $derived.by(() => {
		if (!preview) return '';
		if (preview.pdf) {
			const p = preview.pdf;
			const period =
				p.period_start && p.period_end ? `, ${shortDate(p.period_start)} – ${shortDate(p.period_end)}` : '';
			return `Read as a PDF statement (${p.pages} page${p.pages === 1 ? '' : 's'}${period}).`;
		}
		if (preview.mapping_source === 'profile') return `Recognized as ${preview.profile_name}.`;
		if (preview.mapping_source === 'manual') return 'Using your column mapping.';
		if (preview.mapping) return 'Unfamiliar layout: the columns were guessed. Check the preview below.';
		return "Couldn't work out the columns. Map them below.";
	});
	const formatDate = (iso: string) => new Date(iso).toLocaleString();
	const shortDate = (iso: string) =>
		new Date(`${iso}T00:00:00`).toLocaleDateString(undefined, { month: 'short', day: 'numeric', year: 'numeric' });

	/** How the rows read compare with the statement's own opening → closing balance. */
	const check = $derived.by(() => {
		if (!pdf) return null;
		if (pdf.statement_net === null) return { state: 'unknown' as const };
		const diff = pdf.parsed_net - pdf.statement_net;
		if (diff === 0) return { state: 'match' as const };
		if (pdf.parsed_net === -pdf.statement_net) return { state: 'flipped' as const };
		return { state: 'mismatch' as const, diff };
	});
</script>

<h1 class="text-xl font-semibold tracking-tight">Import statement</h1>
<p class="mt-1 max-w-2xl text-sm text-stone-600 dark:text-stone-400">
	Download a CSV or Excel export, or a PDF statement, from your bank's website and add it here.
	Re-importing a file, or one that overlaps an earlier download, only adds transactions that aren't
	already saved.
</p>

<ErrorNotice error={error} class="mt-4" />

{#if accounts.length === 0}
	<div class="card mt-6 max-w-lg p-6 text-sm">
		Imports attach to an account. <a class="text-emerald-700 underline" href="/accounts">Add an account</a> first.
	</div>
{:else if result}
	<div class="card mt-6 max-w-lg p-6">
		<h2 class="font-medium">Import complete</h2>
		<p class="mt-1 text-sm text-stone-600 dark:text-stone-400">
			Added {result.summary.inserted} transaction{result.summary.inserted === 1 ? '' : 's'}.
			{#if result.summary.duplicates > 0}
				Skipped {result.summary.duplicates} already imported.
			{/if}
			{#if result.saved_profile}
				Saved the layout as “{result.saved_profile.name}”.
			{/if}
		</p>
		<div class="mt-4 flex gap-2">
			<a class="btn-primary" href="/transactions?batch={result.summary.batch_id}">View them</a>
			<button class="btn-ghost" onclick={reset}>Import another file</button>
		</div>
	</div>
{:else}
	<div class="mt-6 grid max-w-3xl gap-4 sm:grid-cols-[16rem_1fr]">
		<div>
			<label class="label" for="account">Into account</label>
			<select id="account" class="field" bind:value={accountId}>
				<option value={null} disabled>Choose an account…</option>
				{#each accounts as a (a.id)}
					<option value={a.id}>
						{a.alias ?? a.name}{a.last4 ? ` ··${a.last4}` : ''} · {ACCOUNT_KIND_LABELS[a.kind]}
					</option>
				{/each}
			</select>
		</div>
		<div>
			<span class="label">Statement file</span>
			<label
				class={[
					'flex cursor-pointer items-center justify-center rounded-md border-2 border-dashed px-4 py-5 text-sm transition-colors',
					dragging
						? 'border-emerald-600 bg-emerald-50 dark:bg-emerald-950/40'
						: 'border-stone-300 hover:border-stone-400 dark:border-stone-700',
					accountId === null && 'pointer-events-none opacity-50'
				]}
				ondragover={(e) => {
					e.preventDefault();
					dragging = true;
				}}
				ondragleave={() => (dragging = false)}
				ondrop={(e) => {
					e.preventDefault();
					dragging = false;
					pickFile(e.dataTransfer?.files[0]);
				}}
			>
				<input
					type="file"
					accept={ACCEPT}
					class="sr-only"
					disabled={accountId === null}
					onchange={(e) => pickFile(e.currentTarget.files?.[0])}
				/>
				{#if file}
					<span><span class="font-medium">{file.name}</span> · choose a different file</span>
				{:else}
					<span>Drop a CSV, Excel or PDF file here, or <span class="text-emerald-700 underline">browse</span></span>
				{/if}
			</label>
		</div>
	</div>

	{#if busy && !preview}<p class="mt-4 text-sm text-stone-500">Reading file…</p>{/if}

	{#if preview && mapping}
		<section class="mt-6 max-w-5xl">
			<div class="flex flex-wrap items-baseline justify-between gap-2">
				<p class="text-sm">
					<span
						class={preview.mapping_source === 'guessed' || !preview.mapping
							? 'text-amber-800 dark:text-amber-300'
							: 'text-stone-700 dark:text-stone-300'}>{sourceNote}</span
					>
				</p>
				{#if pdf && mapping.amount.mode === 'single'}
					<label class="flex items-center gap-2 text-sm">
						<input
							type="checkbox"
							class="accent-emerald-700"
							bind:checked={mapping.amount.negate}
							onchange={applyMapping}
						/>
						Flip signs (money in and out came out reversed)
					</label>
				{:else if !pdf}
					<button class="btn-ghost text-sm" onclick={() => (showMapping = !showMapping)}>
						{showMapping ? 'Hide' : 'Edit'} column mapping
					</button>
				{/if}
			</div>

			{#if pdf && check}
				{#if check.state === 'match'}
					<p class="mt-2 rounded-md bg-emerald-50 p-3 text-sm text-emerald-900 dark:bg-emerald-950/40 dark:text-emerald-200" role="status">
						✓ Checked against the statement: the {preview.rows.length} transactions add up to its change in balance
						({formatCents(pdf.opening_balance ?? 0)} → {formatCents(pdf.closing_balance ?? 0)}).
					</p>
				{:else if check.state === 'flipped'}
					<p class="mt-2 rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950/40 dark:text-amber-200" role="alert">
						⚠ The amounts match the statement's totals but with money in and out reversed. Tick “Flip signs” above.
					</p>
				{:else if check.state === 'mismatch'}
					<p class="mt-2 rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950/40 dark:text-amber-200" role="alert">
						⚠ These rows net to <span class="num">{formatCents(pdf.parsed_net)}</span>, but the statement's balance changed by
						<span class="num">{formatCents(pdf.statement_net ?? 0)}</span> (off by <span class="num">{formatCents(check.diff)}</span>).
						Some lines may have been missed or read with the wrong sign: compare with the statement before importing,
						and fix anything after import on the Transactions page.
					</p>
				{:else}
					<p class="mt-2 text-sm text-stone-600 dark:text-stone-400">
						No opening and closing balance found, so this can't be checked automatically. Compare the totals below
						with the statement.
					</p>
				{/if}
				{#if pdf.year_guessed}
					<p class="mt-2 text-sm text-amber-800 dark:text-amber-300">
						The statement doesn't show a year anywhere, so dates were placed within the last twelve months. Check them.
					</p>
				{/if}
			{/if}

			{#if preview.previous_import}
				<p class="mt-2 rounded-md bg-amber-50 p-3 text-sm text-amber-900 dark:bg-amber-950/40 dark:text-amber-200">
					This exact file was already imported into this account on {formatDate(preview.previous_import.imported_at)}.
					{preview.new_count === 0 ? 'Every row is already saved.' : ''}
				</p>
			{/if}

			{#if showMapping}
				<div class="card mt-3 p-4">
					<div class="grid gap-3 sm:grid-cols-3">
						<div>
							<label class="label" for="m-date">Date column</label>
							<select id="m-date" class="field" bind:value={mapping.date} onchange={applyMapping}>
								{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
							</select>
						</div>
						<div>
							<label class="label" for="m-desc">Description column</label>
							<select id="m-desc" class="field" bind:value={mapping.description} onchange={applyMapping}>
								{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
							</select>
						</div>
						<div>
							<label class="label" for="m-fmt">Date format</label>
							<select id="m-fmt" class="field" bind:value={mapping.date_format} onchange={applyMapping}>
								<option value={null}>Detect automatically{preview.date_format ? ` (${preview.date_format})` : ''}</option>
								{#each preview.date_formats as f (f)}<option value={f}>{f}</option>{/each}
							</select>
						</div>

						<div class="sm:col-span-3">
							<span class="label">Amounts</span>
							<div class="flex flex-wrap items-center gap-4 text-sm">
								<label class="flex items-center gap-1.5">
									<input
										type="radio"
										class="accent-emerald-700"
										checked={mapping.amount.mode === 'single'}
										onchange={() => setAmountMode('single')}
									/> One amount column
								</label>
								<label class="flex items-center gap-1.5">
									<input
										type="radio"
										class="accent-emerald-700"
										checked={mapping.amount.mode === 'debit_credit'}
										onchange={() => setAmountMode('debit_credit')}
									/> Separate money-out / money-in columns
								</label>
								{#if mapping.amount.mode === 'directed'}
									<label class="flex items-center gap-1.5">
										<input type="radio" class="accent-emerald-700" checked /> Amount plus a debit / credit column
									</label>
								{/if}
							</div>
						</div>
						{#if mapping.amount.mode === 'single'}
							<div>
								<label class="label" for="m-amt">Amount column</label>
								<select id="m-amt" class="field" bind:value={mapping.amount.column} onchange={applyMapping}>
									{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
								</select>
							</div>
							<label class="flex items-center gap-2 self-end pb-1.5 text-sm sm:col-span-2">
								<input
									type="checkbox"
									class="accent-emerald-700"
									bind:checked={mapping.amount.negate}
									onchange={applyMapping}
								/>
								Flip signs (this file shows purchases as positive numbers)
							</label>
						{:else if mapping.amount.mode === 'directed'}
							<p class="text-sm text-stone-600 sm:col-span-3 dark:text-stone-400">
								Amounts from “{mapping.amount.column}”; “{mapping.amount.direction}” says which way each one went
								({mapping.amount.inflow.join(', ')} = money in, {mapping.amount.outflow.join(', ')} = money out).
							</p>
						{:else}
							<div>
								<label class="label" for="m-debit">Money-out column</label>
								<select id="m-debit" class="field" bind:value={mapping.amount.debit} onchange={applyMapping}>
									{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
								</select>
							</div>
							<div>
								<label class="label" for="m-credit">Money-in column</label>
								<select id="m-credit" class="field" bind:value={mapping.amount.credit} onchange={applyMapping}>
									{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
								</select>
							</div>
						{/if}
						<div>
							<label class="label" for="m-cat">Bank category (optional)</label>
							<select id="m-cat" class="field" bind:value={mapping.category} onchange={applyMapping}>
								<option value={null}>None</option>
								{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
							</select>
						</div>
						<div>
							<label class="label" for="m-ext">Reference / transaction ID (optional)</label>
							<select id="m-ext" class="field" bind:value={mapping.external_id} onchange={applyMapping}>
								<option value={null}>None</option>
								{#each preview.headers as h (h)}<option value={h}>{h}</option>{/each}
							</select>
						</div>
					</div>

					{#if preview.sample_rows.length}
						<div class="mt-4 overflow-x-auto">
							<div class="label">First rows of the file</div>
							<table class="text-xs">
								<thead>
									<tr>
										{#each preview.headers as h (h)}
											<th class="border border-stone-200 bg-stone-50 px-2 py-1 text-left font-medium whitespace-nowrap dark:border-stone-800 dark:bg-stone-800/50">{h}</th>
										{/each}
									</tr>
								</thead>
								<tbody>
									{#each preview.sample_rows as r, i (i)}
										<tr>
											{#each preview.headers as _, c (c)}
												<td class="num border border-stone-200 px-2 py-1 whitespace-nowrap dark:border-stone-800">{r[c] ?? ''}</td>
											{/each}
										</tr>
									{/each}
								</tbody>
							</table>
						</div>
					{/if}
				</div>
			{/if}

			<div class="mt-4 flex flex-wrap gap-x-6 gap-y-1 text-sm">
				<span><span class="font-medium">{preview.new_count}</span> new</span>
				{#if preview.duplicate_count}<span class="text-stone-500">{preview.duplicate_count} already imported</span>{/if}
				{#if preview.skipped.length}<span class="text-stone-500">{preview.skipped.length} skipped (no date or amount)</span>{/if}
				{#if preview.errors.length}<span class="text-red-700">{preview.errors.length} unreadable</span>{/if}
				{#if newRows.length}
					<span>New in <span class="num text-emerald-700 dark:text-emerald-400">{formatCents(newIn)}</span></span>
					<span>New out <span class="num">{formatCents(newOut)}</span></span>
				{/if}
			</div>
			{#if account?.kind === 'credit_card' && preview.rows.length}
				<p class="mt-1 text-xs text-stone-500">
					Check the signs: card purchases should be negative (money out), payments positive.
				</p>
			{/if}

			{#if preview.errors.length || preview.skipped.length}
				<details class="mt-3 text-sm">
					<summary class="cursor-pointer text-stone-600 dark:text-stone-400">Rows that won't be imported</summary>
					<ul class="mt-2 space-y-1 text-xs">
						{#each [...preview.errors, ...preview.skipped] as issue (issue.line)}
							<li>
									{#if !pdf}<span class="num text-stone-500">Line {issue.line}:</span>{/if}
									{issue.message} · <span class="text-stone-500">{issue.text}</span>
								</li>
						{/each}
					</ul>
				</details>
			{/if}

			{#if preview.rows.length}
				<div class="card mt-3 max-h-96 overflow-auto">
					<table class="w-full text-sm">
						<thead class="sticky top-0 bg-white text-left text-xs text-stone-500 dark:bg-stone-900">
							<tr>
								<th class="px-3 py-2 font-medium">Date</th>
								<th class="px-3 py-2 font-medium">Description</th>
								<th class="px-3 py-2 font-medium">Type</th>
								<th class="px-3 py-2 text-right font-medium">Amount</th>
								<th class="px-3 py-2"></th>
							</tr>
						</thead>
						<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
							{#each preview.rows.slice(0, PREVIEW_ROWS) as r (r.dedupe_hash)}
								<tr class={r.duplicate ? 'text-stone-400' : ''}>
									<td class="num px-3 py-1.5 whitespace-nowrap">{r.posted_date}</td>
									<td class="max-w-md truncate px-3 py-1.5">{r.description}</td>
									<td class="px-3 py-1.5">{TRANSACTION_KIND_LABELS[r.kind]}</td>
									<td class={['num px-3 py-1.5 text-right whitespace-nowrap', !r.duplicate && r.amount > 0 && 'text-emerald-700 dark:text-emerald-400']}>{formatCents(r.amount)}</td>
									<td class="px-3 py-1.5 text-xs whitespace-nowrap">{r.duplicate ? 'already imported' : ''}</td>
								</tr>
							{/each}
						</tbody>
					</table>
					{#if preview.rows.length > PREVIEW_ROWS}
						<p class="p-2 text-center text-xs text-stone-500">…and {preview.rows.length - PREVIEW_ROWS} more</p>
					{/if}
				</div>
			{/if}

			<div class="mt-4 flex flex-wrap items-center gap-4">
				<button class="btn-primary" disabled={busy || preview.new_count === 0} onclick={commit}>
					{busy ? 'Working…' : `Import ${preview.new_count} transaction${preview.new_count === 1 ? '' : 's'}`}
				</button>
				<button class="btn-ghost" onclick={reset}>Cancel</button>
				{#if !pdf && preview.mapping_source !== 'profile' && preview.has_header && preview.rows.length}
					<label class="flex items-center gap-2 text-sm">
						<input type="checkbox" class="accent-emerald-700" bind:checked={saveProfile} />
						Remember this layout as
					</label>
					<input class="field w-48" placeholder="e.g. My credit union" bind:value={profileName} disabled={!saveProfile} />
				{/if}
			</div>
		</section>
	{/if}
{/if}

{#if history.length}
	<section class="mt-10 max-w-5xl">
		<h2 class="text-sm font-semibold">Import history</h2>
		<div class="card mt-2 overflow-x-auto">
			<table class="w-full text-sm">
				<thead class="border-b border-stone-200 text-left text-xs text-stone-500 dark:border-stone-800">
					<tr>
						<th class="px-3 py-2 font-medium">Imported</th>
						<th class="px-3 py-2 font-medium">Account</th>
						<th class="px-3 py-2 font-medium">File</th>
						<th class="px-3 py-2 font-medium">Dates covered</th>
						<th class="px-3 py-2 text-right font-medium">Added</th>
						<th class="px-3 py-2"></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
					{#each history as b (b.id)}
						<tr>
							<td class="px-3 py-2 whitespace-nowrap text-stone-600 dark:text-stone-400">{formatDate(b.imported_at)}</td>
							<td class="px-3 py-2 whitespace-nowrap">{b.account_label}</td>
							<td class="max-w-xs px-3 py-2">
								<div class="truncate">{b.file_name ?? '—'}</div>
								{#if b.profile}<div class="text-xs text-stone-500">{b.profile}</div>{/if}
							</td>
							<td class="num px-3 py-2 whitespace-nowrap text-stone-600 dark:text-stone-400">
								{b.first_date ? `${b.first_date} → ${b.last_date}` : '—'}
							</td>
							<td class="num px-3 py-2 text-right">
								{b.rows_imported}{#if b.rows_remaining !== b.rows_imported}<span class="text-stone-500"> ({b.rows_remaining} left)</span>{/if}
							</td>
							<td class="px-3 py-2 text-right whitespace-nowrap">
								{#if b.rows_remaining > 0}
									<a class="btn-ghost text-xs" href="/transactions?batch={b.id}">View</a>
								{/if}
								<button class="btn-ghost text-xs text-red-700 dark:text-red-400" onclick={() => undo(b)}>Undo</button>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</section>
{/if}

{#if profiles.some((p) => !p.builtin)}
	<section class="mt-8 max-w-5xl">
		<h2 class="text-sm font-semibold">Saved layouts</h2>
		<ul class="mt-2 flex flex-wrap gap-2 text-sm">
			{#each profiles.filter((p) => !p.builtin) as p (p.id)}
				<li class="flex items-center gap-1 rounded-full bg-stone-200/70 py-0.5 pr-1 pl-3 dark:bg-stone-800">
					{p.name}
					<button class="rounded-full px-1.5 text-stone-500 hover:text-red-700" aria-label="Forget {p.name}" onclick={() => deleteProfile(p)}>✕</button>
				</li>
			{/each}
		</ul>
	</section>
{/if}

<p class="mt-8 max-w-3xl text-xs text-stone-500">
	Built-in layouts: {profiles.filter((p) => p.builtin).map((p) => p.name).join(', ') || 'loading…'}. PDF
	statements are read with general rules that fit most US bank and card layouts; scanned (image-only) PDFs
	can't be read.
</p>
