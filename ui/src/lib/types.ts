// Mirrors of the Rust domain types (crates/finance-core/src/model.rs).
// Money crosses the boundary as integer cents; positive = into the account.

export type Id = number;
export type Cents = number;

export const ACCOUNT_KINDS = [
	'checking',
	'savings',
	'credit_card',
	'loan',
	'investment',
	'cash'
] as const;
export type AccountKind = (typeof ACCOUNT_KINDS)[number];

export const ACCOUNT_KIND_LABELS: Record<AccountKind, string> = {
	checking: 'Checking',
	savings: 'Savings',
	credit_card: 'Credit card',
	loan: 'Loan',
	investment: 'Investment',
	cash: 'Cash'
};

export function isLiability(kind: AccountKind): boolean {
	return kind === 'credit_card' || kind === 'loan';
}

export interface Institution {
	id: Id;
	name: string;
}

export interface Account {
	id: Id;
	institution_id: Id | null;
	institution_name: string | null;
	name: string;
	kind: AccountKind;
	last4: string | null;
	alias: string | null;
	currency: string;
	opening_balance: Cents;
	opening_date: string | null; // YYYY-MM-DD
	archived: boolean;
	created_at: string;
	current_balance: Cents;
	transaction_count: number;
	last_transaction_date: string | null;
}

export interface AccountInput {
	institution_id: Id | null;
	institution_name: string | null;
	name: string;
	kind: AccountKind;
	last4: string | null;
	alias: string | null;
	currency: string;
	opening_balance: Cents;
	opening_date: string | null;
}

export interface AppInfo {
	version: string;
	db_path: string;
	cipher_version: string | null;
	schema_version: number;
}

// ---- Transactions -----------------------------------------------------------------

export const TRANSACTION_KINDS = [
	'purchase',
	'deposit',
	'withdrawal',
	'transfer',
	'payment',
	'interest',
	'fee',
	'refund',
	'other'
] as const;
export type TransactionKind = (typeof TRANSACTION_KINDS)[number];

export const TRANSACTION_KIND_LABELS: Record<TransactionKind, string> = {
	purchase: 'Purchase',
	deposit: 'Deposit',
	withdrawal: 'Withdrawal',
	transfer: 'Transfer',
	payment: 'Payment',
	interest: 'Interest',
	fee: 'Fee',
	refund: 'Refund',
	other: 'Other'
};

export interface TransactionRow {
	id: Id;
	account_id: Id;
	account_label: string;
	account_kind: AccountKind;
	posted_date: string;
	amount: Cents;
	description: string;
	raw_description: string;
	kind: TransactionKind;
	bank_category: string | null;
	notes: string | null;
	needs_review: boolean;
	import_batch_id: Id | null;
}

export type Direction = 'inflow' | 'outflow';
export type TransactionSort = 'date_desc' | 'date_asc' | 'amount_desc' | 'amount_asc';

export interface TransactionFilter {
	account_ids: Id[];
	from: string | null;
	to: string | null;
	kinds: TransactionKind[];
	direction: Direction | null;
	min_amount: Cents | null;
	max_amount: Cents | null;
	search: string | null;
	needs_review: boolean | null;
	import_batch_id: Id | null;
	sort: TransactionSort;
	limit: number;
	offset: number;
}

export interface TransactionPage {
	rows: TransactionRow[];
	total_count: number;
	inflow: Cents;
	outflow: Cents;
	net: Cents;
}

export interface TransactionPatch {
	kind?: TransactionKind;
	notes?: string;
	needs_review?: boolean;
}

// ---- Import -------------------------------------------------------------------------

export type AmountSpec =
	| { mode: 'single'; column: string; negate: boolean }
	| { mode: 'debit_credit'; debit: string; credit: string };

export interface ColumnMapping {
	date: string;
	description: string;
	amount: AmountSpec;
	external_id: string | null;
	category: string | null;
	date_format: string | null;
}

export interface ImportProfile {
	id: string;
	name: string;
	institution: string | null;
	signature: string[];
	mapping: ColumnMapping;
	builtin: boolean;
}

export interface RowIssue {
	line: number;
	message: string;
	text: string;
}

export interface PreviewRow {
	line: number;
	posted_date: string;
	amount: Cents;
	description: string;
	external_id: string | null;
	bank_category: string | null;
	kind: TransactionKind;
	dedupe_hash: string;
	duplicate: boolean;
}

export interface ImportBatch {
	id: Id;
	account_id: Id;
	account_label: string;
	source: string;
	file_name: string | null;
	file_sha256: string | null;
	profile: string | null;
	rows_total: number;
	rows_imported: number;
	rows_skipped: number;
	rows_remaining: number;
	first_date: string | null;
	last_date: string | null;
	imported_at: string;
}

export interface ImportPreview {
	file_sha256: string;
	headers: string[];
	has_header: boolean;
	sample_rows: string[][];
	profile_id: string | null;
	profile_name: string | null;
	mapping_source: 'profile' | 'guessed' | 'manual';
	mapping: ColumnMapping | null;
	date_format: string | null;
	date_formats: string[];
	data_rows: number;
	rows: PreviewRow[];
	skipped: RowIssue[];
	errors: RowIssue[];
	new_count: number;
	duplicate_count: number;
	previous_import: ImportBatch | null;
}

export interface ImportResult {
	summary: { batch_id: Id; inserted: number; duplicates: number };
	saved_profile: ImportProfile | null;
}
