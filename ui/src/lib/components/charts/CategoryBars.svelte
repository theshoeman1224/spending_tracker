<script lang="ts">
	// Spending by category: ranked horizontal bars in one hue. Each row opens the
	// matching transactions.
	import { barPath } from '#lib/chart.ts';
	import { formatCents } from '#lib/money.ts';
	import type { CategoryTotal } from '#lib/types.ts';

	let { data, total, onselect }: { data: CategoryTotal[]; total: number; onselect: (c: CategoryTotal) => void } =
		$props();

	const ROW = 30;
	const BAR = 16;
	let width = $state(400);
	const max = $derived(Math.max(1, ...data.map((d) => d.total)));
	const pct = (v: number) => (total > 0 ? `${Math.round((v / total) * 100)}%` : '');
</script>

<ul class="flex flex-col" bind:clientWidth={width}>
	{#each data as c (c.id ?? 'none')}
		{@const w = (c.total / max) * width}
		<li>
			<button
				class="group w-full rounded text-left hover:bg-stone-100 focus-visible:bg-stone-100 dark:hover:bg-stone-800/60 dark:focus-visible:bg-stone-800/60"
				style:height="{ROW + 14}px"
				onclick={() => onselect(c)}
				title={c.children.length
					? c.children.map((ch) => `${ch.name}: ${formatCents(ch.total)}`).join('\n')
					: undefined}
			>
				<span class="flex items-baseline justify-between gap-2 px-0.5 text-xs">
					<span class={['truncate', c.id === null && 'text-stone-500 italic']}>{c.name}</span>
					<span class="shrink-0"
						><span class="num">{formatCents(c.total)}</span>
						<span class="ml-1 text-stone-500">{pct(c.total)}</span></span
					>
				</span>
				<svg {width} height={BAR + 4} aria-hidden="true" class="block">
					<path d={barPath(0, Math.max(2, w), 2, BAR)} fill="var(--series-1)" />
				</svg>
			</button>
		</li>
	{/each}
</ul>
