//! Every description in the synthetic bank exports, sanitized: nothing the leak scan
//! objects to may survive.

use std::path::PathBuf;

use finance_core::AccountKind;
use finance_export::{scan, Sanitizer};
use finance_importers::{parse, ParseRequest};

fn fixture_descriptions() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let mut out = Vec::new();
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.contains(".fake."))
        .collect();
    names.sort();
    for name in names {
        let bytes = std::fs::read(dir.join(&name)).unwrap();
        let Ok(p) = parse(ParseRequest {
            file_name: &name,
            bytes: &bytes,
            account_kind: AccountKind::Checking,
            user_profiles: &[],
            mapping: None,
        }) else {
            continue;
        };
        out.extend(p.rows.into_iter().map(|r| (name.clone(), r.description)));
    }
    out
}

#[test]
fn fixture_descriptions_come_out_clean() {
    let terms = vec!["Alex Example".to_string(), "Sample Friend".to_string()];
    let s = Sanitizer::new(&terms);
    let rows = fixture_descriptions();
    assert!(rows.len() > 100, "fixtures found: {}", rows.len());
    let mut report = String::new();
    for (file, raw) in &rows {
        let out = s.clean(raw).text;
        if std::env::var_os("SHOW").is_some() {
            println!("{file:28} {raw:70} => {out}");
        }
        let findings = scan(file, &out, &s);
        if !findings.is_empty() {
            report.push_str(&format!("{raw} => {out}: {findings:?}\n"));
        }
    }
    assert!(report.is_empty(), "{report}");
}
