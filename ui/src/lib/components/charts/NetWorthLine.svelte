<script lang="ts">
	// Month-end net worth: a 2px line over a light area wash, with a crosshair tooltip.
	import { compactMoney, monthLabel, niceTicks } from '#lib/chart.ts';
	import { formatCents } from '#lib/money.ts';
	import type { BalancePoint } from '#lib/types.ts';
	import Tooltip from './Tooltip.svelte';

	let { data }: { data: BalancePoint[] } = $props();

	const HEIGHT = 200;
	const M = { top: 10, right: 12, bottom: 24, left: 52 };
	let width = $state(600);

	const values = $derived(data.map((d) => d.value));
	const ticks = $derived(niceTicks(Math.min(...values), Math.max(...values)));
	const yMin = $derived(ticks[0]);
	const yMax = $derived(ticks[ticks.length - 1] === yMin ? yMin + 1 : ticks[ticks.length - 1]);
	const plotW = $derived(Math.max(0, width - M.left - M.right));
	const plotH = HEIGHT - M.top - M.bottom;
	const x = (i: number) => M.left + (data.length > 1 ? (i / (data.length - 1)) * plotW : plotW / 2);
	const y = (v: number) => M.top + plotH - ((v - yMin) / (yMax - yMin)) * plotH;

	const line = $derived(data.map((d, i) => `${i ? 'L' : 'M'}${x(i)},${y(d.value)}`).join(''));
	const area = $derived(
		data.length ? `${line}L${x(data.length - 1)},${y(Math.max(0, yMin))}L${x(0)},${y(Math.max(0, yMin))}Z` : ''
	);
	const labelEvery = $derived(Math.max(1, Math.ceil(56 / Math.max(plotW / Math.max(1, data.length - 1), 1))));

	let active = $state<number | null>(null);
	function onmove(e: PointerEvent) {
		const rect = (e.currentTarget as SVGElement).getBoundingClientRect();
		const px = e.clientX - rect.left - M.left;
		const i = data.length > 1 ? Math.round((px / plotW) * (data.length - 1)) : 0;
		active = Math.min(data.length - 1, Math.max(0, i));
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'ArrowRight') active = Math.min(data.length - 1, (active ?? -1) + 1);
		else if (e.key === 'ArrowLeft') active = Math.max(0, (active ?? data.length) - 1);
		else return;
		e.preventDefault();
	}
</script>

<div class="relative" bind:clientWidth={width}>
	<!-- Focusable so keyboard users can step months with arrow keys; the Table view is the full alternative. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<svg
		{width}
		height={HEIGHT}
		role="img"
		tabindex="0"
		aria-label="Net worth by month. Arrow keys step through months; the Table button lists values."
		onpointermove={onmove}
		onpointerleave={() => (active = null)}
		onfocus={() => (active ??= data.length - 1)}
		onblur={() => (active = null)}
		{onkeydown}
		class="outline-none focus-visible:ring-2 focus-visible:ring-emerald-600/30"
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
		<path d={area} fill="var(--series-1)" opacity="0.1" />
		<path d={line} fill="none" stroke="var(--series-1)" stroke-width="2" stroke-linejoin="round" />
		{#each data as d, i (d.date)}
			{#if i % labelEvery === 0 || i === data.length - 1}
				{#if i === data.length - 1 || data.length - 1 - i >= labelEvery}
					<text x={x(i)} y={HEIGHT - 6} text-anchor="middle" class="fill-[var(--chart-text-2)] text-[11px]"
						>{monthLabel(d.date, 'short', i === 0)}</text
					>
				{/if}
			{/if}
		{/each}
		{#if active !== null}
			<line
				x1={x(active)}
				x2={x(active)}
				y1={M.top}
				y2={M.top + plotH}
				stroke="var(--chart-axis)"
				stroke-width="1"
			/>
			<circle
				cx={x(active)}
				cy={y(data[active].value)}
				r="4"
				fill="var(--series-1)"
				stroke="var(--chart-surface)"
				stroke-width="2"
			/>
		{/if}
	</svg>
	{#if active !== null}
		{@const d = data[active]}
		<Tooltip x={x(active)} y={y(d.value)} {width}>
			<div class="text-stone-500">{d.date}</div>
			<div class="num font-medium">{formatCents(d.value)}</div>
			{#if active > 0}
				{@const change = d.value - data[active - 1].value}
				<div class="text-stone-500">
					<span class="num">{change >= 0 ? '+' : ''}{formatCents(change)}</span> vs prior month
				</div>
			{/if}
		</Tooltip>
	{/if}
</div>
