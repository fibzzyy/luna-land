use std::io::Write;
use std::path::{Path, PathBuf};

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct ConvertResult {
    pub output_dir: PathBuf,
    pub output_count: usize,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub summary_en: String,
    pub summary_id: String,
}

pub fn format_bytes(b: u64) -> String {
    if b >= 1024 * 1024 {
        format!("{:.2} MB", b as f64 / (1024.0 * 1024.0))
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

fn parent_dir(src: &Path) -> &Path {
    src.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

fn unique_output_path(src: &Path, suffix: &str, ext: &str) -> PathBuf {
    let parent = parent_dir(src);
    let stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("output");
    let first = parent.join(format!("{stem}{suffix}.{ext}"));
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let cand = parent.join(format!("{stem}{suffix}_{n}.{ext}"));
        if !cand.exists() {
            return cand;
        }
    }
    parent.join(format!("{stem}{suffix}_{}.{}", uuid::Uuid::new_v4().simple(), ext))
}

fn unique_output_dir(parent: &Path, base_name: &str) -> PathBuf {
    let first = parent.join(base_name);
    if !first.exists() {
        return first;
    }
    for n in 2..=999 {
        let cand = parent.join(format!("{base_name}_{n}"));
        if !cand.exists() {
            return cand;
        }
    }
    parent.join(format!("{base_name}_{}", uuid::Uuid::new_v4().simple()))
}

/// Composite RGBA images onto clean white (#FFFFFF) before JPEG encoding so transparent
/// PNG/WebP icons or stickers never turn into solid black backgrounds.
fn flatten_to_rgb8_white(img: &image::DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.to_rgb8();
    }
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut rgb = image::RgbImage::new(w, h);
    for (dst, src) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = src[3] as u16;
        let inv = 255 - a;
        dst[0] = ((src[0] as u16 * a + 255 * inv) / 255) as u8;
        dst[1] = ((src[1] as u16 * a + 255 * inv) / 255) as u8;
        dst[2] = ((src[2] as u16 * a + 255 * inv) / 255) as u8;
    }
    rgb
}

fn savings_label(in_b: u64, out_b: u64) -> String {
    if in_b == 0 {
        return String::new();
    }
    if out_b <= in_b {
        let pct = ((in_b - out_b) as f64 / in_b as f64 * 100.0).round() as i64;
        format!("-{pct}%")
    } else {
        let pct = ((out_b - in_b) as f64 / in_b as f64 * 100.0).round() as i64;
        format!("+{pct}%")
    }
}

/// Compress any supported image (JPG/PNG/WebP) into a JPEG at `quality` (10..=98).
pub fn compress_to_jpeg(src: &Path, quality: u8) -> Result<ConvertResult, String> {
    let q = quality.clamp(10, 98);
    let input_bytes = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let img = image::open(src).map_err(|e| format!("Failed to open image: {e}"))?;
    let rgb = flatten_to_rgb8_white(&img);

    let out_path = unique_output_path(src, &format!("_q{q}"), "jpg");
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, q);
    enc.encode_image(&rgb).map_err(|e| format!("JPEG encode failed: {e}"))?;
    std::fs::write(&out_path, &buf).map_err(|e| format!("Write failed: {e}"))?;

    let output_bytes = buf.len() as u64;
    let out_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.jpg");
    let sav = savings_label(input_bytes, output_bytes);
    let output_dir = parent_dir(&out_path).to_path_buf();
    Ok(ConvertResult {
        output_dir,
        output_count: 1,
        input_bytes,
        output_bytes,
        summary_en: format!("{out_name} · {} → {} ({sav})", format_bytes(input_bytes), format_bytes(output_bytes)),
        summary_id: format!("{out_name} · {} → {} ({sav})", format_bytes(input_bytes), format_bytes(output_bytes)),
    })
}

/// Convert any supported image (JPG/WebP/PNG) into lossless PNG.
pub fn convert_to_png(src: &Path) -> Result<ConvertResult, String> {
    let input_bytes = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let img = image::open(src).map_err(|e| format!("Failed to open image: {e}"))?;
    let out_path = unique_output_path(src, "_conv", "png");
    img.save_with_format(&out_path, image::ImageFormat::Png)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    let output_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    let out_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.png");
    let output_dir = parent_dir(&out_path).to_path_buf();
    Ok(ConvertResult {
        output_dir,
        output_count: 1,
        input_bytes,
        output_bytes,
        summary_en: format!("{out_name} · {}", format_bytes(output_bytes)),
        summary_id: format!("{out_name} · {}", format_bytes(output_bytes)),
    })
}

