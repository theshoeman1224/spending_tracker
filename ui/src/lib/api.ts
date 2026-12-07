// Typed wrappers over the Tauri commands in src-tauri/src/commands.rs.
//
// When the UI runs in a plain browser (`npm run dev`) there is no Rust backend, so an
// in-memory preview backend is used instead. Nothing is persisted in that mode.

import { invoke } from '@tauri-apps/api/core';
import { AppError, desktopOnlyError, toAppError } from './errors.ts';
import type {
	Account,
	AccountInput,
	AppInfo,
	Category,
	Cents,
	CategoryInput,
	ColumnMapping,
	DetectStats,
	ExportBundle,
	ExportOptions,
	ExportRequest,
	SavedExport,
	Loan,
	LoanDetail,
	LoanInput,
	Subscription,
	WhatIf,
	Id,
	ImportBatch,
	ImportPreview,
	ImportProfile,
	ImportResult,
	Institution,
	OverviewSummary,
	RecategorizeResult,
	Rule,
	RuleInput,
	Tag,
	TransactionFilter,
	TransactionPage,
	TransactionPatch,
	TransactionRow
} from './types';

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Every failure becomes an AppError (what went wrong, how to fix it, whose problem). */
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	try {
		return await invoke<T>(cmd, args);
	} catch (e) {
		throw toAppError(e);
	}
}

export interface Api {
	appInfo(): Promise<AppInfo>;
	listInstitutions(): Promise<Institution[]>;
	listAccounts(includeArchived: boolean): Promise<Account[]>;
	createAccount(input: AccountInput): Promise<Account>;
	updateAccount(id: Id, input: AccountInput): Promise<Account>;
	setAccountArchived(id: Id, archived: boolean): Promise<Account>;
	deleteAccount(id: Id): Promise<void>;
	accountTransactionCount(id: Id): Promise<number>;

	importPreview(req: ImportRequest & { mapping: ColumnMapping | null }): Promise<ImportPreview>;
	importCommit(
		req: ImportRequest & {
			mapping: ColumnMapping;
			profileLabel: string | null;
			saveProfile: { name: string; institution: string | null } | null;
		}
	): Promise<ImportResult>;
	listImports(): Promise<ImportBatch[]>;
	undoImport(batchId: Id): Promise<number>;
	listImportProfiles(): Promise<ImportProfile[]>;
	deleteImportProfile(profileId: string): Promise<void>;

	listTransactions(filter: TransactionFilter): Promise<TransactionPage>;
	updateTransaction(id: Id, patch: TransactionPatch): Promise<TransactionRow>;
	deleteTransaction(id: Id): Promise<void>;

	listCategories(): Promise<Category[]>;
	createCategory(input: CategoryInput): Promise<Category>;
	updateCategory(id: Id, input: CategoryInput): Promise<Category>;
	deleteCategory(id: Id): Promise<void>;
	listTags(): Promise<Tag[]>;
	createTag(name: string): Promise<Tag>;
	deleteTag(id: Id): Promise<void>;
	setTransactionTags(id: Id, tagIds: Id[]): Promise<void>;
	listRules(): Promise<Rule[]>;
	saveRule(id: Id | null, input: RuleInput): Promise<Rule>;
	deleteRule(id: Id): Promise<void>;
	/** How many stored transactions a draft rule matches. */
	previewRule(input: RuleInput): Promise<number>;
	/** Re-run rules over everything (manual choices kept) and match transfers. */
	applyRules(): Promise<RecategorizeResult>;
	unpairTransfer(id: Id): Promise<void>;
	overview(filter: TransactionFilter): Promise<OverviewSummary>;

