<script lang="ts" generics="T extends string | number">
	// Dropdown of checkboxes. An empty selection means "all".
	interface Props {
		options: { value: T; label: string; group?: string }[];
		selected: T[];
		allLabel: string;
		noun: string;
	}
	let { options, selected = $bindable(), allLabel, noun }: Props = $props();

	let details: HTMLDetailsElement | undefined = $state();

	const summary = $derived.by(() => {
		if (selected.length === 0) return allLabel;
		if (selected.length === 1) return options.find((o) => o.value === selected[0])?.label ?? allLabel;
		return `${selected.length} ${noun}`;
	});

	function toggle(value: T) {
		selected = selected.includes(value) ? selected.filter((v) => v !== value) : [...selected, value];
	}

	function onWindowClick(e: MouseEvent) {
		if (details?.open && !details.contains(e.target as Node)) details.open = false;
	}
</script>

<svelte:window onclick={onWindowClick} />

<details bind:this={details} class="relative">
	<summary
		class={[
			'field flex cursor-pointer list-none items-center gap-1 pr-2 whitespace-nowrap select-none',
			selected.length > 0 && 'border-emerald-600 text-emerald-800 dark:text-emerald-300'
		]}
	>
		<span class="max-w-44 truncate">{summary}</span>
		<span aria-hidden="true" class="text-stone-400">▾</span>
	</summary>
	<div
		class="card absolute z-20 mt-1 max-h-80 min-w-56 overflow-auto p-1 shadow-lg"
		role="group"
		aria-label={allLabel}
	>
		<button
			type="button"
			class="w-full rounded px-2 py-1 text-left text-xs text-stone-500 hover:bg-stone-100 dark:hover:bg-stone-800"
			onclick={() => (selected = [])}
			disabled={selected.length === 0}>Clear selection</button
		>
		{#each options as o, i (o.value)}
			{#if o.group && o.group !== options[i - 1]?.group}
				<div class="px-2 pt-2 pb-0.5 text-[11px] font-semibold tracking-wide text-stone-500 uppercase">
					{o.group}
				</div>
			{/if}
			<label
				class="flex cursor-pointer items-center gap-2 rounded px-2 py-1 text-sm hover:bg-stone-100 dark:hover:bg-stone-800"
			>
				<input
					type="checkbox"
					class="accent-emerald-700"
					checked={selected.includes(o.value)}
					onchange={() => toggle(o.value)}
				/>
				{o.label}
			</label>
		{/each}
	</div>
</details>