/// Convert any supported image (JPG/PNG/WebP) into lossless WebP (smaller than PNG, preserves alpha).
pub fn convert_to_webp(src: &Path) -> Result<ConvertResult, String> {
    let input_bytes = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let img = image::open(src).map_err(|e| format!("Failed to open image: {e}"))?;
    let out_path = unique_output_path(src, "_conv", "webp");
    img.save_with_format(&out_path, image::ImageFormat::WebP)
        .map_err(|e| format!("WebP encode failed: {e}"))?;
    let output_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    let out_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.webp");
    let sav = savings_label(input_bytes, output_bytes);
    let output_dir = parent_dir(&out_path).to_path_buf();
    Ok(ConvertResult {
        output_dir,
        output_count: 1,
        input_bytes,
        output_bytes,
        summary_en: format!("{out_name} · {} → {} ({sav})", format_bytes(input_bytes), format_bytes(output_bytes)),
        summary_id: format!("{out_name} · {} → {} ({sav})", format_bytes(input_bytes), format_bytes(output_bytes)),
    })
}

/// Wrap one or more images (JPG/PNG/WebP) into a clean multi-page PDF 1.4 using DCTDecode JPEG streams.
/// Preserves exact aspect ratio per page without stretching; 100% offline.
pub fn images_to_pdf(srcs: &[PathBuf], quality: u8) -> Result<ConvertResult, String> {
    if srcs.is_empty() {
        return Err("No images selected".into());
    }
    let q = quality.clamp(15, 95);
    let mut input_bytes = 0u64;
    let mut pages: Vec<(u32, u32, Vec<u8>)> = Vec::with_capacity(srcs.len());
    for src in srcs.iter().take(100) {
        input_bytes += std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
        let img = image::open(src).map_err(|e| format!("Failed to open image: {e}"))?;
        let rgb = flatten_to_rgb8_white(&img);
        let (w, h) = rgb.dimensions();
        if w == 0 || h == 0 {
            continue;
        }
        let mut jpeg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, q);
        enc.encode_image(&rgb).map_err(|e| format!("JPEG encode failed: {e}"))?;
        pages.push((w, h, jpeg));
    }
    if pages.is_empty() {
        return Err("Empty image".into());
    }

    let pdf_bytes = build_multi_image_pdf(&pages);
    let first = &srcs[0];
    let suffix = if pages.len() > 1 { "_merged" } else { "" };
    let out_path = unique_output_path(first, suffix, "pdf");
    std::fs::write(&out_path, &pdf_bytes).map_err(|e| format!("Write PDF failed: {e}"))?;
    let output_bytes = pdf_bytes.len() as u64;
    let out_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.pdf");
    let output_dir = parent_dir(&out_path).to_path_buf();
    let n = pages.len();
    let (summary_en, summary_id) = if n > 1 {
        (
            format!("{out_name} · {n} pages · {}", format_bytes(output_bytes)),
            format!("{out_name} · {n} halaman · {}", format_bytes(output_bytes)),
        )
    } else {
        (
            format!("{out_name} · {}", format_bytes(output_bytes)),
            format!("{out_name} · {}", format_bytes(output_bytes)),
        )
    };
    Ok(ConvertResult {
        output_dir,
        output_count: n,
        input_bytes,
        output_bytes,
        summary_en,
        summary_id,
    })
}

#[allow(dead_code)]
pub fn image_to_pdf(src: &Path, quality: u8) -> Result<ConvertResult, String> {
    images_to_pdf(&[src.to_path_buf()], quality)
}

fn build_multi_image_pdf(pages: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let total_jpeg: usize = pages.iter().map(|p| p.2.len()).sum();
    let mut out = Vec::with_capacity(total_jpeg + pages.len() * 512 + 512);
    let mut offsets: Vec<usize> = vec![0];
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");

    let push_obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, id: usize, body: &[u8]| {
        offsets.push(out.len());
        let _ = write!(out, "{id} 0 obj\n");
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };

    push_obj(&mut out, &mut offsets, 1, b"<< /Type /Catalog /Pages 2 0 R >>");

    // Each page uses 3 consecutive object IDs starting at 3: page_id, img_id, content_id
    let mut kids = String::new();
    for i in 0..pages.len() {
        if i > 0 {
            kids.push(' ');
        }
        let page_id = 3 + i * 3;
        kids.push_str(&format!("{page_id} 0 R"));
    }
    let pages_dict = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len());
    push_obj(&mut out, &mut offsets, 2, pages_dict.as_bytes());

    for (i, (w, h, jpeg)) in pages.iter().enumerate() {
        let page_id = 3 + i * 3;
        let img_id = page_id + 1;
        let content_id = page_id + 2;

        let scale = (842.0f64 / ((*w).max(*h) as f64)).min(1.0);
        let pw = (*w as f64 * scale).max(1.0);
        let ph = (*h as f64 * scale).max(1.0);

        let page_dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {content_id} 0 R >>"
        );
        push_obj(&mut out, &mut offsets, page_id, page_dict.as_bytes());

        offsets.push(out.len());
        let _ = write!(
            out,
            "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
            jpeg.len()
        );
        out.extend_from_slice(jpeg);
        out.extend_from_slice(b"\nendstream\nendobj\n");

        let content = format!("q\n{pw:.2} 0 0 {ph:.2} 0 0 cm\n/Im0 Do\nQ\n");
        let content_obj = format!(
            "<< /Length {} >>\nstream\n{}endstream",
            content.len(),
            content
        );
        push_obj(&mut out, &mut offsets, content_id, content_obj.as_bytes());
    }

    let xref_pos = out.len();
    let _ = writeln!(out, "xref\n0 {}", offsets.len());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        let _ = writeln!(out, "{off:010} 00000 n ");
    }
    let _ = write!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
        offsets.len()
    );
    out
}