	listSubscriptions(): Promise<Subscription[]>;
	detectSubscriptions(): Promise<DetectStats>;
	setSubscriptionDismissed(id: Id, dismissed: boolean): Promise<void>;
	listLoans(): Promise<LoanDetail[]>;
	loanDetail(id: Id): Promise<LoanDetail>;
	createLoan(input: LoanInput): Promise<Loan>;
	updateLoan(id: Id, input: LoanInput): Promise<Loan>;
	deleteLoan(id: Id): Promise<void>;
	loanWhatIf(id: Id, extraMonthly: Cents, lumpSum: Cents): Promise<WhatIf>;
	getExportOptions(): Promise<ExportOptions>;
	/** Builds the report and runs the leak scan; also remembers the options. */
	exportPreview(request: ExportRequest): Promise<ExportBundle>;
	/** Rebuilds and writes the files to Downloads; refused if the scan finds anything. */
	exportSave(request: ExportRequest): Promise<SavedExport>;
}

export interface ImportRequest {
	accountId: Id;
	fileName: string;
	/** Raw file bytes; sent as a number array, which is fine at statement sizes. */
	bytes: Uint8Array;
}

const tauriApi: Api = {
	appInfo: () => call('app_info'),
	listInstitutions: () => call('list_institutions'),
	listAccounts: (includeArchived) => call('list_accounts', { includeArchived }),
	createAccount: (input) => call('create_account', { input }),
	updateAccount: (id, input) => call('update_account', { id, input }),
	setAccountArchived: (id, archived) => call('set_account_archived', { id, archived }),
	deleteAccount: (id) => call('delete_account', { id }),
	accountTransactionCount: (id) => call('account_transaction_count', { id }),

	importPreview: ({ bytes, ...rest }) =>
		call('import_preview', { ...rest, bytes: Array.from(bytes) }),
	importCommit: ({ bytes, ...rest }) =>
		call('import_commit', { ...rest, bytes: Array.from(bytes) }),
	listImports: () => call('list_imports'),
	undoImport: (batchId) => call('undo_import', { batchId }),
	listImportProfiles: () => call('list_import_profiles'),
	deleteImportProfile: (profileId) => call('delete_import_profile', { profileId }),

	listTransactions: (filter) => call('list_transactions', { filter }),
	updateTransaction: (id, patch) => call('update_transaction', { id, patch }),
	deleteTransaction: (id) => call('delete_transaction', { id }),

	listCategories: () => call('list_categories'),
	createCategory: (input) => call('create_category', { input }),
	updateCategory: (id, input) => call('update_category', { id, input }),
	deleteCategory: (id) => call('delete_category', { id }),
	listTags: () => call('list_tags'),
	createTag: (name) => call('create_tag', { name }),
	deleteTag: (id) => call('delete_tag', { id }),
	setTransactionTags: (id, tagIds) => call('set_transaction_tags', { id, tagIds }),
	listRules: () => call('list_rules'),
	saveRule: (id, input) => call('save_rule', { id, input }),
	deleteRule: (id) => call('delete_rule', { id }),
	previewRule: (input) => call('preview_rule', { input }),
	applyRules: () => call('apply_rules'),
	unpairTransfer: (id) => call('unpair_transfer', { id }),
	overview: (filter) => call('overview', { filter }),

	listSubscriptions: () => call('list_subscriptions'),
	detectSubscriptions: () => call('detect_subscriptions'),
	setSubscriptionDismissed: (id, dismissed) =>
		call('set_subscription_dismissed', { id, dismissed }),
	listLoans: () => call('list_loans'),
	loanDetail: (id) => call('loan_detail', { id }),
	createLoan: (input) => call('create_loan', { input }),
	updateLoan: (id, input) => call('update_loan', { id, input }),
	deleteLoan: (id) => call('delete_loan', { id }),
	loanWhatIf: (id, extraMonthly, lumpSum) => call('loan_what_if', { id, extraMonthly, lumpSum }),
	getExportOptions: () => call('get_export_options'),
	exportPreview: (request) => call('export_preview', { request }),
	exportSave: (request) => call('export_save', { request })
};

async function desktopOnly(): Promise<never> {
	throw desktopOnlyError();
}

