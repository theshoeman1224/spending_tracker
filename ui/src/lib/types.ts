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
	category_id: Id | null;
	category_name: string | null;
	/** Parent category name, for sub-categories. */
	category_group: string | null;
	category_source: CategorySource | null;
	/** The other side of a transfer between two of the user's accounts. */
	transfer_pair_id: Id | null;
	transfer_account_label: string | null;
	tags: Tag[];
	/** The (not dismissed) subscription this charge belongs to. */
	subscription_id: Id | null;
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
	category_ids: Id[];
	uncategorized: boolean;
	tag_ids: Id[];
	hide_transfers: boolean;
	subscriptions_only: boolean;
	subscription_id: Id | null;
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
	category_id?: Id;
	clear_category?: boolean;
}

// ---- Import -------------------------------------------------------------------------

export type AmountSpec =
	| { mode: 'single'; column: string; negate: boolean }
	| { mode: 'debit_credit'; debit: string; credit: string }
	/** Amount plus a column saying which way it went (built-in layouts only). */
	| { mode: 'directed'; column: string; direction: string; inflow: string[]; outflow: string[] };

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
	/** PDF statements only: what the statement says about itself. */
	pdf: PdfSummary | null;
}

export interface PdfSummary {
	pages: number;
	period_start: string | null;
	period_end: string | null;
	/** As printed (the amount owed, for cards and loans). */
	opening_balance: Cents | null;
	closing_balance: Cents | null;
	/** Net change implied by the balances, positive = money into the account. */
	statement_net: Cents | null;
	/** Net of the rows read, after any sign flip. */
	parsed_net: Cents;
	year_guessed: boolean;
}

export interface ImportResult {
	summary: { batch_id: Id; inserted: number; duplicates: number };
	saved_profile: ImportProfile | null;
	categorized: number;
	transfers_matched: number;
}

// ---- Categories, tags, rules --------------------------------------------------------

export type CategorySource = 'manual' | 'rule' | 'kind' | 'merchant' | 'bank';

export const CATEGORY_SOURCE_LABELS: Record<CategorySource, string> = {
	manual: 'Set by you',
	rule: 'From a rule',
	kind: 'From the transaction type',
	merchant: 'Known merchant',
	bank: "From the bank's category"
};

export interface Category {
	id: Id;
	parent_id: Id | null;
	name: string;
	is_income: boolean;
}

export interface CategoryInput {
	parent_id: Id | null;
	name: string;
	is_income: boolean;
}

export interface Tag {
	id: Id;
	name: string;
}

export const MATCH_MODES = ['contains', 'starts_with', 'equals', 'regex'] as const;
export type MatchMode = (typeof MATCH_MODES)[number];
export const MATCH_MODE_LABELS: Record<MatchMode, string> = {
	contains: 'contains',
	starts_with: 'starts with',
	equals: 'equals',
	regex: 'matches regex'
};

export interface RuleInput {
	name: string | null;
	priority: number;
	enabled: boolean;
	match_text: string;
	match_mode: MatchMode;
	account_id: Id | null;
	direction: Direction | null;
	min_amount: Cents | null;
	max_amount: Cents | null;
	set_category_id: Id | null;
	set_kind: TransactionKind | null;
	set_merchant: string | null;
	add_tag_id: Id | null;
}

export interface Rule extends RuleInput {
	id: Id;
}

export interface RecategorizeResult {
	examined: number;
	updated: number;
	transfers_matched: number;
}

// ---- Overview -----------------------------------------------------------------------

export interface CategoryTotal {
	id: Id | null;
	name: string;
	total: Cents;
	count: number;
	children: CategoryTotal[];
}

export interface MonthlyFlow {
	month: string; // YYYY-MM
	income: Cents;
	spending: Cents;
}

export interface MerchantTotal {
	name: string;
	total: Cents;
	count: number;
}

export interface BalancePoint {
	date: string;
	value: Cents;
}

export interface OverviewSummary {
	income: Cents;
	spending: Cents;
	net: Cents;
	transaction_count: number;
	by_category: CategoryTotal[];
	monthly: MonthlyFlow[];
	top_merchants: MerchantTotal[];
	net_worth: BalancePoint[];
}

// ---- Subscriptions ------------------------------------------------------------------