/// Merge 2 or more PDF files into a single PDF without rasterizing (keeps text & vectors crisp).
pub fn merge_pdfs(srcs: &[PathBuf]) -> Result<ConvertResult, String> {
    use lopdf::{Document, Object, ObjectId, dictionary};
    use std::collections::BTreeMap;

    if srcs.len() < 2 {
        return Err("Select at least 2 PDF files to merge".into());
    }

    const MAX_MERGE_TOTAL_BYTES: u64 = 150 * 1024 * 1024;
    let mut input_bytes = 0u64;
    let mut max_id = 1u32;
    let mut documents_pages: Vec<(ObjectId, Object)> = Vec::new();
    let mut documents_objects: BTreeMap<ObjectId, Object> = BTreeMap::new();
    let mut merged = Document::with_version("1.5");

    for src in srcs.iter().take(50) {
        let sz = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
        input_bytes = input_bytes.saturating_add(sz);
        if input_bytes > MAX_MERGE_TOTAL_BYTES {
            return Err("Total PDF size exceeds 150 MB merge limit".into());
        }
        let mut doc = Document::load(src).map_err(|e| {
            let name = src.file_name().and_then(|s| s.to_str()).unwrap_or("PDF");
            format!("Failed reading {name}: {e}")
        })?;
        if doc.is_encrypted() {
            let name = src.file_name().and_then(|s| s.to_str()).unwrap_or("PDF");
            return Err(format!("{name} is password-protected/encrypted"));
        }
        doc.renumber_objects_with(max_id);
        max_id = doc.max_id + 1;

        for (_, object_id) in doc.get_pages() {
            if let Ok(obj) = doc.get_object(object_id) {
                documents_pages.push((object_id, obj.to_owned()));
            }
        }
        documents_objects.extend(doc.objects);
    }

    if documents_pages.is_empty() {
        return Err("No pages found in selected PDFs".into());
    }

    let mut catalog_object: Option<(ObjectId, Object)> = None;
    let mut pages_object: Option<(ObjectId, Object)> = None;

    for (object_id, object) in documents_objects {
        match object.type_name().unwrap_or("") {
            "Catalog" => {
                if catalog_object.is_none() {
                    catalog_object = Some((object_id, object));
                }
            }
            "Pages" => {
                if let Ok(dictionary) = object.as_dict() {
                    let mut dictionary = dictionary.clone();
                    if let Some((_, ref prev)) = pages_object {
                        if let Ok(old_dict) = prev.as_dict() {
                            dictionary.extend(old_dict);
                        }
                    }
                    pages_object = Some((
                        pages_object.as_ref().map(|(id, _)| *id).unwrap_or(object_id),
                        Object::Dictionary(dictionary),
                    ));
                }
            }
            "Page" | "Outlines" | "Outline" => {}
            _ => {
                merged.objects.insert(object_id, object);
            }
        }
    }

    let (pages_id, pages_obj) = pages_object.ok_or_else(|| "PDF missing Pages root".to_string())?;
    let (catalog_id, catalog_obj) = catalog_object.ok_or_else(|| "PDF missing Catalog root".to_string())?;

    let page_count = documents_pages.len();
    for (object_id, object) in &documents_pages {
        if let Ok(dict) = object.as_dict() {
            let mut dict = dict.clone();
            dict.set("Parent", pages_id);
            merged.objects.insert(*object_id, Object::Dictionary(dict));
        }
    }

    let mut pages_dict = pages_obj
        .as_dict()
        .cloned()
        .unwrap_or_else(|_| dictionary! {});
    pages_dict.set("Count", page_count as u32);
    pages_dict.set(
        "Kids",
        documents_pages
            .iter()
            .map(|(id, _)| Object::Reference(*id))
            .collect::<Vec<_>>(),
    );
    merged.objects.insert(pages_id, Object::Dictionary(pages_dict));

    let mut catalog_dict = catalog_obj
        .as_dict()
        .cloned()
        .unwrap_or_else(|_| dictionary! {});
    catalog_dict.set("Pages", pages_id);
    catalog_dict.remove(b"Outlines");
    merged.objects.insert(catalog_id, Object::Dictionary(catalog_dict));

    merged.trailer.set("Root", catalog_id);
    merged.max_id = merged.objects.keys().map(|(id, _)| *id).max().unwrap_or(0);
    merged.renumber_objects();
    merged.adjust_zero_pages();

    let out_path = unique_output_path(&srcs[0], "_merged", "pdf");
    merged
        .save(&out_path)
        .map_err(|e| format!("Failed saving merged PDF: {e}"))?;
    let output_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    let out_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("merged.pdf");
    let output_dir = parent_dir(&out_path).to_path_buf();
    let file_n = srcs.len().min(50);
    Ok(ConvertResult {
        output_dir,
        output_count: 1,
        input_bytes,
        output_bytes,
        summary_en: format!("{out_name} · {file_n} files ({page_count} pages) · {}", format_bytes(output_bytes)),
        summary_id: format!("{out_name} · {file_n} file ({page_count} hal) · {}", format_bytes(output_bytes)),
    })
}