function previewApi(): Api {
	const institutions: Institution[] = [];
	let accounts: Account[] = [];
	let nextId = 1;

	const institutionFor = (input: AccountInput): Id | null => {
		if (input.institution_id != null) return input.institution_id;
		const name = input.institution_name?.trim();
		if (!name) return null;
		let inst = institutions.find((i) => i.name.toLowerCase() === name.toLowerCase());
		if (!inst) institutions.push((inst = { id: nextId++, name }));
		return inst.id;
	};
	const build = (id: Id, input: AccountInput, prev?: Account): Account => {
		if (!input.name.trim())
			throw new AppError({
				source: 'input',
				code: 'account.name',
				message: 'Account name is required.',
				fix: 'Enter a name for the account.'
			});
		if (input.last4 && !/^\d{4}$/.test(input.last4))
			throw new AppError({
				source: 'input',
				code: 'account.last4',
				message: 'Last4 must be exactly 4 digits.',
				fix: 'Enter the last 4 digits of the card or account number, or leave it blank.'
			});
		const institution_id = institutionFor(input);
		return {
			...input,
			current_balance: input.opening_balance,
			transaction_count: 0,
			last_transaction_date: null,
			id,
			name: input.name.trim(),
			institution_id,
			institution_name: institutions.find((i) => i.id === institution_id)?.name ?? null,
			archived: prev?.archived ?? false,
			created_at: prev?.created_at ?? new Date().toISOString()
		};
	};
	const find = (id: Id) => {
		const a = accounts.find((x) => x.id === id);
		if (!a) throw toAppError(new Error(`account ${id} not found`));
		return a;
	};

	return {
		appInfo: async () => ({
			version: 'preview',
			db_path: '(in-memory browser preview — nothing is saved)',
			cipher_version: null,
			schema_version: 0
		}),
		listInstitutions: async () => [...institutions],
		listAccounts: async (all) => accounts.filter((a) => all || !a.archived),
		createAccount: async (input) => {
			const a = build(nextId++, input);
			accounts.push(a);
			return a;
		},
		updateAccount: async (id, input) => {
			const a = build(id, input, find(id));
			accounts = accounts.map((x) => (x.id === id ? a : x));
			return a;
		},
		setAccountArchived: async (id, archived) => {
			const a = { ...find(id), archived };
			accounts = accounts.map((x) => (x.id === id ? a : x));
			return a;
		},
		deleteAccount: async (id) => {
			find(id);
			accounts = accounts.filter((x) => x.id !== id);
		},
		accountTransactionCount: async () => 0,

		importPreview: desktopOnly,
		importCommit: desktopOnly,
		listImports: async () => [],
		undoImport: desktopOnly,
		listImportProfiles: async () => [],
		deleteImportProfile: desktopOnly,

		listTransactions: async () => ({
			rows: [],
			total_count: 0,
			inflow: 0,
			outflow: 0,
			net: 0
		}),
		updateTransaction: desktopOnly,
		deleteTransaction: desktopOnly,

		listCategories: async () => [],
		createCategory: desktopOnly,
		updateCategory: desktopOnly,
		deleteCategory: desktopOnly,
		listTags: async () => [],
		createTag: desktopOnly,
		deleteTag: desktopOnly,
		setTransactionTags: desktopOnly,
		listRules: async () => [],
		saveRule: desktopOnly,
		deleteRule: desktopOnly,
		previewRule: async () => 0,
		applyRules: desktopOnly,
		unpairTransfer: desktopOnly,
		overview: async () => ({
			income: 0,
			spending: 0,
			net: 0,
			transaction_count: 0,
			by_category: [],
			monthly: [],
			top_merchants: [],
			net_worth: []
		}),

		listSubscriptions: async () => [],
		detectSubscriptions: desktopOnly,
		setSubscriptionDismissed: desktopOnly,
		listLoans: async () => [],
		loanDetail: desktopOnly,
		createLoan: desktopOnly,
		updateLoan: desktopOnly,
		deleteLoan: desktopOnly,
		loanWhatIf: desktopOnly,
		getExportOptions: async () => ({
			private_terms: [],
			include_institutions: true,
			embed_transactions: true
		}),
		exportPreview: desktopOnly,
		exportSave: desktopOnly
	};
}

export const api: Api = inTauri ? tauriApi : previewApi();
