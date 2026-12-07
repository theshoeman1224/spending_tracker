import { describe, expect, it } from 'vitest';
import { AppError, errorReport, toAppError } from './errors.ts';

describe('toAppError', () => {
	it('keeps structured backend errors', () => {
		const e = toAppError({
			source: 'file',
			code: 'import.empty',
			message: 'This file is empty.',
			fix: 'Download it again.',
			detail: null
		});
		expect(e).toBeInstanceOf(AppError);
		expect(e.source).toBe('file');
		expect(e.message).toBe('This file is empty.');
		expect(e.fix).toBe('Download it again.');
	});

	it('treats anything else as a bug, keeping the original text as detail', () => {
		const e = toAppError(new TypeError('x is undefined'));
		expect(e.source).toBe('app');
		expect(e.code).toBe('ui.unexpected');
		expect(e.fix).toMatch(/Reload/);
		expect(e.detail).toMatch(/^TypeError: x is undefined/);
		expect(toAppError('old string error').detail).toBe('old string error');
		expect(toAppError({ source: 'nope', code: 'x', message: 'm', fix: 'f' }).source).toBe('app');
	});

	it('passes AppErrors through', () => {
		const e = toAppError(new TypeError('boom'));
		expect(toAppError(e)).toBe(e);
	});
});

describe('errorReport', () => {
	it('lists code, source, message and detail', () => {
		const text = errorReport(
			new AppError({
				source: 'app',
				code: 'db.query',
				message: 'A database operation failed.',
				fix: 'Report it.',
				detail: 'no such column: foo'
			}),
			{ page: '/transactions', version: '0.1.0' }
		);
		expect(text).toBe(
			[
				'Spending Tracker 0.1.0',
				'Page: /transactions',
				'Error: db.query (app)',
				'Message: A database operation failed.',
				'Detail: no such column: foo'
			].join('\n')
		);
	});
});