/// Convert a PDF file into per-page compressed JPEG images using native Windows.Data.Pdf.
#[cfg(windows)]
pub fn pdf_to_jpg(src: &Path, quality: u8) -> Result<ConvertResult, String> {
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream, InputStreamOptions};
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows_core::HSTRING;

    struct ComGuard(bool);
    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    let q = quality.clamp(15, 95);
    let input_bytes = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let abs = std::fs::canonicalize(src).unwrap_or_else(|_| src.to_path_buf());
    let raw = abs.to_string_lossy();
    let path_str = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
    };

    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
    let _com = ComGuard(com_ok);

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&path_str))
        .map_err(|e| format!("Open PDF failed: {e}"))?
        .get()
        .map_err(|e| format!("Load PDF file failed: {e}"))?;
    let doc = PdfDocument::LoadFromFileAsync(&file)
        .map_err(|e| format!("Parse PDF failed: {e}"))?
        .get()
        .map_err(|e| format!("PDF invalid or password-protected: {e}"))?;

    let page_count = doc.PageCount().map_err(|e| format!("PageCount failed: {e}"))?;
    if page_count == 0 {
        return Err("PDF has 0 pages".into());
    }
    let max_pages = page_count.min(40);
    let parent = parent_dir(src);
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("document");
    let out_dir = if max_pages > 1 {
        let folder = unique_output_dir(parent, &format!("{stem}_jpg"));
        std::fs::create_dir_all(&folder).map_err(|e| format!("Create output folder failed: {e}"))?;
        folder
    } else {
        parent.to_path_buf()
    };

    let mut total_out_bytes = 0u64;
    let mut written = 0usize;

    for idx in 0..max_pages {
        let page = doc.GetPage(idx).map_err(|e| format!("GetPage {idx} failed: {e}"))?;
        let sz = page.Size().map_err(|e| format!("Page size failed: {e}"))?;
        let opts = PdfPageRenderOptions::new().map_err(|e| format!("RenderOptions failed: {e}"))?;
        let scale = (2.0f32).min(2200.0 / sz.Width.max(sz.Height).max(1.0));
        let _ = opts.SetDestinationWidth(((sz.Width * scale).round() as u32).max(1));
        let _ = opts.SetDestinationHeight(((sz.Height * scale).round() as u32).max(1));

        let stream = InMemoryRandomAccessStream::new().map_err(|e| format!("Stream failed: {e}"))?;
        page.RenderWithOptionsToStreamAsync(&stream, &opts)
            .map_err(|e| format!("Render page failed: {e}"))?
            .get()
            .map_err(|e| format!("Render wait failed: {e}"))?;

        let size = stream.Size().map_err(|e| format!("Stream size failed: {e}"))? as u32;
        if size == 0 {
            continue;
        }
        let input_stream = stream.GetInputStreamAt(0).map_err(|e| format!("Seek stream failed: {e}"))?;
        let reader = DataReader::CreateDataReader(&input_stream).map_err(|e| format!("Reader failed: {e}"))?;
        let _ = reader.SetInputStreamOptions(InputStreamOptions::ReadAhead);
        let loaded = reader
            .LoadAsync(size)
            .map_err(|e| format!("LoadAsync failed: {e}"))?
            .get()
            .map_err(|e| format!("Load wait failed: {e}"))?;
        let mut png_bytes = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut png_bytes).map_err(|e| format!("ReadBytes failed: {e}"))?;

        let decoded = image::load_from_memory(&png_bytes).map_err(|e| format!("Decode page failed: {e}"))?;
        let rgb = flatten_to_rgb8_white(&decoded);
        let mut jpg_buf = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg_buf, q);
        enc.encode_image(&rgb).map_err(|e| format!("Encode JPG failed: {e}"))?;

        let out_file = if max_pages == 1 {
            unique_output_path(src, &format!("_q{q}"), "jpg")
        } else {
            out_dir.join(format!("{stem}_p{:02}.jpg", idx + 1))
        };
        std::fs::write(&out_file, &jpg_buf).map_err(|e| format!("Write page failed: {e}"))?;
        total_out_bytes += jpg_buf.len() as u64;
        written += 1;
    }

    if written == 0 {
        return Err("No pages could be rendered from PDF".into());
    }

    let (summary_en, summary_id) = if page_count > max_pages {
        (
            format!("{written}/{page_count} JPG pages (first {max_pages}) · {}", format_bytes(total_out_bytes)),
            format!("{written}/{page_count} halaman JPG ({max_pages} pertama) · {}", format_bytes(total_out_bytes)),
        )
    } else {
        (
            format!("{written} JPG page(s) · {}", format_bytes(total_out_bytes)),
            format!("{written} halaman JPG · {}", format_bytes(total_out_bytes)),
        )
    };

    Ok(ConvertResult {
        output_dir: out_dir,
        output_count: written,
        input_bytes,
        output_bytes: total_out_bytes,
        summary_en,
        summary_id,
    })
}

