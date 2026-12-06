<script lang="ts">
	// Frame for every chart: title, optional legend, and a chart ⇄ table toggle so the
	// numbers are always readable without color.
	import type { Snippet } from 'svelte';

	interface Props {
		title: string;
		subtitle?: string;
		legend?: { label: string; color: string }[];
		/** Dim the plot while a new filter's data loads (keeps the old frame visible). */
		loading?: boolean;
		empty?: string | null;
		chart: Snippet;
		table: Snippet;
	}
	let { title, subtitle, legend = [], loading = false, empty = null, chart, table }: Props = $props();
	let showTable = $state(false);
</script>

<section class="card flex flex-col p-4" aria-label={title}>
	<header class="flex items-start justify-between gap-3">
		<div>
			<h2 class="text-sm font-medium">{title}</h2>
			{#if subtitle}<p class="text-xs text-stone-500">{subtitle}</p>{/if}
		</div>
		{#if !empty}
			<button
				class="btn-ghost px-2 py-0.5 text-xs"
				aria-pressed={showTable}
				onclick={() => (showTable = !showTable)}>{showTable ? 'Chart' : 'Table'}</button
			>
		{/if}
	</header>
	{#if legend.length > 1 && !showTable && !empty}
		<ul class="mt-2 flex gap-4 text-xs text-stone-600 dark:text-stone-400">
			{#each legend as item (item.label)}
				<li class="flex items-center gap-1.5">
					<span class="inline-block size-2.5 rounded-sm" style:background={item.color}></span>{item.label}
				</li>
			{/each}
		</ul>
	{/if}
	<div class={['mt-3 flex-1 transition-opacity', loading && 'opacity-50']}>
		{#if empty}
			<p class="py-10 text-center text-sm text-stone-500">{empty}</p>
		{:else if showTable}
			<div class="max-h-80 overflow-auto">{@render table()}</div>
		{:else}
			{@render chart()}
		{/if}
	</div>
</section>