export const CADENCES = [
	'weekly',
	'biweekly',
	'monthly',
	'quarterly',
	'semiannual',
	'annual'
] as const;
export type Cadence = (typeof CADENCES)[number];
export const CADENCE_LABELS: Record<Cadence, string> = {
	weekly: 'Weekly',
	biweekly: 'Every 2 weeks',
	monthly: 'Monthly',
	quarterly: 'Quarterly',
	semiannual: 'Twice a year',
	annual: 'Yearly'
};

export type SubscriptionStatus = 'active' | 'late' | 'ended';

export interface PriceChange {
	date: string;
	from: Cents;
	to: Cents;
}

export interface Subscription {
	id: Id;
	merchant: string;
	cadence: Cadence;
	dismissed: boolean;
	category_name: string | null;
	account_labels: string[];
	amount: Cents;
	average: Cents;
	monthly_cost: Cents;
	yearly_cost: Cents;
	first_date: string;
	last_date: string;
	next_expected: string;
	charge_count: number;
	total_spent: Cents;
	status: SubscriptionStatus;
	is_new: boolean;
	price_changes: PriceChange[];
}

export interface DetectStats {
	found: number;
	new: number;
}

// ---- Loans --------------------------------------------------------------------------

export interface LoanTerms {
	principal: Cents;
	/** APR percent as a decimal string, e.g. "6.375". */
	annual_rate: string;
	term_months: number;
	first_payment_date: string;
	/** Monthly principal + interest; null = standard amortized payment. */
	payment: Cents | null;
	escrow: Cents;
}

export interface Loan {
	id: Id;
	account_id: Id;
	account_label: string;
	terms: LoanTerms;
	payment_match: string | null;
	has_statements: boolean;
}

export interface LoanInput {
	account_id: Id | null;
	account_name: string | null;
	institution_name: string | null;
	terms: LoanTerms;
	payment_match: string | null;
}

export interface ScheduleRow {
	number: number;
	date: string;
	payment: Cents;
	interest: Cents;
	principal: Cents;
	escrow: Cents;
	balance: Cents;
}

export interface AppliedPayment {
	transaction_id: Id;
	date: string;
	amount: Cents;
	interest: Cents;
	principal: Cents;
	escrow: Cents;
	balance_after: Cents;
}

export interface Projection {
	payoff_date: string;
	months: number;
	total_interest: Cents;
}

export interface LoanProgress {
	payment_pi: Cents;
	total_payment: Cents;
	schedule: ScheduleRow[];
	payments: AppliedPayment[];
	balance: Cents;
	scheduled_balance: Cents;
	principal_paid: Cents;
	interest_paid: Cents;
	interest_paid_this_year: Cents;
	escrow_paid: Cents;
	payments_due: number;
	payments_made: number;
	next_due: string | null;
	original_interest: Cents;
	payoff: Projection | null;
}

export interface LoanDetail {
	loan: Loan;
	progress: LoanProgress;
}

export interface WhatIf {
	baseline: Projection | null;
	scenario: Projection | null;
	interest_saved: Cents;
	months_saved: number;
}

// --- Sanitized AI export (M6)

export interface ExportOptions {
	/** Names, addresses, anything to remove wherever it appears. */
	private_terms: string[];
	include_institutions: boolean;
	embed_transactions: boolean;
}

export interface ExportRequest {
	from: string | null;
	to: string | null;
	/** Empty = all accounts. */
	account_ids: Id[];
	options: ExportOptions;
}

export type Redaction =
	'name' | 'person' | 'account_number' | 'email' | 'phone' | 'reference_id' | 'number' | 'location';

export const REDACTION_LABELS: Record<Redaction, string> = {
	name: 'Your private terms',
	person: 'People paid or paying',
	account_number: 'Account numbers',
	email: 'Email addresses',
	phone: 'Phone numbers',
	reference_id: 'Reference IDs',
	number: 'Store & check numbers',
	location: 'Locations & addresses'
};

export interface Segment {
	text: string;
	redaction: Redaction | null;
}

export type FindingKind = 'account_number' | 'masked_account' | 'private_term' | 'email' | 'phone';

export interface Finding {
	file: string;
	line: number;
	kind: FindingKind;
	text: string;
	context: string;
}

export interface ExportBundle {
	report_md: string;
	transactions_csv: string;
	transaction_count: number;
	account_count: number;
	first_date: string | null;
	last_date: string | null;
	redaction_counts: { kind: Redaction; transactions: number }[];
	examples: { segments: Segment[]; result: string; count: number }[];
	changed_descriptions: number;
	findings: Finding[];
}

export interface SavedExport {
	report_path: string;
	csv_path: string;
}