#[cfg(not(windows))]
pub fn pdf_to_jpg(_src: &Path, _quality: u8) -> Result<ConvertResult, String> {
    Err("PDF to JPG uses Windows native PDF engine".into())
}

#[cfg(windows)]
fn normalize_win_path(p: &Path) -> String {
    let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let raw = abs.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
    }
}

#[cfg(windows)]
fn drain_pipe_bounded<R: std::io::Read + Send + 'static>(mut pipe: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let Some(ref mut r) = pipe else {
            return buf;
        };
        let mut tmp = [0u8; 4096];
        const MAX_CAP: usize = 64 * 1024;
        loop {
            match r.read(&mut tmp) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if buf.len() < MAX_CAP {
                        let take = n.min(MAX_CAP - buf.len());
                        buf.extend_from_slice(&tmp[..take]);
                    }
                }
            }
        }
        buf
    })
}

#[cfg(windows)]
fn wait_child_bounded(
    mut child: std::process::Child,
    timeout: std::time::Duration,
    timeout_msg: &str,
) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), String> {
    use std::time::{Duration, Instant};
    let out_h = drain_pipe_bounded(child.stdout.take());
    let err_h = drain_pipe_bounded(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out_h.join();
                    let _ = err_h.join();
                    return Err(timeout_msg.to_string());
                }
                std::thread::sleep(Duration::from_millis(120));
            }
            Err(e) => return Err(format!("Process wait failed: {e}")),
        }
    };
    let stdout = out_h.join().unwrap_or_default();
    let stderr = err_h.join().unwrap_or_default();
    Ok((status, stdout, stderr))
}

#[cfg(windows)]
fn run_hidden_ps_office(script: &str, src: &str, dst: &str, missing_msg: &str) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("LUNA_SRC", src)
        .env("LUNA_DST", dst)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed launching converter: {e}"))?;

    let (status, out_b, err_b) =
        wait_child_bounded(child, Duration::from_secs(90), "Conversion timed out (90s)")?;
    if status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&err_b).trim().to_string();
    let stdout = String::from_utf8_lossy(&out_b).trim().to_string();
    let combined = format!("{stdout} {stderr}");
    if combined.contains("NO_OFFICE")
        || combined.contains("80040154")
        || combined.contains("800401F3")
        || combined.contains("Retrieving the COM class factory")
    {
        return Err(missing_msg.to_string());
    }
    let short = stderr
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("Conversion failed")
        .chars()
        .take(120)
        .collect::<String>();
    Err(short)
}

#[cfg(windows)]
fn try_word_pdf_reflow(src: &Path, out_path: &Path) -> Result<u64, String> {
    let src_str = normalize_win_path(src);
    let dst_parent = normalize_win_path(parent_dir(out_path));
    let dst_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.docx");
    let dst_str = format!(r"{dst_parent}\{dst_name}");

    let script = r#"
$ErrorActionPreference = 'Stop'
$word = $null
$doc = $null
try {
    try { $word = New-Object -ComObject Word.Application } catch { Write-Output 'NO_OFFICE'; exit 2 }
    if ([double]$word.Version -lt 16.0) { Write-Output 'OLD_OFFICE'; exit 3 }
    $word.AutomationSecurity = 3
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.ScreenUpdating = $false
    $doc = $word.Documents.Open($env:LUNA_SRC, $false, $true, $false)
    $doc.SaveAs2($env:LUNA_DST, 16)
} finally {
    if ($doc -ne $null) { try { $doc.Close($false) } catch {} }
    if ($word -ne $null) { try { $word.Quit($false) } catch {} }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
"#;
    run_hidden_ps_office(script, &src_str, &dst_str, "NO_OFFICE")?;
    let sz = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    if sz == 0 {
        return Err("Empty DOCX output".into());
    }
    Ok(sz)
}

#[cfg(windows)]
static PDF2DOCX_INSTALL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(windows)]
fn ensure_pdf2docx_engine(data_dir: &Path, en: bool) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    let _guard = PDF2DOCX_INSTALL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let base = data_dir.join("tools").join("pdf2docx");
    let py = base.join("python.exe");
    let ready = base.join(".ready");
    if py.is_file() && ready.is_file() {
        return Ok(py);
    }

    let staging = data_dir.join("tools").join("pdf2docx.staging");
    let _ = std::fs::remove_dir_all(&staging);
    let _ = std::fs::create_dir_all(&staging);
    let staging_str = normalize_win_path(&staging);
    let script = r#"
