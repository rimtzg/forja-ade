use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Tipo de archivo multimedia reconocido por el visor integrado.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Pdf,
    Unsupported,
}

/// Metadatos básicos de un archivo de imagen o documento PDF.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MediaMetadata {
    pub path: String,
    pub file_name: String,
    pub kind: MediaKind,
    pub size_bytes: u64,
    pub extension: String,
    pub page_count: Option<usize>,
}

/// Clasifica la ruta según su extensión en `Image`, `Pdf` o `Unsupported`.
pub fn classify_media_path(path: &Path) -> MediaKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => MediaKind::Image,
        "pdf" => MediaKind::Pdf,
        _ => MediaKind::Unsupported,
    }
}

/// Formatea un tamaño en bytes a una cadena legible (`B`, `KB`, `MB`).
pub fn format_byte_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Estima el número de páginas de un PDF contando `/Type /Page` (excluyendo `/Type /Pages`).
pub fn estimate_pdf_pages(path: &Path) -> Option<usize> {
    let bytes = std::fs::read(path).ok()?;
    if !bytes.starts_with(b"%PDF") {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let mut count = 0usize;
    let mut rest = text.as_ref();
    while let Some(pos) = rest.find("/Type") {
        let after = rest[pos + 5..].trim_start();
        if let Some(after_page) = after.strip_prefix("/Page") {
            let next_byte = after_page.as_bytes().first().copied();
            if next_byte != Some(b's') {
                count += 1;
            }
        }
        rest = &rest[pos + 5..];
    }
    Some(count.max(1))
}

/// Inspecciona un archivo multimedia o PDF y devuelve sus metadatos.
pub fn inspect_media_file(path: &Path) -> anyhow::Result<MediaMetadata> {
    let meta = std::fs::metadata(path)
        .map_err(|err| anyhow::anyhow!("No se pudo leer {:?}: {err}", path))?;
    if !meta.is_file() {
        anyhow::bail!("La ruta no corresponde a un archivo: {}", path.display());
    }
    let kind = classify_media_path(path);
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archivo")
        .to_string();
    let page_count = if kind == MediaKind::Pdf {
        estimate_pdf_pages(path)
    } else {
        None
    };

    Ok(MediaMetadata {
        path: path.to_string_lossy().into_owned(),
        file_name,
        kind,
        size_bytes: meta.len(),
        extension,
        page_count,
    })
}

/// Renderiza la página `page` (1-indexada) de `pdf_path` a PNG dentro de `out_dir`.
pub fn render_pdf_page_to_png(
    pdf_path: &Path,
    page: usize,
    out_dir: &Path,
) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(out_dir)?;
    let page = page.max(1);
    let prefix = out_dir.join(format!("page-{page}"));
    let out_png = out_dir.join(format!("page-{page}.png"));

    if let Ok(status) = Command::new("pdftoppm")
        .args(["-png", "-r", "150", "-f", &page.to_string(), "-l", &page.to_string(), "-singlefile"])
        .arg(pdf_path)
        .arg(&prefix)
        .status()
        && status.success()
        && out_png.exists()
    {
        return Ok(out_png);
    }

    if cfg!(target_os = "macos") {
        if let Ok(status) = Command::new("sips")
            .args(["-s", "format", "png"])
            .arg(pdf_path)
            .arg("--out")
            .arg(&out_png)
            .status()
            && status.success()
            && out_png.exists()
        {
            return Ok(out_png);
        }

        if let Ok(status) = Command::new("qlmanage")
            .args(["-t", "-s", "1600", "-o"])
            .arg(out_dir)
            .arg(pdf_path)
            .status()
            && status.success()
        {
            if let Some(name) = pdf_path.file_name().and_then(|n| n.to_str()) {
                let ql_png = out_dir.join(format!("{name}.png"));
                if ql_png.exists() {
                    return Ok(ql_png);
                }
            }
        }
    }

    anyhow::bail!(
        "No se pudo renderizar el PDF a PNG (instala `pdftoppm`/Poppler o usa macOS `sips`)"
    )
}

/// Abre un archivo multimedia/PDF con el visor predeterminado del sistema operativo.
pub fn open_in_system_viewer(path: &Path) -> anyhow::Result<()> {
    if cfg!(target_os = "macos") {
        Command::new("open").arg(path).spawn()?;
    } else if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .spawn()?;
    } else {
        Command::new("xdg-open").arg(path).spawn()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn classifies_image_pdf_and_unsupported_extensions() {
        assert_eq!(classify_media_path(Path::new("logo.PNG")), MediaKind::Image);
        assert_eq!(classify_media_path(Path::new("foto.webp")), MediaKind::Image);
        assert_eq!(classify_media_path(Path::new("spec.pdf")), MediaKind::Pdf);
        assert_eq!(
            classify_media_path(Path::new("main.rs")),
            MediaKind::Unsupported
        );
    }

    #[test]
    fn inspects_media_file_and_estimates_pdf_pages() {
        let dir = tempdir().unwrap();
        let pdf = dir.path().join("doc.pdf");
        std::fs::write(
            &pdf,
            b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 2 >> endobj\n2 0 obj << /Type /Page >> endobj\n3 0 obj << /Type /Page >> endobj\n",
        )
        .unwrap();

        let meta = inspect_media_file(&pdf).unwrap();
        assert_eq!(meta.kind, MediaKind::Pdf);
        assert_eq!(meta.file_name, "doc.pdf");
        assert_eq!(meta.page_count, Some(2));
        assert!(meta.size_bytes > 0);
        assert_eq!(format_byte_size(512), "512 B");
        assert_eq!(format_byte_size(2048), "2.0 KB");
    }
}
