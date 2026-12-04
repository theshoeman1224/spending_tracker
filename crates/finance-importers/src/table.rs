//! Turning file bytes into a grid of trimmed string cells, whatever the format.

use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};

use crate::ImportError;

/// Every row of the file, preamble and footers included, as trimmed strings.
pub type Grid = Vec<Vec<String>>;

const SPREADSHEET_EXTENSIONS: &[&str] = &["xlsx", "xlsm", "xlsb", "xls", "ods"];

pub fn read_grid(file_name: &str, bytes: &[u8]) -> Result<Grid, ImportError> {
    let ext = file_name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let grid = if SPREADSHEET_EXTENSIONS.contains(&ext.as_str()) {
        read_spreadsheet(bytes)?
    } else if ext == "pdf" {
        return Err(ImportError::Unsupported(
            "PDF statements arrive in milestone 5; download the CSV or Excel export for now".into(),
        ));
    } else {
        read_delimited(&decode_text(bytes))?
    };
    let grid: Grid = grid
        .into_iter()
        .map(|row| {
            let mut row: Vec<String> = row.into_iter().map(|c| c.trim().to_string()).collect();
            while row.last().is_some_and(String::is_empty) {
                row.pop();
            }
            row
        })
        .collect();
    if grid.iter().all(Vec::is_empty) {
        return Err(ImportError::Empty);
    }
    Ok(grid)
}

/// UTF-8 (BOM stripped), falling back to Windows-1252/Latin-1, which older bank
/// exports still use. Latin-1 maps every byte, so this never fails.
fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

/// Pick the delimiter that splits the first lines most consistently.
fn sniff_delimiter(text: &str) -> u8 {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(30)
        .collect();
    let mut best = (b',', 0usize);
    for delim in [b',', b'\t', b';', b'|'] {
        let ch = delim as char;
        // Score: number of lines sharing the most common non-zero field count, weighted
        // by that count, so a delimiter that appears consistently wins.
        let mut counts = std::collections::HashMap::<usize, usize>::new();
        for line in &lines {
            let n = line.matches(ch).count();
            if n > 0 {
                *counts.entry(n).or_default() += 1;
            }
        }
        if let Some((fields, lines_with)) = counts.into_iter().max_by_key(|(n, c)| (*c, *n)) {
            let score = lines_with * (fields + 1);
            if score > best.1 {
                best = (delim, score);
            }
        }
    }
    best.0
}

fn read_delimited(text: &str) -> Result<Grid, ImportError> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .delimiter(sniff_delimiter(text))
        .from_reader(text.as_bytes());
    let mut grid: Grid = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| ImportError::Malformed(e.to_string()))?;
        // The csv reader skips blank lines; pad so grid index + 1 == file line number,
        // which is what users see when told about a problem row. (The reader's own
        // line counter is unreliable with CRLF endings, so count from the byte offset,
        // which points at the previous line's terminator; skip past it first.)
        if let Some(pos) = record.position() {
            let bytes = text.as_bytes();
            let mut offset = usize::try_from(pos.byte())
                .unwrap_or(bytes.len())
                .min(bytes.len());
            while offset < bytes.len() && matches!(bytes[offset], b'\r' | b'\n') {
                offset += 1;
            }
            let line = bytes[..offset].iter().filter(|&&b| b == b'\n').count() + 1;
            while grid.len() + 1 < line {
                grid.push(Vec::new());
            }
        }
        grid.push(record.iter().map(str::to_string).collect());
    }
    Ok(grid)
}

fn read_spreadsheet(bytes: &[u8]) -> Result<Grid, ImportError> {
    let mut book = open_workbook_auto_from_rs(Cursor::new(bytes))
        .map_err(|e| ImportError::Malformed(e.to_string()))?;
    let range = book
        .worksheet_range_at(0)
        .ok_or(ImportError::Empty)?
        .map_err(|e| ImportError::Malformed(e.to_string()))?;
    // The used range may not start at A1; pad so grid index + 1 == spreadsheet row.
    let first_row = range.start().map_or(0, |(r, _)| r as usize);
    let first_col = range.start().map_or(0, |(_, c)| c as usize);
    let mut grid: Grid = vec![Vec::new(); first_row];
    grid.extend(range.rows().map(|row| {
        std::iter::repeat_n(String::new(), first_col)
            .chain(row.iter().map(cell_to_string))
            .collect()
    }));
    Ok(grid)
}

fn cell_to_string(cell: &Data) -> String {
    match cell {
        Data::Empty | Data::Error(_) => String::new(),
        Data::String(s) => s.clone(),
        Data::Int(i) => i.to_string(),
        Data::Float(f) => float_to_string(*f),
        Data::Bool(b) => b.to_string(),
        Data::DateTime(dt) => match dt.as_datetime() {
            Some(d) => d.date().format("%Y-%m-%d").to_string(),
            None => dt.as_f64().to_string(),
        },
        Data::DateTimeIso(s) => s.get(..10).unwrap_or(s).to_string(),
        Data::DurationIso(s) => s.clone(),
    }
}

/// Excel stores amounts as f64; render them without float noise (12.34, not
/// 12.339999999). Amounts never have more than 2 decimal places.
fn float_to_string(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        format!("{f:.0}")
    } else {
        let short = f.to_string();
        match short.split_once('.') {
            Some((_, frac)) if frac.len() > 2 => format!("{f:.2}"),
            _ => short,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_bom_and_latin1() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFDate"), "Date");
        assert_eq!(decode_text(b"Caf\xE9"), "Café");
    }

    #[test]
    fn sniffs_delimiters() {
        assert_eq!(sniff_delimiter("a,b,c\n1,2,3\n"), b',');
        assert_eq!(sniff_delimiter("a\tb\tc\n1\t2,5\t3\n"), b'\t');
        assert_eq!(sniff_delimiter("a;b;c\n1;2,50;3\n4;5,00;6\n"), b';');
    }

    #[test]
    fn trims_cells_and_trailing_empties() {
        let g = read_grid("x.csv", b" Date , Amount ,,\n01/02/2026, -5.00 ,,\n").unwrap();
        assert_eq!(g, vec![vec!["Date", "Amount"], vec!["01/02/2026", "-5.00"]]);
    }

    #[test]
    fn grid_rows_line_up_with_file_lines() {
        let g = read_grid("x.csv", b"a,b\r\nc,d\r\n\r\n\r\ne,f\r\n").unwrap();
        assert_eq!(g[4], vec!["e", "f"]);
        let g = read_grid("x.csv", b"a,b\n\nc,d\n").unwrap();
        assert_eq!(g[2], vec!["c", "d"]);
    }

    #[test]
    fn rejects_pdf_and_empty() {
        assert!(matches!(
            read_grid("s.pdf", b"%PDF"),
            Err(ImportError::Unsupported(_))
        ));
        assert!(matches!(
            read_grid("s.csv", b"\n\n"),
            Err(ImportError::Empty)
        ));
    }

    #[test]
    fn floats_render_cleanly() {
        assert_eq!(float_to_string(12.0), "12");
        assert_eq!(float_to_string(-12.34), "-12.34");
        assert_eq!(float_to_string(0.1 + 0.2), "0.30");
    }
}
