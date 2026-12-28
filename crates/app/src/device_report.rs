use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::Value;

use crate::system;

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Json,
    Csv,
    Markdown,
}

const FIELDS: [&str; 8] = ["name", "kind", "connection", "upstream", "current", "maximum", "details", "note"];

pub fn save(report: &Value, format: Format) -> io::Result<PathBuf> {
    let (content, extension) = match format {
        Format::Json => (serde_json::to_string_pretty(&without_handles(report))?, "json"),
        Format::Csv => (table(report, true), "csv"),
        Format::Markdown => (table(report, false), "md"),
    };
    let folder = system().folders().downloads.as_deref().ok_or(io::ErrorKind::NotFound)?;
    std::fs::create_dir_all(folder)?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let path = folder.join(format!("vstack-devices-{time}.{extension}"));
    let mut file = std::fs::File::create_new(&path)?;
    if let Err(error) = file.write_all(content.as_bytes()) {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }
    Ok(path)
}

/// Without what only ejecting needs, which may hold a serial number.
fn without_handles(report: &Value) -> Value {
    let mut report = report.clone();
    for row in report["rows"].as_array_mut().into_iter().flatten() {
        if let Some(row) = row.as_object_mut() {
            row.remove("eject");
        }
    }
    report
}

fn table(report: &Value, csv: bool) -> String {
    let mut result = if csv {
        FIELDS.join(",") + "\n"
    } else {
        format!("| {} |\n| {} |\n", FIELDS.join(" | "), ["---"; FIELDS.len()].join(" | "))
    };
    for row in report["rows"].as_array().into_iter().flatten() {
        let cells = FIELDS.map(|key| {
            let mut value = row[key].as_str().unwrap_or_default().to_string();
            // What else is known about it goes with the details.
            if key == "details" {
                for fact in row["facts"].as_array().into_iter().flatten() {
                    if let (Some(label), Some(text)) = (fact[0].as_str(), fact[1].as_str()) {
                        if !value.is_empty() {
                            value.push_str(" · ");
                        }
                        let _ = write!(value, "{label}: {text}");
                    }
                }
            }
            if csv {
                let formula =
                    value.trim_start_matches([' ', '\r', '\n']).starts_with(['=', '+', '-', '@', '\t']);
                format!("\"{}{}\"", if formula { "'" } else { "" }, value.replace('"', "\"\""))
            } else {
                value.replace('\\', "\\\\").replace('|', "\\|").replace(['\n', '\r'], " ")
            }
        });
        if csv {
            let _ = writeln!(result, "{}", cells.join(","));
        } else {
            let _ = writeln!(result, "| {} |", cells.join(" | "));
        }
    }
    result
}

#[test]
fn a_device_name_cannot_become_a_csv_formula() {
    let report = serde_json::json!({"rows": [{"name": "=1+2", "kind": "x|y"}]});
    assert!(table(&report, true).contains("\"'=1+2\","));
    assert!(table(&report, false).contains("x\\|y"));
    let drive = serde_json::json!({"rows": [{"name": "stick", "eject": "USBSTOR\\SERIAL"}]});
    assert!(without_handles(&drive)["rows"][0]["eject"].is_null());
}
