<script lang="ts">
	// The one way errors are shown. An AppError shows what went wrong, how to fix it,
	// and whose problem it is; a plain string is a form's own validation message
	// ("Balance must be an amount like 1234.56"), shown inline.
	import { page } from '$app/state';
	import { api } from '#lib/api.ts';
	import { AppError, SOURCE_INFO, errorReport } from '#lib/errors.ts';

	interface Props {
		error: AppError | string | null;
		/** Shows a Dismiss button. */
		ondismiss?: () => void;
		class?: string;
	}
	let { error, ondismiss, class: cls = '' }: Props = $props();

	let copied = $state(false);

	const tone = {
		input: 'border-amber-500 bg-amber-50 dark:bg-amber-950/40',
		file: 'border-amber-500 bg-amber-50 dark:bg-amber-950/40',
		system: 'border-sky-600 bg-sky-50 dark:bg-sky-950/40',
		app: 'border-red-600 bg-red-50 dark:bg-red-950/40'
	};
	const badge = {
		input: 'bg-amber-200/70 text-amber-950 dark:bg-amber-900 dark:text-amber-100',
		file: 'bg-amber-200/70 text-amber-950 dark:bg-amber-900 dark:text-amber-100',
		system: 'bg-sky-200/70 text-sky-950 dark:bg-sky-900 dark:text-sky-100',
		app: 'bg-red-200/70 text-red-950 dark:bg-red-900 dark:text-red-100'
	};

	async function copy(e: AppError) {
		const version = await api
			.appInfo()
			.then((i) => i.version)
			.catch(() => undefined);
		try {
			await navigator.clipboard.writeText(errorReport(e, { page: page.url.pathname, version }));
			copied = true;
			setTimeout(() => (copied = false), 2000);
		} catch {
			copied = false;
		}
	}
</script>

{#if typeof error === 'string'}
	<p class={['text-sm text-red-700 dark:text-red-400', cls]} role="alert">{error}</p>
{:else if error}
	{@const info = SOURCE_INFO[error.source]}
	<div class={['rounded-md border-l-4 px-3 py-2.5 text-sm', tone[error.source], cls]} role="alert">
		<div class="flex items-start gap-2">
			<div class="min-w-0 flex-1">
				<span
					class={['mr-1.5 inline-block rounded px-1.5 text-[11px] font-medium', badge[error.source]]}
					title={info.hint}>{info.label}</span
				>
				<span class="font-medium">{error.message}</span>
				<p class="mt-1"><span class="text-stone-500">How to fix:</span> {error.fix}</p>
				{#if error.detail || error.source === 'app'}
					<details class="mt-1.5 text-xs">
						<summary class="cursor-pointer text-stone-500">Technical details</summary>
						<pre
							class="mt-1 max-h-40 overflow-auto rounded bg-white/70 p-2 whitespace-pre-wrap dark:bg-stone-900/70">{error.code}{error.detail
								? `\n${error.detail}`
								: ''}</pre>
						<div class="mt-1 flex items-center gap-2">
							<button class="btn-ghost px-1.5 py-0.5 text-xs" onclick={() => copy(error)}
								>{copied ? 'Copied' : 'Copy details'}</button
							>
							<span class="text-stone-500"
								>Check before sharing: it can include file names or folder paths.</span
							>
						</div>
					</details>
				{/if}
			</div>
			{#if ondismiss}
				<button class="text-xs text-stone-500 underline" onclick={ondismiss}>Dismiss</button>
			{/if}
		</div>
	</div>
{/if}
