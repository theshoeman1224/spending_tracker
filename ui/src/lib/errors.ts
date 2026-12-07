// Errors as the user sees them. Every failure reaching the screen is an AppError:
// what went wrong, how to fix it in the app, and whose problem it is. The backend
// builds them (src-tauri/src/error.rs); `toAppError` covers everything else, so no
// raw exception text is ever the whole story. Rules: docs/errors.md.

/** Whose problem it is: decides the badge, and whether to ask for a bug report. */
export type ErrorSource = 'input' | 'file' | 'system' | 'app';

export const SOURCE_INFO: Record<ErrorSource, { label: string; hint: string }> = {
	input: {
		label: 'Needs a change',
		hint: 'Something entered or chosen here can’t be used. Change it and try again.'
	},
	file: {
		label: 'Problem with the file',
		hint: 'The file you chose, not Spending Tracker, is the problem.'
	},
	system: {
		label: 'Problem on this computer',
		hint: 'Something outside Spending Tracker (keychain, disk, folders) needs attention.'
	},
	app: {
		label: 'Bug in Spending Tracker',
		hint: 'Not caused by you. Please report it with the copied details.'
	}
};

const REPORT =
	'This is a problem in Spending Tracker, not something you did. Try again; if it keeps happening, use “Copy details” and include them in a bug report.';

export class AppError extends Error {
	readonly source: ErrorSource;
	/** Stable `area.what` identifier, for bug reports. */
	readonly code: string;
	readonly fix: string;
	readonly detail: string | null;

	constructor(e: {
		source: ErrorSource;
		code: string;
		message: string;
		fix: string;
		detail?: string | null;
	}) {
		super(e.message);
		this.name = 'AppError';
		this.source = e.source;
		this.code = e.code;
		this.fix = e.fix;
		this.detail = e.detail ?? null;
	}
}

const SOURCES = new Set<string>(['input', 'file', 'system', 'app']);

function isWireError(e: unknown): e is ConstructorParameters<typeof AppError>[0] {
	if (typeof e !== 'object' || e === null) return false;
	const o = e as Record<string, unknown>;
	return (
		typeof o.source === 'string' &&
		SOURCES.has(o.source) &&
		typeof o.code === 'string' &&
		typeof o.message === 'string' &&
		typeof o.fix === 'string'
	);
}

/**
 * Anything thrown, as an AppError. Backend errors arrive structured; anything else
 * (a JavaScript exception, an unexpected rejection) is a bug in the app, and its own
 * text becomes the detail.
 */
export function toAppError(e: unknown): AppError {
	if (e instanceof AppError) return e;
	if (isWireError(e)) return new AppError(e);
	const detail =
		e instanceof Error
			? `${e.name}: ${e.message}${e.stack ? `\n${e.stack}` : ''}`
			: typeof e === 'string'
				? e
				: JSON.stringify(e);
	return new AppError({
		source: 'app',
		code: 'ui.unexpected',
		message: 'Something unexpected went wrong in this screen.',
		fix: `Reload the page (Ctrl+R). ${REPORT}`,
		detail
	});
}

/** For features the browser preview can't run. */
export function desktopOnlyError(): AppError {
	return new AppError({
		source: 'system',
		code: 'ui.desktop_only',
		message: 'This only works in the desktop app, not the browser preview.',
		fix: 'Start Spending Tracker as a desktop app (`just dev`) to use it.'
	});
}

/** Plain text for “Copy details”: enough to diagnose, nothing from the user’s data. */
export function errorReport(e: AppError, context: { page: string; version?: string }): string {
	return [
		`Spending Tracker ${context.version ?? '(version unknown)'}`,
		`Page: ${context.page}`,
		`Error: ${e.code} (${e.source})`,
		`Message: ${e.message}`,
		e.detail ? `Detail: ${e.detail}` : null
	]
		.filter((l) => l !== null)
		.join('\n');
}
