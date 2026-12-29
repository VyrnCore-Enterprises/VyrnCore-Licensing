//! Saving exports and attachments: always into Downloads, never over an existing file.
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{fs::OpenOptions, io::Write, path::Path};
use tauri::Manager;

/// Only documents and images: a saved file must not be something that runs.
const EXTENSIONS: [&str; 6] = ["csv", "pdf", "png", "jpg", "jpeg", "webp"];
const DEVICES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// A bare, portable file name, whatever the server or an uploader called it.
fn safe_name(name: &str) -> Result<(String, String), String> {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " ._-()".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let (stem, extension) = cleaned.rsplit_once('.').ok_or("File senza estensione")?;
    let extension = extension.to_ascii_lowercase();
    if !EXTENSIONS.contains(&extension.as_str()) {
        return Err("Tipo di file non consentito".into());
    }
    let mut stem: String = stem.trim_matches([' ', '.']).chars().take(100).collect();
    let first = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let numbered = first.len() == 4
        && (first.starts_with("COM") || first.starts_with("LPT"))
        && first.ends_with(|c: char| c.is_ascii_digit());
    if stem.is_empty() || DEVICES.contains(&first.as_str()) || numbered {
        stem.insert(0, '_');
    }
    Ok((stem, extension))
}

fn write_new(folder: &Path, name: &str, data: &[u8]) -> Result<String, String> {
    let (stem, extension) = safe_name(name)?;
    for n in 1..1000 {
        let file_name = match n {
            1 => format!("{stem}.{extension}"),
            _ => format!("{stem} ({n}).{extension}"),
        };
        let path = folder.join(file_name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(data).map_err(|e| e.to_string())?;
                return Ok(path.display().to_string());
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Impossibile salvare il file: {e}")),
        }
    }
    Err("Troppi file con lo stesso nome".into())
}

#[tauri::command]
pub async fn save_file(
    app: tauri::AppHandle,
    file_name: String,
    data_base64: String,
) -> Result<String, String> {
    let data = STANDARD.decode(data_base64).map_err(|e| e.to_string())?;
    let folder = app.path().download_dir().map_err(|e| e.to_string())?;
    write_new(&folder, &file_name, &data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_inside_the_folder_and_cannot_run() {
        assert_eq!(
            safe_name("..\\..\\x/y.PDF").unwrap(),
            ("_.._x_y".into(), "pdf".into())
        );
        assert_eq!(safe_name("CON.csv").unwrap().0, "_CON");
        assert_eq!(safe_name("com1.pdf").unwrap().0, "_com1");
        for name in ["run.exe", "script.bat", "noextension", "a.pdf.lnk"] {
            assert!(safe_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn an_existing_file_is_never_overwritten() {
        let folder = std::env::temp_dir().join(format!("commerce-save-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let first = write_new(&folder, "r.csv", b"a").unwrap();
        let second = write_new(&folder, "r.csv", b"b").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"a");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
