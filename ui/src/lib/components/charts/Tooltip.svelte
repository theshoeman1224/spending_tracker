<script lang="ts">
	// Positioned inside a `relative` chart container; flips left near the right edge.
	import type { Snippet } from 'svelte';
	let { x, y, width, children }: { x: number; y: number; width: number; children: Snippet } = $props();
	const flip = $derived(x > width * 0.6);
</script>

<div
	class="pointer-events-none absolute z-10 min-w-36 rounded-md border border-stone-200 bg-white px-2.5 py-1.5 text-xs shadow-md dark:border-stone-700 dark:bg-stone-900"
	style:left="{flip ? undefined : x + 12}px"
	style:right="{flip ? width - x + 12 : undefined}px"
	style:top="{Math.max(0, y - 10)}px"
	role="status"
>
	{@render children()}
</div>
