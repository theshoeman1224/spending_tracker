//! The text layer of a PDF as positioned lines of words, top to bottom, page by page.
//!
//! Statements are laid out as tables, so positions matter: amounts are right-aligned
//! under column headings, and descriptions wrap onto indented lines. PDFs store glyphs,
//! not words or lines, so both are rebuilt here from glyph positions.

use std::panic::{catch_unwind, AssertUnwindSafe};

use pdf_extract::{Document, MediaBox, OutputDev, OutputError, Transform};

use crate::ImportError;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Word {
    pub text: String,
    pub x0: f64,
    pub x1: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub page: u32,
    /// Baseline, in points down from the top of the page.
    pub y: f64,
    /// Font size in points (the largest on the line).
    pub size: f64,
    pub words: Vec<Word>,
}

impl Line {
    pub fn text(&self) -> String {
        self.words
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub(crate) struct PdfText {
    pub pages: u32,
    pub lines: Vec<Line>,
}

/// A gap wider than this fraction of the font size starts a new word. A space is
/// about a quarter of an em in common fonts; kerning inside a word is far less.
const WORD_GAP: f64 = 0.18;

pub(crate) fn extract(bytes: &[u8]) -> Result<PdfText, ImportError> {
    // The PDF reader panics on some malformed or exotic files; a bad statement must
    // never take the app down with it.
    catch_unwind(AssertUnwindSafe(|| extract_inner(bytes))).unwrap_or_else(|_| {
        Err(ImportError::Malformed(
            "this PDF uses features the reader can't handle; try the bank's CSV export".into(),
        ))
    })
}

fn extract_inner(bytes: &[u8]) -> Result<PdfText, ImportError> {
    let mut doc = Document::load_mem(bytes)
        .map_err(|e| ImportError::Malformed(format!("not a readable PDF ({e})")))?;
    if doc.is_encrypted() && doc.decrypt("").is_err() {
        return Err(ImportError::Unsupported(
            "this PDF is password-protected; save an unprotected copy (print to PDF) and import that"
                .into(),
        ));
    }
    let pages = doc.get_pages().len() as u32;
    let mut collector = Collector::default();
    pdf_extract::output_doc(&doc, &mut collector)
        .map_err(|e| ImportError::Malformed(format!("could not read the PDF's text ({e:?})")))?;
    Ok(PdfText {
        pages,
        lines: collector.lines,
    })
}

struct Glyph {
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
    text: String,
}

#[derive(Default)]
struct Collector {
    page: u32,
    top: f64,
    glyphs: Vec<Glyph>,
    lines: Vec<Line>,
}

impl OutputDev for Collector {
    fn begin_page(
        &mut self,
        page_num: u32,
        media_box: &MediaBox,
        _art_box: Option<(f64, f64, f64, f64)>,
    ) -> Result<(), OutputError> {
        self.page = page_num;
        self.top = media_box.ury;
        self.glyphs.clear();
        Ok(())
    }

    fn end_page(&mut self) -> Result<(), OutputError> {
        let glyphs = std::mem::take(&mut self.glyphs);
        self.lines.extend(group_lines(self.page, glyphs));
        Ok(())
    }

    fn output_character(
        &mut self,
        trm: &Transform,
        width: f64,
        _spacing: f64,
        font_size: f64,
        text: &str,
    ) -> Result<(), OutputError> {
        // Sideways text (margin notes, mailing barcodes) isn't part of any table.
        if trm.m12.abs() > 1e-3 || trm.m21.abs() > 1e-3 {
            return Ok(());
        }
        let size = (font_size * trm.m11 * font_size * trm.m22).abs().sqrt();
        if size < 0.5 || text.trim().is_empty() {
            return Ok(());
        }
        let x0 = trm.m31;
        self.glyphs.push(Glyph {
            x0,
            x1: x0 + width * size,
            y: self.top - trm.m32,
            size,
            text: text.to_string(),
        });
        Ok(())
    }

    fn begin_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_word(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
    fn end_line(&mut self) -> Result<(), OutputError> {
        Ok(())
    }
}

/// Glyphs sharing a baseline form a line; gaps between them split it into words.
fn group_lines(page: u32, mut glyphs: Vec<Glyph>) -> Vec<Line> {
    glyphs.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x0.total_cmp(&b.x0)));
    let mut rows: Vec<Vec<Glyph>> = Vec::new();
    for g in glyphs {
        match rows.last_mut() {
            Some(row) if (g.y - row[0].y).abs() <= 0.4 * g.size.max(row[0].size) => row.push(g),
            _ => rows.push(vec![g]),
        }
    }

    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            let size = row.iter().map(|g| g.size).fold(0.0, f64::max);
            let y = row[0].y;
            let mut words: Vec<Word> = Vec::new();
            let mut last: Option<&Glyph> = None;
            for g in &row {
                // Fake bold: the same glyph drawn twice, slightly offset.
                if last.is_some_and(|p| p.text == g.text && (g.x0 - p.x0).abs() < 0.15 * g.size) {
                    continue;
                }
                match (words.last_mut(), last) {
                    (Some(w), Some(p)) if g.x0 - p.x1 <= WORD_GAP * g.size => {
                        w.text.push_str(&g.text);
                        w.x1 = w.x1.max(g.x1);
                    }
                    _ => words.push(Word {
                        text: g.text.clone(),
                        x0: g.x0,
                        x1: g.x1,
                    }),
                }
                last = Some(g);
            }
            Line {
                page,
                y,
                size,
                words,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyphs(y: f64, x: f64, text: &str) -> Vec<Glyph> {
        // 10pt monospace-ish: every glyph 6pt wide.
        text.chars()
            .enumerate()
            .filter(|(_, c)| *c != ' ')
            .map(|(i, c)| Glyph {
                x0: x + i as f64 * 6.0,
                x1: x + i as f64 * 6.0 + 6.0,
                y,
                size: 10.0,
                text: c.to_string(),
            })
            .collect()
    }

    #[test]
    fn rebuilds_lines_and_words() {
        let mut g = glyphs(100.0, 300.0, "12.50");
        g.extend(glyphs(100.3, 20.0, "11/03 COFFEE SHOP"));
        g.extend(glyphs(88.0, 20.0, "Date Description"));
        let lines = group_lines(1, g);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].text(), "Date Description");
        assert_eq!(lines[1].text(), "11/03 COFFEE SHOP 12.50");
        assert_eq!(lines[1].words[3].x0, 300.0);
        assert_eq!(lines[1].words[3].x1, 330.0);
    }

    #[test]
    fn drops_fake_bold_duplicates() {
        let mut g = glyphs(50.0, 20.0, "TOTAL");
        g.extend(glyphs(50.0, 20.4, "TOTAL"));
        assert_eq!(group_lines(1, g)[0].text(), "TOTAL");
    }

    #[test]
    fn rejects_non_pdfs_without_panicking() {
        assert!(matches!(
            extract(b"%PDF-1.4 garbage"),
            Err(ImportError::Malformed(_))
        ));
        assert!(matches!(
            extract(b"Date,Amount\n"),
            Err(ImportError::Malformed(_))
        ));
    }
}
