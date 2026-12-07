//! Prints the text lines the PDF reader sees, with word positions, to work out why a
//! statement was misread:
//!
//!     cargo run -p finance-importers --example pdf_lines -- statement.pdf
//!
//! The output contains the statement's contents. Read it locally; don't paste or
//! commit it anywhere.

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: pdf_lines <statement.pdf>");
        std::process::exit(2);
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    match finance_importers::pdf_debug_lines(&bytes) {
        Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
}
