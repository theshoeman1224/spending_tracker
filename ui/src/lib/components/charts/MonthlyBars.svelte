<script lang="ts">
	// Income vs spending per month: grouped columns, one shared axis.
	import { columnPath, compactMoney, monthLabel, niceTicks } from '#lib/chart.ts';
	import { formatCents } from '#lib/money.ts';
	import type { MonthlyFlow } from '#lib/types.ts';
	import Tooltip from './Tooltip.svelte';

	let { data }: { data: MonthlyFlow[] } = $props();

	const HEIGHT = 220;
	const M = { top: 8, right: 8, bottom: 24, left: 48 };
	let width = $state(600);

	const ticks = $derived(niceTicks(0, Math.max(0, ...data.flatMap((d) => [d.income, d.spending]))));
	const yMax = $derived(ticks[ticks.length - 1] || 1);
	const plotW = $derived(Math.max(0, width - M.left - M.right));
	const plotH = HEIGHT - M.top - M.bottom;
	const band = $derived(data.length ? plotW / data.length : plotW);
	// Bars ≤ 24px, 2px surface gap between the pair.
	const barW = $derived(Math.max(2, Math.min(24, (band * 0.7 - 2) / 2)));
	const y = (v: number) => M.top + plotH - (v / yMax) * plotH;
	const groupX = (i: number) => M.left + i * band + band / 2;
	// Thin out month labels so they never collide (~44px each).
	const labelEvery = $derived(Math.max(1, Math.ceil(44 / Math.max(band, 1))));

	let active = $state<number | null>(null);
</script>

<div class="relative" bind:clientWidth={width}>
	<svg
		{width}
		height={HEIGHT}
		role="img"
		aria-label="Monthly income and spending. Use the Table button for exact values."
	>
		{#each ticks as t (t)}
			<line
				x1={M.left}
				x2={width - M.right}
				y1={y(t)}
				y2={y(t)}
				stroke={t === 0 ? 'var(--chart-axis)' : 'var(--chart-grid)'}
				stroke-width="1"
			/>
			<text x={M.left - 6} y={y(t)} dy="0.32em" text-anchor="end" class="fill-[var(--chart-text-2)] text-[11px]"
				>{compactMoney(t)}</text
			>
		{/each}

		{#each data as d, i (d.month)}
			{@const cx = groupX(i)}
			<g
				role="button"
				tabindex="0"
				aria-label="{monthLabel(d.month)}: income {formatCents(d.income)}, spending {formatCents(d.spending)}"
				onmouseenter={() => (active = i)}
				onmouseleave={() => (active = null)}
				onfocus={() => (active = i)}
				onblur={() => (active = null)}
				class="outline-none"
			>
				<!-- Hit target: the whole month band. -->
				<rect
					x={M.left + i * band}
					y={M.top}
					width={band}
					height={plotH}
					fill={active === i ? 'var(--chart-grid)' : 'transparent'}
					opacity="0.5"
				/>
				<path d={columnPath(cx - barW - 1, barW, y(0), y(d.income))} fill="var(--series-1)" />
				<path d={columnPath(cx + 1, barW, y(0), y(d.spending))} fill="var(--series-2)" />
			</g>
			{#if i % labelEvery === 0}
				<text x={cx} y={HEIGHT - 6} text-anchor="middle" class="fill-[var(--chart-text-2)] text-[11px]"
					>{monthLabel(d.month, 'short', i === 0)}</text
				>
			{/if}
		{/each}
	</svg>

	{#if active !== null}
		{@const d = data[active]}
		<Tooltip x={groupX(active)} y={M.top} {width}>
			<div class="font-medium">{monthLabel(d.month)}</div>
			<div class="mt-1 flex items-center justify-between gap-4">
				<span class="flex items-center gap-1.5"
					><span class="inline-block size-2 rounded-sm" style:background="var(--series-1)"></span>Income</span
				>
				<span class="num">{formatCents(d.income)}</span>
			</div>
			<div class="flex items-center justify-between gap-4">
				<span class="flex items-center gap-1.5"
					><span class="inline-block size-2 rounded-sm" style:background="var(--series-2)"></span>Spending</span
				>
				<span class="num">{formatCents(d.spending)}</span>
			</div>
			<div class="mt-1 flex justify-between gap-4 border-t border-stone-200 pt-1 dark:border-stone-700">
				<span>Net</span><span class="num">{formatCents(d.income - d.spending)}</span>
			</div>
		</Tooltip>
	{/if}
</div>
