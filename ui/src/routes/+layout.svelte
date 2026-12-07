<script lang="ts">
	import './layout.css';
	import favicon from '#lib/assets/favicon.svg';
	import { page } from '$app/state';
	import { inTauri } from '#lib/api.ts';
	import ErrorNotice from '#lib/components/ErrorNotice.svelte';
	import { toAppError, type AppError } from '#lib/errors.ts';
	import { filters, saveFilters } from '#lib/filters.svelte.ts';
	import { refreshLookups } from '#lib/lookups.svelte.ts';
	import type { LayoutProps } from './$types';

	let { children }: LayoutProps = $props();

	// Persist the global filter whenever any part of it changes.
	$effect(() => {
		JSON.stringify(filters);
		saveFilters();
	});

	// Anything a page didn't catch is still reported, never lost in the console.
	let unexpected = $state<AppError | null>(null);

	// Categories and tags feed the filter bar on every page.
	$effect(() => {
		refreshLookups().catch(() => {});
	});

	// Sections arrive milestone by milestone; later ones are listed so the roadmap is visible.
	const nav: { href?: string; label: string; soon?: string }[] = [
		{ href: '/', label: 'Overview' },
		{ href: '/accounts', label: 'Accounts' },
		{ href: '/transactions', label: 'Transactions' },
		{ href: '/import', label: 'Import' },
		{ href: '/categories', label: 'Categories & rules' },
		{ href: '/subscriptions', label: 'Subscriptions' },
		{ href: '/loans', label: 'Loans' },
		{ href: '/export', label: 'AI export' },
		{ label: 'Bank sync', soon: 'M7' }
	];
</script>

<svelte:window
	onerror={(e) => {
		const ev = e as unknown as ErrorEvent;
		unexpected = toAppError(ev.error ?? ev.message);
	}}
	onunhandledrejection={(e) => (unexpected = toAppError(e.reason))}
/>

{#if unexpected}
	<div class="fixed right-4 bottom-4 z-50 w-[28rem] max-w-[calc(100vw-2rem)] rounded-md bg-white shadow-lg dark:bg-stone-900">
		<ErrorNotice error={unexpected} ondismiss={() => (unexpected = null)} />
	</div>
{/if}

<svelte:head>
	<link rel="icon" href={favicon} />
	<title>Spending Tracker</title>
</svelte:head>

<div class="flex min-h-screen">
	<aside
		class="flex w-52 shrink-0 flex-col border-r border-stone-200 bg-stone-100/60 px-3 py-4 dark:border-stone-800 dark:bg-stone-900/60"
	>
		<div class="mb-6 px-2 text-sm font-semibold tracking-tight">Spending Tracker</div>
		<nav class="flex flex-col gap-0.5 text-sm">
			{#each nav as item (item.label)}
				{#if item.href}
					{@const active =
						item.href === '/' ? page.url.pathname === '/' : page.url.pathname.startsWith(item.href)}
					<a
						href={item.href}
						class={[
							'rounded-md px-2 py-1.5',
							active
								? 'bg-white font-medium shadow-xs dark:bg-stone-800'
								: 'text-stone-700 hover:bg-stone-200/70 dark:text-stone-300 dark:hover:bg-stone-800/70'
						]}
						aria-current={active ? 'page' : undefined}>{item.label}</a
					>
				{:else}
					<span
						class="flex items-center justify-between rounded-md px-2 py-1.5 text-stone-400 dark:text-stone-600"
						title="Planned for milestone {item.soon?.slice(1)}"
					>
						{item.label}
						<span class="text-[10px] tracking-wide uppercase">{item.soon}</span>
					</span>
				{/if}
			{/each}
		</nav>
		{#if !inTauri}
			<div
				class="mt-auto rounded-md border border-amber-300 bg-amber-50 p-2 text-xs text-amber-900 dark:border-amber-800 dark:bg-amber-950 dark:text-amber-200"
			>
				Browser preview: data lives in memory only and is lost on reload.
			</div>
		{/if}
	</aside>
	<main class="min-w-0 flex-1 px-8 py-6">
		{@render children()}
	</main>
</div>
