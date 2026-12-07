<script lang="ts">
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import { categoryLabel, groupLabel, lookups, refreshLookups } from '#lib/lookups.svelte.ts';
	import { centsToInput, formatCents, parseDollars } from '#lib/money.ts';
	import {
		MATCH_MODES,
		MATCH_MODE_LABELS,
		TRANSACTION_KINDS,
		TRANSACTION_KIND_LABELS,
		type Account,
		type Category,
		type Id,
		type Rule,
		type RuleInput
	} from '#lib/types.ts';

	let rules = $state<Rule[]>([]);
	let accounts = $state<Account[]>([]);
	let error = $state<AppError | string | null>(null);
	let notice = $state<string | null>(null);
	let busy = $state(false);

	async function load() {
		try {
			[rules, accounts] = await Promise.all([api.listRules(), api.listAccounts(true), refreshLookups()]);
		} catch (e) {
			error = toAppError(e);
		}
	}
	$effect(() => {
		load();
	});

	const parents = $derived(lookups.categories.filter((c) => c.parent_id === null));
	const childrenOf = (id: Id) => lookups.categories.filter((c) => c.parent_id === id);

	async function run<T>(fn: () => Promise<T>): Promise<T | undefined> {
		busy = true;
		error = null;
		try {
			return await fn();
		} catch (e) {
			error = toAppError(e);
		} finally {
			busy = false;
		}
	}

	async function reapply() {
		const r = await run(() => api.applyRules());
		if (r)
			notice = `Checked ${r.examined.toLocaleString()} transactions: ${r.updated.toLocaleString()} updated, ${r.transfers_matched} new transfer pairs.`;
	}

	// ---- Rule editor -----------------------------------------------------------------
	interface Draft {
		id: Id | null;
		name: string;
		priority: number;
		enabled: boolean;
		match_text: string;
		match_mode: RuleInput['match_mode'];
		account_id: Id | null;
		direction: '' | 'inflow' | 'outflow';
		min: string;
		max: string;
		set_category_id: Id | null;
		set_kind: RuleInput['set_kind'];
		set_merchant: string;
		add_tag_id: Id | null;
	}
	const blank = (): Draft => ({
		id: null,
		name: '',
		priority: 100,
		enabled: true,
		match_text: '',
		match_mode: 'contains',
		account_id: null,
		direction: '',
		min: '',
		max: '',
		set_category_id: null,
		set_kind: null,
		set_merchant: '',
		add_tag_id: null
	});
	let draft = $state<Draft | null>(null);
	let matchCount = $state<number | null>(null);

	// Opened from a transaction ("always categorize this merchant"): /categories?match=…&category=…
	$effect(() => {
		const match = page.url.searchParams.get('match');
		if (match && !draft) {
			draft = {
				...blank(),
				match_text: match,
				match_mode: 'equals',
				set_category_id: Number(page.url.searchParams.get('category')) || null
			};
		}
	});

	function edit(r: Rule) {
		draft = {
			id: r.id,
			name: r.name ?? '',
			priority: r.priority,
			enabled: r.enabled,
			match_text: r.match_text,
			match_mode: r.match_mode,
			account_id: r.account_id,
			direction: r.direction ?? '',
			min: r.min_amount === null ? '' : centsToInput(r.min_amount),
			max: r.max_amount === null ? '' : centsToInput(r.max_amount),
			set_category_id: r.set_category_id,
			set_kind: r.set_kind,
			set_merchant: r.set_merchant ?? '',
			add_tag_id: r.add_tag_id
		};
	}

	function toInput(d: Draft): RuleInput {
		const amount = (s: string) => {
			const c = parseDollars(s);
			return c === null ? null : Math.abs(c);
		};
		return {
			name: d.name.trim() || null,
			priority: Number(d.priority) || 100,
			enabled: d.enabled,
			match_text: d.match_text,
			match_mode: d.match_mode,
			account_id: d.account_id,
			direction: d.direction || null,
			min_amount: amount(d.min),
			max_amount: amount(d.max),
			set_category_id: d.set_category_id,
			set_kind: d.set_kind,
			set_merchant: d.set_merchant.trim() || null,
			add_tag_id: d.add_tag_id
		};
	}

	// Live "matches N transactions" while editing (debounced).
	let previewTimer: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		if (!draft) return;
		const input = toInput(draft);
		clearTimeout(previewTimer);
		previewTimer = setTimeout(() => {
			if (!input.match_text.trim()) {
				matchCount = null;
				return;
			}
			// The backend counts by conditions only (actions and enabled are ignored).
			api
				.previewRule(input)
				.then((n) => (matchCount = n))
				.catch(() => (matchCount = null));
		}, 300);
	});

	let newTagName = $state('');
	async function saveDraft() {
		if (!draft) return;
		const d = draft;
		const saved = await run(async () => {
			const rule = await api.saveRule(d.id, toInput(d));
			const r = await api.applyRules();
			return { rule, r };
		});
		if (saved) {
			notice = `Rule saved and applied: ${saved.r.updated.toLocaleString()} transactions updated.`;
			draft = null;
			await load();
		}
	}

	async function toggleRule(r: Rule) {
		await run(async () => {
			await api.saveRule(r.id, { ...r, enabled: !r.enabled });
			await api.applyRules();
		});
		await load();
	}

	async function removeRule(r: Rule) {
		if (!confirm(`Delete the rule for “${r.match_text}”? Transactions keep their current category until rules are re-applied.`))
			return;
		await run(() => api.deleteRule(r.id));
		await load();
	}

	function describe(r: Rule): string {
		const parts: string[] = [];
		if (r.set_category_id !== null) parts.push(`category → ${categoryLabel(lookups.categories, r.set_category_id)}`);
		if (r.set_kind) parts.push(`type → ${TRANSACTION_KIND_LABELS[r.set_kind]}`);
		if (r.set_merchant) parts.push(`name → “${r.set_merchant}”`);
		if (r.add_tag_id !== null) parts.push(`tag “${lookups.tags.find((t) => t.id === r.add_tag_id)?.name ?? '?'}”`);
		return parts.join(' · ');
	}
	function conditions(r: Rule): string {
		const parts: string[] = [];
		if (r.account_id !== null) {
			const a = accounts.find((x) => x.id === r.account_id);
			parts.push(`on ${a ? (a.alias ?? a.name) : 'a deleted account'}`);
		}
		if (r.direction) parts.push(r.direction === 'inflow' ? 'money in' : 'money out');
		if (r.min_amount !== null && r.max_amount !== null)
			parts.push(`${formatCents(r.min_amount)}–${formatCents(r.max_amount)}`);
		else if (r.min_amount !== null) parts.push(`≥ ${formatCents(r.min_amount)}`);
		else if (r.max_amount !== null) parts.push(`≤ ${formatCents(r.max_amount)}`);
		return parts.join(', ');
	}

	// ---- Categories ------------------------------------------------------------------
	let renaming = $state<Id | null>(null);
	let renameText = $state('');
	let newChild = $state<Record<Id, string>>({});
	let newGroup = $state('');
	let newGroupIncome = $state(false);

	async function rename(c: Category) {
		const name = renameText.trim();
		renaming = null;
		if (!name || name === c.name) return;
		await run(() => api.updateCategory(c.id, { parent_id: c.parent_id, name, is_income: c.is_income }));
		await refreshLookups();
	}
	async function addChild(p: Category) {
		const name = (newChild[p.id] ?? '').trim();
		if (!name) return;
		if (await run(() => api.createCategory({ parent_id: p.id, name, is_income: p.is_income }))) {
			newChild[p.id] = '';
			await refreshLookups();
		}
	}
	async function addGroup() {
		const name = newGroup.trim();
		if (!name) return;
		if (await run(() => api.createCategory({ parent_id: null, name, is_income: newGroupIncome }))) {
			newGroup = '';
			newGroupIncome = false;
			await refreshLookups();
		}
	}
	async function removeCategory(c: Category) {
		const kids = childrenOf(c.id).length;
		const what = kids ? `“${c.name}” and its ${kids} sub-categories` : `“${c.name}”`;
		if (!confirm(`Delete ${what}? Their transactions become uncategorized; rules that set them lose that action.`))
			return;
		await run(() => api.deleteCategory(c.id));
		await load();
	}

	// ---- Tags ------------------------------------------------------------------------
	async function addTag() {
		const name = newTagName.trim();
		if (!name) return;
		if (await run(() => api.createTag(name))) {
			newTagName = '';
			await refreshLookups();
		}
	}
	async function removeTag(id: Id, name: string) {
		if (!confirm(`Delete the tag “${name}”? It is removed from every transaction.`)) return;
		await run(() => api.deleteTag(id));
		await load();
	}

	const focus = (el: HTMLElement) => el.focus();
