// Typed wrappers over the Tauri commands in src-tauri/src/commands.rs.
//
// When the UI runs in a plain browser (`npm run dev`) there is no Rust backend, so an
// in-memory preview backend is used instead. Nothing is persisted in that mode.

import { invoke } from '@tauri-apps/api/core';
import type { Account, AccountInput, AppInfo, Id, Institution } from './types';

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

/** Errors from Rust arrive as plain strings; normalize them to Error. */
async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
	try {
		return await invoke<T>(cmd, args);
	} catch (e) {
		throw new Error(typeof e === 'string' ? e : String((e as Error)?.message ?? e));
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
}

const tauriApi: Api = {
	appInfo: () => call('app_info'),
	listInstitutions: () => call('list_institutions'),
	listAccounts: (includeArchived) => call('list_accounts', { includeArchived }),
	createAccount: (input) => call('create_account', { input }),
	updateAccount: (id, input) => call('update_account', { id, input }),
	setAccountArchived: (id, archived) => call('set_account_archived', { id, archived }),
	deleteAccount: (id) => call('delete_account', { id }),
	accountTransactionCount: (id) => call('account_transaction_count', { id })
};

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
		if (!input.name.trim()) throw new Error('account name is required');
		if (input.last4 && !/^\d{4}$/.test(input.last4)) throw new Error('last4 must be exactly 4 digits');
		const institution_id = institutionFor(input);
		return {
			...input,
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
		if (!a) throw new Error(`account ${id} not found`);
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
		accountTransactionCount: async () => 0
	};
}

export const api: Api = inTauri ? tauriApi : previewApi();