$ErrorActionPreference = 'Stop'
$base = $env:LUNA_TOOL_DIR
New-Item -ItemType Directory -Force $base | Out-Null
$py = Join-Path $base 'python.exe'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$zip = Join-Path $base 'py311.zip'
Invoke-WebRequest -UseBasicParsing -Uri 'https://www.python.org/ftp/python/3.11.9/python-3.11.9-embed-amd64.zip' -OutFile $zip
Expand-Archive -Path $zip -DestinationPath $base -Force
Remove-Item $zip -Force -ErrorAction SilentlyContinue
$pth = Join-Path $base 'python311._pth'
$lines = Get-Content $pth | ForEach-Object { if ($_ -eq '#import site') { 'import site' } else { $_ } }
$lines += 'Lib\site-packages'
Set-Content -Path $pth -Value $lines -Encoding ASCII
$getpip = Join-Path $base 'get-pip.py'
Invoke-WebRequest -UseBasicParsing -Uri 'https://bootstrap.pypa.io/get-pip.py' -OutFile $getpip
& $py $getpip --no-warn-script-location --quiet
if ($LASTEXITCODE -ne 0) { throw "get-pip failed ($LASTEXITCODE)" }
Remove-Item $getpip -Force -ErrorAction SilentlyContinue
& $py -m pip install --no-cache-dir --no-warn-script-location --only-binary=:all: --quiet pdf2docx==0.5.8
if ($LASTEXITCODE -ne 0) { throw "pip install failed ($LASTEXITCODE)" }
& $py -c "import pdf2docx"
if ($LASTEXITCODE -ne 0) { throw "pdf2docx verify failed ($LASTEXITCODE)" }
Set-Content -Path (Join-Path $base '.ready') -Value 'ok' -Encoding ASCII
"#;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script])
        .env("LUNA_TOOL_DIR", &staging_str)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Engine installer failed: {e}"))?;

    let timeout_msg = if en {
        "Engine download timed out. Check internet and retry."
    } else {
        "Unduh engine timeout. Cek internet lalu coba lagi."
    };
    let (status, _, err_b) = match wait_child_bounded(child, Duration::from_secs(240), timeout_msg) {
        Ok(res) => res,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };
    if !status.success() || !staging.join("python.exe").is_file() || !staging.join(".ready").is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        let stderr = String::from_utf8_lossy(&err_b);
        let msg = stderr
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("Failed setting up PDF to Word engine")
            .chars()
            .take(120)
            .collect::<String>();
        return Err(msg);
    }
    let _ = std::fs::remove_dir_all(&base);
    std::fs::rename(&staging, &base).map_err(|e| {
        let _ = std::fs::remove_dir_all(&staging);
        format!("Finalize engine failed: {e}")
    })?;
    Ok(py)
}

#[cfg(windows)]
fn run_pdf2docx_process(py: &Path, src: &Path, out_path: &Path) -> Result<u64, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Duration;

    let src_str = normalize_win_path(src);
    let dst_parent = normalize_win_path(parent_dir(out_path));
    let dst_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.docx");
    let dst_str = format!(r"{dst_parent}\{dst_name}");

    let code = "import os\nfrom pdf2docx import Converter\ncv = Converter(os.environ['LUNA_SRC'])\ncv.convert(os.environ['LUNA_DST'])\ncv.close()\n";
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let child = Command::new(py)
        .args(["-c", code])
        .env("LUNA_SRC", &src_str)
        .env("LUNA_DST", &dst_str)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Failed launching pdf2docx: {e}"))?;

    let (status, _, err_b) =
        wait_child_bounded(child, Duration::from_secs(120), "PDF to Word timed out (120s)")?;
    if !status.success() {
        let _ = std::fs::remove_file(out_path);
        let stderr = String::from_utf8_lossy(&err_b);
        let msg = stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("PDF to Word conversion failed")
            .chars()
            .take(120)
            .collect::<String>();
        return Err(msg);
    }

    let sz = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    if sz == 0 {
        let _ = std::fs::remove_file(out_path);
        return Err("pdf2docx produced an empty file".into());
    }
    Ok(sz)
}