</script>

<div class="flex items-baseline justify-between">
	<h1 class="text-xl font-semibold tracking-tight">Categories &amp; rules</h1>
	<div class="flex gap-2">
		<button class="btn-ghost" disabled={busy} onclick={reapply} title="Keeps categories and types you set by hand"
			>Re-apply rules to all</button
		>
		<button class="btn-primary" disabled={busy} onclick={() => (draft = blank())}>New rule</button>
	</div>
</div>
<p class="mt-1 max-w-2xl text-sm text-stone-600 dark:text-stone-400">
	Imports are categorized automatically: your rules first, then a built-in list of well-known merchants, then
	the bank's own category. Anything you set by hand on a transaction is never overwritten.
</p>

<ErrorNotice error={error} class="mt-3" />
{#if notice}
	<p class="mt-3 text-sm text-emerald-800 dark:text-emerald-300" role="status">
		{notice}
		<button class="ml-2 text-stone-500 underline" onclick={() => (notice = null)}>Dismiss</button>
	</p>
{/if}

{#if draft}
	<form
		class="card mt-4 max-w-3xl p-4"
		onsubmit={(e) => {
			e.preventDefault();
			saveDraft();
		}}
	>
		<h2 class="font-medium">{draft.id ? 'Edit rule' : 'New rule'}</h2>

		<fieldset class="mt-3">
			<legend class="label">When the description or merchant name</legend>
			<div class="flex gap-2">
				<select class="field w-40" bind:value={draft.match_mode}>
					{#each MATCH_MODES as m (m)}<option value={m}>{MATCH_MODE_LABELS[m]}</option>{/each}
				</select>
				<input class="field" required placeholder="e.g. NETFLIX" bind:value={draft.match_text} use:focus />
			</div>
			<p class="mt-1 text-xs text-stone-500" aria-live="polite">
				Case is ignored.
				{#if matchCount !== null}Matches <span class="font-medium">{matchCount.toLocaleString()}</span> existing transactions.{/if}
			</p>
		</fieldset>

		<details class="mt-3" open={!!(draft.account_id || draft.direction || draft.min || draft.max)}>
			<summary class="cursor-pointer text-xs font-medium text-stone-600 dark:text-stone-400">More conditions</summary>
			<div class="mt-2 grid grid-cols-2 gap-3 sm:grid-cols-4">
				<label class="col-span-2"
					><span class="label">Account</span>
					<select class="field" bind:value={draft.account_id}>
						<option value={null}>Any account</option>
						{#each accounts as a (a.id)}<option value={a.id}>{a.alias ?? a.name}</option>{/each}
					</select>
				</label>
				<label class="col-span-2"
					><span class="label">Direction</span>
					<select class="field" bind:value={draft.direction}>
						<option value="">In or out</option>
						<option value="outflow">Money out</option>
						<option value="inflow">Money in</option>
					</select>
				</label>
				<label><span class="label">Amount at least</span><input class="field num" inputmode="decimal" placeholder="$" bind:value={draft.min} /></label>
				<label><span class="label">Amount at most</span><input class="field num" inputmode="decimal" placeholder="$" bind:value={draft.max} /></label>
			</div>
		</details>

		<fieldset class="mt-4">
			<legend class="label">Then</legend>
			<div class="grid grid-cols-2 gap-3">
				<label
					><span class="label">Set category</span>
					<select class="field" bind:value={draft.set_category_id}>
						<option value={null}>—</option>
						{#each parents as p (p.id)}
							<optgroup label={groupLabel(p.name)}>
								<option value={p.id}>{p.name} (general)</option>
								{#each childrenOf(p.id) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
							</optgroup>
						{/each}
					</select>
				</label>
				<label
					><span class="label">Set type</span>
					<select class="field" bind:value={draft.set_kind}>
						<option value={null}>—</option>
						{#each TRANSACTION_KINDS as k (k)}<option value={k}>{TRANSACTION_KIND_LABELS[k]}</option>{/each}
					</select>
				</label>
				<label
					><span class="label">Rename to</span>
					<input class="field" placeholder="Display name" bind:value={draft.set_merchant} />
				</label>
				<label
					><span class="label">Add tag</span>
					<select class="field" bind:value={draft.add_tag_id}>
						<option value={null}>—</option>
						{#each lookups.tags as t (t.id)}<option value={t.id}>{t.name}</option>{/each}
					</select>
				</label>
			</div>
		</fieldset>

		<div class="mt-4 flex flex-wrap items-end gap-3">
			<label class="w-60"><span class="label">Rule name (optional)</span><input class="field" bind:value={draft.name} /></label>
			<label class="w-24"
				><span class="label" title="Lower runs first; the first rule to set something wins">Priority</span>
				<input class="field num" type="number" min="0" bind:value={draft.priority} />
			</label>
			<label class="flex items-center gap-1.5 pb-2 text-sm"
				><input type="checkbox" class="accent-emerald-700" bind:checked={draft.enabled} /> Enabled</label
			>
			<div class="ml-auto flex gap-2">
				<button type="button" class="btn-ghost" onclick={() => (draft = null)}>Cancel</button>
				<button class="btn-primary" disabled={busy}>Save &amp; apply</button>
			</div>
		</div>
	</form>
{/if}

<section class="mt-6" aria-labelledby="rules-h">
	<h2 id="rules-h" class="text-sm font-semibold">Rules</h2>
	{#if rules.length === 0}
		<p class="mt-2 text-sm text-stone-500">
			No rules yet. Create one here, or set a category on a transaction and choose “Always”.
		</p>
	{:else}
		<div class="card mt-2 overflow-x-auto">
			<table class="w-full text-sm">
				<thead class="border-b border-stone-200 text-left text-xs text-stone-500 dark:border-stone-800">
					<tr>
						<th class="w-12 px-3 py-2 font-medium">On</th>
						<th class="px-3 py-2 font-medium">When</th>
						<th class="px-3 py-2 font-medium">Then</th>
						<th class="w-16 px-3 py-2 text-right font-medium">Priority</th>
						<th class="w-28 px-3 py-2"><span class="sr-only">Actions</span></th>
					</tr>
				</thead>
				<tbody class="divide-y divide-stone-100 dark:divide-stone-800/70">
					{#each rules as r (r.id)}
						<tr class={[!r.enabled && 'text-stone-400']}>
							<td class="px-3 py-2">
								<input
									type="checkbox"
									class="accent-emerald-700"
									checked={r.enabled}
									disabled={busy}
									onchange={() => toggleRule(r)}
									aria-label="Enabled"
								/>
							</td>
							<td class="px-3 py-2">
								{#if r.name}<div class="font-medium">{r.name}</div>{/if}
								<div>
									{MATCH_MODE_LABELS[r.match_mode]} <span class="font-mono text-xs">“{r.match_text}”</span>
									{#if conditions(r)}<span class="text-stone-500"> · {conditions(r)}</span>{/if}
								</div>
							</td>
							<td class="px-3 py-2">{describe(r)}</td>
							<td class="num px-3 py-2 text-right">{r.priority}</td>
							<td class="px-3 py-2 text-right whitespace-nowrap">
								<button class="btn-ghost px-1.5 py-0.5 text-xs" onclick={() => edit(r)}>Edit</button>
								<button class="btn-ghost px-1.5 py-0.5 text-xs text-red-700 dark:text-red-400" onclick={() => removeRule(r)}
									>Delete</button
								>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
</section>

<div class="mt-8 grid gap-6 lg:grid-cols-3">
	<section class="lg:col-span-2" aria-labelledby="cats-h">
		<h2 id="cats-h" class="text-sm font-semibold">Categories</h2>
		<div class="mt-2 grid gap-3 sm:grid-cols-2">
			{#each parents as p (p.id)}
				<div class="card p-3">
					<div class="group flex items-center justify-between gap-2">
						{#if renaming === p.id}
							<input
								class="field py-0.5 font-medium"
								bind:value={renameText}
								use:focus
								onblur={() => rename(p)}
								onkeydown={(e) => {
									if (e.key === 'Enter') rename(p);
									if (e.key === 'Escape') renaming = null;
								}}
							/>
						{:else}
							<h3 class="font-medium">
								{p.name}
								{#if p.is_income}<span class="ml-1 text-xs font-normal text-stone-500">income</span>{/if}
							</h3>
							<span class="flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
								<button class="btn-ghost px-1.5 py-0 text-xs" onclick={() => ((renaming = p.id), (renameText = p.name))}>Rename</button>
								<button class="btn-ghost px-1.5 py-0 text-xs text-red-700 dark:text-red-400" onclick={() => removeCategory(p)}
									>Delete</button
								>
							</span>
						{/if}
					</div>
					<ul class="mt-1 text-sm">
						{#each childrenOf(p.id) as c (c.id)}
							<li class="group flex items-center justify-between gap-2 py-0.5 pl-2">
								{#if renaming === c.id}
									<input
										class="field py-0.5"
										bind:value={renameText}
										use:focus
										onblur={() => rename(c)}
										onkeydown={(e) => {
											if (e.key === 'Enter') rename(c);
											if (e.key === 'Escape') renaming = null;
										}}
									/>
								{:else}
									<span class="text-stone-700 dark:text-stone-300">{c.name}</span>
									<span class="flex opacity-0 group-focus-within:opacity-100 group-hover:opacity-100">
										<button class="btn-ghost px-1.5 py-0 text-xs" onclick={() => ((renaming = c.id), (renameText = c.name))}
											>Rename</button
										>
										<button
											class="btn-ghost px-1.5 py-0 text-xs text-red-700 dark:text-red-400"
											onclick={() => removeCategory(c)}>Delete</button
										>
									</span>
								{/if}
							</li>
						{/each}
					</ul>
					<form
						class="mt-1 pl-2"
						onsubmit={(e) => {
							e.preventDefault();
							addChild(p);
						}}
					>
						<input
							class="w-full border-b border-transparent bg-transparent py-0.5 text-sm outline-none placeholder:text-stone-400 focus:border-emerald-600"
							placeholder="+ Add sub-category"
							bind:value={newChild[p.id]}
						/>
					</form>
				</div>
			{/each}
			<form
				class="card flex flex-col gap-2 border-dashed p-3"
				onsubmit={(e) => {
					e.preventDefault();
					addGroup();
				}}
			>
				<input class="field" placeholder="New category group" bind:value={newGroup} />
				<label class="flex items-center gap-1.5 text-xs text-stone-600 dark:text-stone-400"
					><input type="checkbox" class="accent-emerald-700" bind:checked={newGroupIncome} /> Income category</label
				>
				<button class="btn-ghost self-start" disabled={!newGroup.trim() || busy}>Add group</button>
			</form>
		</div>
	</section>

	<section aria-labelledby="tags-h">
		<h2 id="tags-h" class="text-sm font-semibold">Tags</h2>
		<p class="mt-1 text-xs text-stone-500">
			Free-form labels that cut across categories, like “vacation 2026” or “reimbursable”.
		</p>
		<ul class="mt-2 flex flex-wrap gap-1.5">
			{#each lookups.tags as t (t.id)}
				<li class="flex items-center gap-1 rounded-full bg-stone-200/70 py-0.5 pr-1 pl-2.5 text-sm dark:bg-stone-800">
					{t.name}
					<button
						class="rounded-full px-1 text-stone-500 hover:bg-stone-300 hover:text-stone-900 dark:hover:bg-stone-700 dark:hover:text-stone-100"
						aria-label="Delete tag {t.name}"
						onclick={() => removeTag(t.id, t.name)}>×</button
					>
				</li>
			{:else}
				<li class="text-sm text-stone-500">No tags yet.</li>
			{/each}
		</ul>
		<form
			class="mt-3 flex gap-2"
			onsubmit={(e) => {
				e.preventDefault();
				addTag();
			}}
		>
			<input class="field" placeholder="New tag" bind:value={newTagName} />
			<button class="btn-ghost" disabled={!newTagName.trim() || busy}>Add</button>
		</form>
	</section>
</div>
