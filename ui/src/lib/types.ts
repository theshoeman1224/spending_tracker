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
