//! Built-in native preview providers (`MathPreviewProvider`, `PdfPageProvider`, and
//! `CodePreviewProvider`) backed by `blocksuite-preview` (RaTeX + Hayro + Merman + Typst).

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Once, OnceLock, RwLock},
};

use blocksuite_preview::{
    RasterOptions,
    math::{MathDisplayMode, MathRenderOptions, render_latex_rgba},
    mermaid::{MermaidOptions, MermaidRenderer, MermaidTheme},
    pdf::{HayroPdfRenderer, PdfPageRenderer, PdfRenderRequest},
    typst_world::InMemoryTypstWorld,
};
use ui::Hsla;

use crate::theme::PlaygroundTheme;

use super::{
    CodePreviewKind, CodePreviewProvider, CodePreviewResult, CodePreviewSlot, MathPreviewProvider,
    MathRenderResult, MathRenderSlot, PdfPageCount, PdfPageProvider, PdfPreviewPage,
    code_preview::{has_code_preview_provider, has_math_preview_provider, has_pdf_page_provider},
    preview::{
        hsla_to_css_hex, rgba_buffer_to_render_image, shared_font_pool, shared_svg_rasterizer,
    },
    register_code_preview_provider, register_math_preview_provider, register_pdf_page_provider,
};

type MathKey = (String, bool, u32, String, u32);
type PdfPageKey = (String, usize, u32);
type CodePreviewKey = (CodePreviewKind, String, bool, u32);

struct NativeMathPreviewProvider;

impl MathPreviewProvider for NativeMathPreviewProvider {
    fn render_math(
        &self,
        latex: &str,
        display: bool,
        font_size_pt: f32,
        color: Hsla,
        dpr: f32,
    ) -> MathRenderResult {
        let color_css = hsla_to_css_hex(color);
        let key: MathKey = (
            latex.to_string(),
            display,
            font_size_pt.to_bits(),
            color_css.clone(),
            dpr.to_bits(),
        );
        static CACHE: OnceLock<RwLock<(HashMap<MathKey, MathRenderResult>, VecDeque<MathKey>)>> =
            OnceLock::new();
        let cache = CACHE.get_or_init(|| RwLock::new((HashMap::new(), VecDeque::new())));
        if let Ok(guard) = cache.read()
            && let Some(hit) = guard.0.get(&key)
        {
            return hit.clone();
        }

        let options = MathRenderOptions {
            mode: if display {
                MathDisplayMode::Display
            } else {
                MathDisplayMode::Inline
            },
            font_size_pt: f64::from(font_size_pt),
            padding_pt: if display { 4.0 } else { 1.5 },
            color_css,
        };
        let rendered = match render_latex_rgba(
            latex,
            &options,
            shared_font_pool(),
            shared_svg_rasterizer(),
            dpr,
        ) {
            Ok(out) => match rgba_buffer_to_render_image(&out.image) {
                Some(image) => MathRenderResult::Ready(MathRenderSlot {
                    image,
                    width_pt: out.width_pt as f32,
                    ascent_pt: out.ascent_pt as f32,
                    descent_pt: out.descent_pt as f32,
                }),
                None => MathRenderResult::Error,
            },
            Err(_) => MathRenderResult::Error,
        };

        if let Ok(mut guard) = cache.write() {
            let (map, order) = &mut *guard;
            if !map.contains_key(&key) {
                while map.len() >= 1024 {
                    let Some(oldest) = order.pop_front() else {
                        break;
                    };
                    map.remove(&oldest);
                }
                order.push_back(key.clone());
            }
            map.insert(key, rendered.clone());
        }
        rendered
    }
}

struct NativePdfPageProvider;

impl PdfPageProvider for NativePdfPageProvider {
    fn page_count(&self, _cache_key: &str, bytes: &[u8]) -> PdfPageCount {
        match HayroPdfRenderer::from_bytes(bytes.to_vec()) {
            Ok(doc) => PdfPageCount::Ready(doc.page_count()),
            Err(_) => PdfPageCount::Invalid,
        }
    }

    fn render_pdf_page(
        &self,
        cache_key: &str,
        bytes: &[u8],
        page_index: usize,
        scale: f32,
    ) -> Option<PdfPreviewPage> {
        let key: PdfPageKey = (cache_key.to_string(), page_index, scale.to_bits());
        static CACHE: OnceLock<
            RwLock<(HashMap<PdfPageKey, PdfPreviewPage>, VecDeque<PdfPageKey>)>,
        > = OnceLock::new();
        let cache = CACHE.get_or_init(|| RwLock::new((HashMap::new(), VecDeque::new())));
        if !cache_key.is_empty()
            && let Ok(guard) = cache.read()
            && let Some(hit) = guard.0.get(&key)
        {
            return Some(hit.clone());
        }
        let renderer = HayroPdfRenderer::from_bytes(bytes.to_vec()).ok()?;
        let page_count = renderer.page_count();
        if page_index >= page_count {
            return None;
        }
        let buf = renderer
            .render_page(PdfRenderRequest::for_page(page_index, scale))
            .ok()?;
        let image = rgba_buffer_to_render_image(&buf)?;
        let inv = if scale.is_finite() && scale > 0.0 {
            1.0 / scale
        } else {
            1.0
        };
        let page = PdfPreviewPage {
            page_index,
            page_count,
            image,
            width_pt: (buf.width_px as f32 * inv).max(1.0),
            height_pt: (buf.height_px as f32 * inv).max(1.0),
        };
        if !cache_key.is_empty()
            && let Ok(mut guard) = cache.write()
        {
            let (map, order) = &mut *guard;
            if !map.contains_key(&key) {
                while map.len() >= 64 {
                    let Some(oldest) = order.pop_front() else {
                        break;
                    };
                    map.remove(&oldest);
                }
                order.push_back(key.clone());
            }
            map.insert(key, page.clone());
        }
        Some(page)
    }
}