/// Convert PDF to editable Word (.docx) preserving images, logos, tables, and alignment:
/// - Tier 1: Microsoft Word 2016+/365 native PDF Reflow (0 MB download).
/// - Tier 2: On-demand isolated `pdf2docx` + PyMuPDF child process in `%LOCALAPPDATA%\Lunare\tools\pdf2docx\`
///   (EXE stays < 5 MB, RAM only rises during conversion and returns to 0 MB immediately when done).
#[cfg(windows)]
pub fn pdf_to_word(src: &Path, data_dir: &Path, en: bool) -> Result<ConvertResult, String> {
    let input_bytes = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let out_path = unique_output_path(src, "", "docx");
    let dst_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.docx");
    let output_dir = parent_dir(&out_path).to_path_buf();

    if let Ok(output_bytes) = try_word_pdf_reflow(src, &out_path) {
        return Ok(ConvertResult {
            output_dir,
            output_count: 1,
            input_bytes,
            output_bytes,
            summary_en: format!("{dst_name} · {}", format_bytes(output_bytes)),
            summary_id: format!("{dst_name} · {}", format_bytes(output_bytes)),
        });
    }
    let _ = std::fs::remove_file(&out_path);

    let py = ensure_pdf2docx_engine(data_dir, en)?;
    let output_bytes = run_pdf2docx_process(&py, src, &out_path)?;
    Ok(ConvertResult {
        output_dir,
        output_count: 1,
        input_bytes,
        output_bytes,
        summary_en: format!("{dst_name} · {}", format_bytes(output_bytes)),
        summary_id: format!("{dst_name} · {}", format_bytes(output_bytes)),
    })
}

#[cfg(not(windows))]
pub fn pdf_to_word(_src: &Path, _data_dir: &Path, _en: bool) -> Result<ConvertResult, String> {
    Err("PDF to Word requires Windows".into())
}

