<script lang="ts" module>
	export interface Series {
		label: string;
		color: string;
		points: { date: string; value: number }[];
	}
</script>

<script lang="ts">
	// Several series over calendar time on one shared axis (2px lines, crosshair tooltip).
	// The legend lives in the surrounding ChartCard.
	import { compactMoney, niceTicks } from '#lib/chart.ts';
	import { formatCents } from '#lib/money.ts';
	import Tooltip from './Tooltip.svelte';

	let { series, height = 220 }: { series: Series[]; height?: number } = $props();

	const M = { top: 10, right: 12, bottom: 24, left: 56 };
	let width = $state(600);

	const time = (iso: string) => new Date(`${iso}T00:00:00`).getTime();
	const all = $derived(series.flatMap((s) => s.points));
	const t0 = $derived(Math.min(...all.map((p) => time(p.date))));
	const t1 = $derived(Math.max(...all.map((p) => time(p.date))));
	const ticks = $derived(niceTicks(Math.min(...all.map((p) => p.value)), Math.max(...all.map((p) => p.value))));
	const yMin = $derived(ticks[0]);
	const yMax = $derived(ticks.at(-1) === yMin ? yMin + 1 : ticks.at(-1)!);
	const plotW = $derived(Math.max(0, width - M.left - M.right));
	const plotH = $derived(height - M.top - M.bottom);
	const x = (t: number) => M.left + (t1 > t0 ? ((t - t0) / (t1 - t0)) * plotW : plotW / 2);
	const y = (v: number) => M.top + plotH - ((v - yMin) / (yMax - yMin)) * plotH;

	// Year ticks for long spans, month ticks otherwise; thinned to fit.
	const xTicks = $derived.by(() => {
		const start = new Date(t0);
		const end = new Date(t1);
		const years = end.getFullYear() - start.getFullYear();
		const out: { t: number; label: string }[] = [];
		if (years >= 2) {
			for (let yr = start.getFullYear() + 1; yr <= end.getFullYear(); yr++)
				out.push({ t: new Date(yr, 0, 1).getTime(), label: String(yr) });
		} else {
			for (let d = new Date(start.getFullYear(), start.getMonth() + 1, 1); d <= end; d.setMonth(d.getMonth() + 1))
				out.push({
					t: d.getTime(),
					label: d.toLocaleDateString(undefined, { month: 'short', ...(d.getMonth() === 0 ? { year: '2-digit' } : {}) })
				});
		}
		const every = Math.max(1, Math.ceil((out.length * 48) / Math.max(plotW, 1)));
		return out.filter((_, i) => i % every === 0);
	});

	const paths = $derived(
		series.map((s) =>
			s.points.map((p, i) => `${i ? 'L' : 'M'}${x(time(p.date)).toFixed(1)},${y(p.value).toFixed(1)}`).join('')
		)
	);

	// Hover/keyboard stops: every distinct date in any series.
	const stops = $derived([...new Set(all.map((p) => p.date))].sort());
	let active = $state<number | null>(null);
	/** A series' value on a date: its last point on or before it (none before its start). */
	function valueAt(s: Series, iso: string): number | null {
		let v: number | null = null;
		for (const p of s.points) {
			if (p.date > iso) break;
			v = p.value;
		}
		return v;
	}
	function onmove(e: PointerEvent) {
		const rect = (e.currentTarget as SVGElement).getBoundingClientRect();
		const t = t0 + ((e.clientX - rect.left - M.left) / Math.max(plotW, 1)) * (t1 - t0);
		let best = 0;
		for (let i = 1; i < stops.length; i++)
			if (Math.abs(time(stops[i]) - t) < Math.abs(time(stops[best]) - t)) best = i;
		active = best;
	}
	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'ArrowRight') active = Math.min(stops.length - 1, (active ?? -1) + 1);
		else if (e.key === 'ArrowLeft') active = Math.max(0, (active ?? stops.length) - 1);
		else return;
		e.preventDefault();
	}
</script>

<div class="relative" bind:clientWidth={width}>
	<!-- Focusable so keyboard users can step through dates; the Table view is the full alternative. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<svg
		{width}
		{height}
		role="img"
		tabindex="0"
		aria-label="{series.map((s) => s.label).join(' and ')} over time. Arrow keys step through dates; the Table button lists values."
		onpointermove={onmove}
		onpointerleave={() => (active = null)}
		onfocus={() => (active ??= stops.length - 1)}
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
		{#each xTicks as tk (tk.t)}
			<text x={x(tk.t)} y={height - 6} text-anchor="middle" class="fill-[var(--chart-text-2)] text-[11px]">{tk.label}</text>
		{/each}
		{#each series as s, i (s.label)}
			<path d={paths[i]} fill="none" stroke={s.color} stroke-width="2" stroke-linejoin="round" />
		{/each}
		{#if active !== null}
			{@const at = stops[active]}
			<line x1={x(time(at))} x2={x(time(at))} y1={M.top} y2={M.top + plotH} stroke="var(--chart-axis)" stroke-width="1" />
			{#each series as s (s.label)}
				{@const v = valueAt(s, at)}
				{#if v !== null}
					<circle cx={x(time(at))} cy={y(v)} r="4" fill={s.color} stroke="var(--chart-surface)" stroke-width="2" />
				{/if}
			{/each}
		{/if}
	</svg>
	{#if active !== null}
		{@const at = stops[active]}
		<Tooltip x={x(time(at))} y={M.top} {width}>
			<div class="font-medium">{at}</div>
			{#each series as s (s.label)}
				{@const v = valueAt(s, at)}
				{#if v !== null}
					<div class="flex items-center justify-between gap-4">
						<span class="flex items-center gap-1.5"
							><span class="inline-block size-2 rounded-sm" style:background={s.color}></span>{s.label}</span
						>
						<span class="num">{formatCents(v)}</span>
					</div>
				{/if}
			{/each}
		</Tooltip>
	{/if}
</div>