struct NativeCodePreviewProvider;

impl CodePreviewProvider for NativeCodePreviewProvider {
    fn supports(&self, kind: CodePreviewKind) -> bool {
        matches!(kind, CodePreviewKind::Mermaid | CodePreviewKind::Typst)
    }

    fn render_code_preview(
        &self,
        kind: CodePreviewKind,
        source: &str,
        theme: PlaygroundTheme,
        dpr: f32,
    ) -> CodePreviewResult {
        let dark = matches!(theme, PlaygroundTheme::Dark);
        let key: CodePreviewKey = (kind, source.to_string(), dark, dpr.to_bits());
        static CACHE: OnceLock<
            RwLock<(
                HashMap<CodePreviewKey, CodePreviewResult>,
                VecDeque<CodePreviewKey>,
            )>,
        > = OnceLock::new();
        let cache = CACHE.get_or_init(|| RwLock::new((HashMap::new(), VecDeque::new())));
        if let Ok(guard) = cache.read()
            && let Some(hit) = guard.0.get(&key)
        {
            return hit.clone();
        }

        let inv_dpr = if dpr.is_finite() && dpr > 0.0 {
            1.0 / dpr
        } else {
            1.0
        };
        let rendered = match kind {
            CodePreviewKind::Mermaid => {
                let options = MermaidOptions {
                    theme: Some(if dark {
                        MermaidTheme::Dark
                    } else {
                        MermaidTheme::Light
                    }),
                    ..MermaidOptions::default()
                };
                match MermaidRenderer.render_rgba(
                    source,
                    &options,
                    shared_svg_rasterizer(),
                    RasterOptions::with_scale(dpr),
                ) {
                    Ok(buf) => match rgba_buffer_to_render_image(&buf) {
                        Some(image) => CodePreviewResult::Ready(CodePreviewSlot {
                            image,
                            width_pt: (buf.width_px as f32 * inv_dpr).max(1.0),
                            height_pt: (buf.height_px as f32 * inv_dpr).max(1.0),
                        }),
                        None => CodePreviewResult::Error("empty diagram output".into()),
                    },
                    Err(err) => CodePreviewResult::Error(err.to_string()),
                }
            }
            CodePreviewKind::Typst => {
                let text_hex = if dark { "#f4f4f5" } else { "#141414" };
                let wrapped = if source.contains("#set page") {
                    source.to_string()
                } else {
                    format!(
                        "#set page(width: auto, height: auto, margin: 8pt, fill: none)\n#set text(fill: rgb(\"{text_hex}\"))\n{source}"
                    )
                };
                let mut world = InMemoryTypstWorld::new(shared_font_pool());
                match world.compile_rgba(&wrapped, shared_svg_rasterizer(), dpr) {
                    Ok(out) => match rgba_buffer_to_render_image(&out.image) {
                        Some(image) => CodePreviewResult::Ready(CodePreviewSlot {
                            image,
                            width_pt: (out.image.width_px as f32 * inv_dpr).max(1.0),
                            height_pt: (out.image.height_px as f32 * inv_dpr).max(1.0),
                        }),
                        None => CodePreviewResult::Error("empty typst output".into()),
                    },
                    Err(err) => CodePreviewResult::Error(err.to_string()),
                }
            }
            CodePreviewKind::Html => {
                CodePreviewResult::Error("HTML preview requires a browser host".into())
            }
        };

        if let Ok(mut guard) = cache.write() {
            let (map, order) = &mut *guard;
            if !map.contains_key(&key) {
                while map.len() >= 128 {
                    let Some(oldest) = order.pop_front() else {
                        break;
                    };
                    map.remove(&oldest);
                }
                order.push_back(key.clone());
            }
            map.insert(key, rendered.clone());
        }
        rendered
    }
}

/// Idempotently installs the built-in native `MathPreviewProvider` (RaTeX),
/// `PdfPageProvider` (Hayro), and `CodePreviewProvider` (Merman + Typst) once per process
/// without overwriting any custom provider already registered by a host or test.
pub fn ensure_native_preview_providers_installed() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        if !has_math_preview_provider() {
            register_math_preview_provider(Some(Arc::new(NativeMathPreviewProvider)));
        }
        if !has_pdf_page_provider() {
            register_pdf_page_provider(Some(Arc::new(NativePdfPageProvider)));
        }
        if !has_code_preview_provider() {
            register_code_preview_provider(Some(Arc::new(NativeCodePreviewProvider)));
        }
    });
}