/// Convert Word (.docx/.doc/.rtf) or PowerPoint (.pptx/.ppt) to pixel-perfect PDF via Microsoft Office.
#[cfg(windows)]
pub fn office_to_pdf(src: &Path, en: bool) -> Result<ConvertResult, String> {
    let input_bytes = std::fs::metadata(src).map(|m| m.len()).unwrap_or(0);
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if matches!(ext.as_str(), "docm" | "dotm" | "pptm" | "potm" | "xlsm") {
        return Err(if en {
            "Macro-enabled Office files are blocked for security."
        } else {
            "File Office bermakro diblokir demi keamanan."
        }
        .into());
    }
    let is_ppt = matches!(ext.as_str(), "ppt" | "pptx" | "ppsx");

    let src_str = normalize_win_path(src);
    let out_path = unique_output_path(src, "", "pdf");
    let dst_parent = normalize_win_path(parent_dir(&out_path));
    let dst_name = out_path.file_name().and_then(|s| s.to_str()).unwrap_or("output.pdf");
    let dst_str = format!(r"{dst_parent}\{dst_name}");

    let (script, missing) = if is_ppt {
        (
            r#"
$ErrorActionPreference = 'Stop'
$ppt = $null
$pres = $null
$wasVisible = $false
$prevSec = $null
try {
    try { $ppt = New-Object -ComObject PowerPoint.Application } catch { Write-Output 'NO_OFFICE'; exit 2 }
    $wasVisible = ($ppt.Visible -ne 0)
    $prevSec = $ppt.AutomationSecurity
    $ppt.AutomationSecurity = 3
    $pres = $ppt.Presentations.Open($env:LUNA_SRC, 1, 0, 0)
    $pres.SaveAs($env:LUNA_DST, 32)
} finally {
    if ($pres -ne $null) { try { $pres.Close() } catch {} }
    if ($ppt -ne $null) {
        if ($prevSec -ne $null) { try { $ppt.AutomationSecurity = $prevSec } catch {} }
        if ((-not $wasVisible) -and ($ppt.Presentations.Count -eq 0)) { try { $ppt.Quit() } catch {} }
    }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
"#,
            if en {
                "Requires Microsoft PowerPoint installed on this PC"
            } else {
                "Butuh Microsoft PowerPoint terinstall di PC untuk fitur ini"
            },
        )
    } else {
        (
            r#"
$ErrorActionPreference = 'Stop'
$word = $null
$doc = $null
try {
    try { $word = New-Object -ComObject Word.Application } catch { Write-Output 'NO_OFFICE'; exit 2 }
    $word.AutomationSecurity = 3
    $word.Visible = $false
    $word.DisplayAlerts = 0
    $word.ScreenUpdating = $false
    $doc = $word.Documents.Open($env:LUNA_SRC, $false, $true, $false)
    $doc.ExportAsFixedFormat($env:LUNA_DST, 17)
} finally {
    if ($doc -ne $null) { try { $doc.Close($false) } catch {} }
    if ($word -ne $null) { try { $word.Quit($false) } catch {} }
    [GC]::Collect()
    [GC]::WaitForPendingFinalizers()
}
"#,
            if en {
                "Requires Microsoft Word installed on this PC"
            } else {
                "Butuh Microsoft Word terinstall di PC untuk fitur ini"
            },
        )
    };

    if let Err(e) = run_hidden_ps_office(script, &src_str, &dst_str, missing) {
        let _ = std::fs::remove_file(&out_path);
        return Err(e);
    }

    let output_bytes = std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    if output_bytes == 0 {
        return Err("Office did not produce a PDF file".into());
    }
    let output_dir = parent_dir(&out_path).to_path_buf();
    Ok(ConvertResult {
        output_dir,
        output_count: 1,
        input_bytes,
        output_bytes,
        summary_en: format!("{dst_name} · {}", format_bytes(output_bytes)),
        summary_id: format!("{dst_name} · {}", format_bytes(output_bytes)),
    })
}

#[cfg(not(windows))]
pub fn office_to_pdf(_src: &Path, _en: bool) -> Result<ConvertResult, String> {
    Err("Office to PDF requires Windows Microsoft Office".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_test_png(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        let mut img = image::RgbImage::new(160, 120);
        for (x, y, px) in img.enumerate_pixels_mut() {
            *px = image::Rgb([
                ((x * 255) / 160) as u8,
                ((y * 255) / 120) as u8,
                (((x + y) * 127) / 280) as u8,
            ]);
        }
        img.save(&p).unwrap();
        p
    }

    #[test]
    fn compress_jpeg_respects_quality_levels() {
        let dir = std::env::temp_dir().join(format!("luna_ft_q_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = make_test_png(&dir, "sample.png");
        let lo = compress_to_jpeg(&src, 45).unwrap();
        let hi = compress_to_jpeg(&src, 90).unwrap();
        assert_eq!(lo.output_count, 1);
        assert!(lo.output_bytes < hi.output_bytes, "q45 ({}) should be smaller than q90 ({})", lo.output_bytes, hi.output_bytes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transparent_png_flattens_to_white_not_black() {
        let mut rgba = image::RgbaImage::new(4, 4);
        for px in rgba.pixels_mut() {
            *px = image::Rgba([0, 0, 0, 0]);
        }
        let rgb = flatten_to_rgb8_white(&image::DynamicImage::ImageRgba8(rgba));
        assert_eq!(rgb.get_pixel(0, 0).0, [255, 255, 255]);
    }

    #[test]
    fn image_to_pdf_produces_valid_pdf_and_preserves_aspect() {
        let dir = std::env::temp_dir().join(format!("luna_ft_pdf_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("banner.png");
        let img = image::RgbImage::new(1684, 100);
        img.save(&p).unwrap();
        let res = image_to_pdf(&p, 75).unwrap();
        let pdf_path = dir.join("banner.pdf");
        let bytes = std::fs::read(&pdf_path).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(bytes.starts_with(b"%PDF-1.4\n"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        assert!(text.contains("/MediaBox [0 0 842.00 50.00]"), "expected preserved 842x50 MediaBox, got: {}", &text[..text.len().min(300)]);
        assert_eq!(res.output_count, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_to_png_roundtrips_cleanly() {
        let dir = std::env::temp_dir().join(format!("luna_ft_png_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = make_test_png(&dir, "pic.png");
        let jpg = compress_to_jpeg(&src, 80).unwrap();
        let jpg_path = jpg.output_dir.join("pic_q80.jpg");
        let png = convert_to_png(&jpg_path).unwrap();
        assert_eq!(png.output_count, 1);
        assert!(png.output_bytes > 100);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn convert_to_webp_and_multi_img_pdf_and_merge_pdfs_work() {
        let dir = std::env::temp_dir().join(format!("luna_ft_full_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let p1 = make_test_png(&dir, "a.png");
        let p2 = make_test_png(&dir, "b.png");

        let webp = convert_to_webp(&p1).unwrap();
        assert_eq!(webp.output_count, 1);
        assert!(webp.output_bytes > 40);

        let multi = images_to_pdf(&[p1.clone(), p2.clone()], 75).unwrap();
        assert_eq!(multi.output_count, 2);

        let pdf1 = image_to_pdf(&p1, 75).unwrap();
        let pdf2 = image_to_pdf(&p2, 75).unwrap();
        let f1 = pdf1.output_dir.join("a.pdf");
        let f2 = pdf2.output_dir.join("b.pdf");
        let merged = merge_pdfs(&[f1, f2]).unwrap();
        assert_eq!(merged.output_count, 1);
        let merged_doc = lopdf::Document::load(merged.output_dir.join("a_merged.pdf")).unwrap();
        assert_eq!(merged_doc.get_pages().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
