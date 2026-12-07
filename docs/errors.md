# Error handling

Every error a user sees answers three questions:

1. **What went wrong?** One plain sentence, without jargon.
2. **How do I fix it?** A concrete action in the app ("Choose the columns again under “Column mapping”"), or outside it when the problem is outside it ("Unlock GNOME Keyring, then restart Spending Tracker").
3. **Whose problem is it?** It is one of four *sources*, shown as a badge:

| Source | Badge | Meaning | Examples |
|---|---|---|---|
| `input` | Needs a change | Something entered or chosen in the app can't be used. Fixed right there. | Empty name, bad regex, wrong column mapping, leak scan hit |
| `file` | Problem with the file | The file the user chose: empty, damaged, scanned, password-protected, not a statement. | Scanned PDF, CSV with no transaction table |
| `system` | Problem on this computer | Outside the app: keychain, disk space, permissions, folders, another program holding the database. | Keychain locked, disk full, Downloads missing |
| `app` | Bug in Spending Tracker | Should never happen. Not the user's fault. The panel offers "Copy details" for a bug report. | SQL error, inconsistent stored data, JavaScript exception |

## How it works

- **Rust:** every Tauri command returns `CmdResult<T>` = `Result<T, AppError>` (`src-tauri/src/error.rs`). `AppError` has `source`, `code` (stable `area.what`, e.g. `import.scanned_pdf`), `message`, `fix` and optional `detail` (the technical cause).
  - Errors from the crates are converted in one place: `From<StorageError>`, `From<ImportError>`, `From<ValidationError>` and `From<KeyError>`.
  - SQLite errors are sorted by error code: busy or locked, disk full and no access are `system`; anything else is a bug.
  - `AppError::io(doing, path, &err)` covers file reads and writes.
  - There is deliberately no `From<String>`, so a bare message can't sneak through `?`.
- **Crates:** domain errors stay as typed enums.
  - Input problems in storage use `StorageError::invalid(msg)` or `StorageError::invalid_fix(msg, fix)`.
  - A broken internal assumption uses `StorageError::Bug`.
  - Add a variant rather than a free-form string when the app needs to tell cases apart, as `ImportError::PasswordProtected` does.
- **UI:**
  - `ui/src/lib/errors.ts` holds the `AppError` class and `toAppError(e)`. `toAppError` keeps structured backend errors and turns anything else into an `app` bug, with the original text as its detail.
  - `api.ts` passes every rejection through it.
  - Pages store `AppError | string | null` and render `<ErrorNotice error={…} />`. A plain string is a form's own validation message, and it must say what is expected ("Balance must be an amount like 1234.56").
  - The layout catches uncaught exceptions and unhandled rejections and shows them as bugs, so nothing fails silently.

## Writing a new error

- **Pick the source honestly.** If the user can't cause it, it's `app`. Don't blame the file or the computer for a bug.
- **Message:** what happened, in the user's terms ("This PDF is password-protected, so it can't be read"), not the code's ("decrypt failed").
- **Fix:** an action the user can take, naming the button, field or page. For `app` errors use the standard report text (`AppError::bug`). Never write "an error occurred" or "try again" alone.
- **Detail:** put the underlying error here (`.with_detail(e)`), never in the message. Detail can include file names and paths, so the UI asks users to check it before sharing.
  - It must never include financial data: no amounts, descriptions or account numbers.
- **Code:** add a new `area.what` code. Codes are stable, so don't rename them.
- **Write full sentences.** `AppError::new` capitalizes the text and adds the final period. The tests in `error.rs` check every sample for both, and you should add a sample for each new variant.
- **Never swallow errors:** `.catch(() => {})` is only acceptable for optional background refreshes, and the code must say so in a comment.
