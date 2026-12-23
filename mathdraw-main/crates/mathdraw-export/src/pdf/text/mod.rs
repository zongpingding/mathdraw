//! Document-local font preflight, subsetting and positioned text.
mod embed;
mod show;

use super::PdfRenderCtx;
use crate::ViewportPanel;
use mathdraw_core::text::{FontInstance, FontKey, GlyphRun, TextAsset};
use mathdraw_core::{StampContent, StampedAsset2D};
use pdf_writer::{Content, Pdf};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ttf_parser::{Face, Tag};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum PdfTextMode {
    PdfOutlines,
    PdfPreferEmbedded,
    PdfRequireEmbedded,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfFont {
    pub instance: String,
    pub name: String,
    pub glyphs: usize,
    pub bytes: usize,
    pub format: String,
    pub permission: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PdfOccurrence {
    pub panel: usize,
    pub layer: usize,
    pub stamp: usize,
    pub instance: String,
    pub glyphs: usize,
    pub mapped: bool,
    pub embedded: bool,
    pub fallback: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PdfReport {
    pub fonts: Vec<PdfFont>,
    pub occurrences: Vec<PdfOccurrence>,
    pub embedded: usize,
    pub outlined: usize,
    pub mapped: usize,
    pub unmapped: usize,
    pub tex_written: bool,
}

#[derive(Debug)]
pub struct PdfError(pub &'static str, pub String);

impl std::fmt::Display for PdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.0, self.1)
    }
}

impl std::error::Error for PdfError {}

impl From<mathdraw_core::text::TextError> for PdfError {
    fn from(e: mathdraw_core::text::TextError) -> Self {
        Self(e.code, e.message)
    }
}

fn permission(version: u16, flags: u16) -> Result<&'static str, &'static str> {
    let flags = if version < 2 { flags & 15 } else { flags };
    if version > 5 || flags & !0x030e != 0 || (version >= 3 && (flags & 14).count_ones() > 1) {
        return Err("unknown or conflicting OS/2 fsType");
    }
    if flags & 512 != 0 {
        return Err("bitmap only");
    }
    if flags & 256 != 0 {
        return Err("no subsetting");
    }
    match flags & 14 {
        0 => Ok("Installable"),
        2 => Err("restricted license"),
        4 | 6 => Ok("Preview & Print"),
        _ => Ok("Editable"),
    }
}

fn policy(face: &Face<'_>) -> Result<&'static str, &'static str> {
    let data =
        face.raw_face().table(Tag::from_bytes(b"OS/2")).filter(|b| b.len() >= 10).ok_or("missing OS/2 permissions")?;
    permission(u16::from_be_bytes([data[0], data[1]]), u16::from_be_bytes([data[8], data[9]]))
}

const MAX_OCCURRENCES: usize = 65536;
const MAX_DOCUMENT_GLYPHS: usize = 2_000_000;
const MAX_MAPPING_BYTES: usize = 16 * 1024 * 1024;
const MAX_SUBSET_BYTES: usize = 64 * 1024 * 1024;

struct Usage<'a> {
    font: &'a FontInstance,
    mappings: BTreeMap<u16, BTreeSet<Option<&'a str>>>,
    permission: &'static str,
    locations: Vec<usize>,
}

fn source(run: &GlyphRun, index: usize) -> Option<&str> {
    let [a, b] = run.items[index].cluster?;
    run.text.as_ref()?.get(a..b)
}

impl<'a> Usage<'a> {
    fn new(font: &'a FontInstance, site: usize) -> Result<Self, PdfError> {
        let permission = policy(&font.face()?).map_err(|reason| {
            PdfError("PDF_FONT_POLICY", format!("occurrence {site}, font {}: {reason}", font.short_id()))
        })?;
        Ok(Self { font, permission, mappings: BTreeMap::new(), locations: vec![] })
    }

    fn include(&mut self, run: &'a GlyphRun, site: usize, budget: &mut usize) -> Result<(), PdfError> {
        self.locations.push(site);
        for (i, g) in run.items.iter().enumerate() {
            let s = source(run, i);
            *budget = budget
                .checked_sub(s.map_or(0, str::len))
                .ok_or_else(|| PdfError("PDF_LIMIT", "mapping bytes".into()))?;
            self.mappings.entry(g.gid).or_default().insert(s);
        }
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct TextPlan {
    fonts: BTreeMap<FontKey, embed::Encoding>,
    visible: BTreeSet<*const StampedAsset2D>,
    pub(super) report: PdfReport,
}

fn collect_layer_stamps<'a>(
    layer: &'a mathdraw_core::Overlay2DLayer,
    li: usize,
    vp: (f64, f64),
    out: &mut Vec<(usize, usize, &'a StampedAsset2D, &'a TextAsset)>,
) {
    if layer.clip_cmds.as_ref().is_some_and(Vec::is_empty) || layer.opacity <= 0.0 {
        return;
    }
    let (w, h) = vp;
    for (si, node) in layer.nodes.iter().enumerate() {
        match node {
            mathdraw_core::OverlayNode::Stamp(s) => {
                let StampContent::Text(t) = &s.content else { continue };
                let [x, y, sw, sh] = s.rect;
                if t.color.a > 0. && x < w && y < h && x + sw > 0. && y + sh > 0. && t.placement(s.rect).is_some() {
                    out.push((li, si, s, t));
                }
            }
            mathdraw_core::OverlayNode::Group(child) => collect_layer_stamps(child, li, vp, out),
            _ => {}
        }
    }
}

fn stamps<'a>(panel: &ViewportPanel<'a>) -> Vec<(usize, usize, &'a StampedAsset2D, &'a TextAsset)> {
    let vp = panel.scene.viewport_pt;
    let mut out = Vec::new();
    for (li, layer) in panel.scene.overlays_2d.iter().enumerate() {
        collect_layer_stamps(layer, li, vp, &mut out);
    }
    out
}

impl TextPlan {
    pub(super) fn prepare(
        panels: &[ViewportPanel<'_>],
        mode: PdfTextMode,
        pdf: &mut Pdf,
        ctx: &mut PdfRenderCtx,
    ) -> Result<Self, PdfError> {
        let mut uses = BTreeMap::new();
        let mut plan = Self::default();
        let report = &mut plan.report;
        let mut mapping_budget = MAX_MAPPING_BYTES;
        for (panel, p) in panels.iter().enumerate() {
            for (layer, stamp, s, t) in stamps(p) {
                let glyphs = t.run.items.len();
                let mapped = t.run.text.is_some();
                let site = report.occurrences.len();
                if site >= MAX_OCCURRENCES || report.mapped + report.unmapped + glyphs > MAX_DOCUMENT_GLYPHS {
                    return Err(PdfError("PDF_LIMIT", "text occurrences or document glyphs".into()));
                }
                plan.visible.insert(std::ptr::from_ref(s));
                let font = &t.run.font;
                let usage = match uses.entry(font.key()) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => e.insert(Usage::new(font, site)?),
                };
                usage.include(&t.run, site, &mut mapping_budget)?;
                report.mapped += usize::from(mapped) * glyphs;
                report.unmapped += usize::from(!mapped) * glyphs;
                report.occurrences.push(PdfOccurrence {
                    panel,
                    layer,
                    stamp,
                    instance: font.short_id(),
                    glyphs,
                    mapped,
                    embedded: false,
                    fallback: None,
                });
            }
        }
        for (index, (_, usage)) in uses.into_iter().enumerate() {
            plan.register(usage, index, mode, pdf, ctx)?;
        }
        Ok(plan)
    }

    fn register(
        &mut self,
        usage: Usage<'_>,
        index: usize,
        mode: PdfTextMode,
        pdf: &mut Pdf,
        ctx: &mut PdfRenderCtx,
    ) -> Result<(), PdfError> {
        let mut fallback = None;
        let key = usage.font.key();
        if mode != PdfTextMode::PdfOutlines {
            match embed::write(&usage, index, pdf, ctx) {
                Ok((enc, font)) => {
                    self.fonts.insert(key.clone(), enc);
                    self.report.fonts.push(font);
                }
                Err(reason) if mode == PdfTextMode::PdfPreferEmbedded => fallback = Some(reason),
                Err(reason) => {
                    return Err(PdfError(
                        "PDF_EMBED",
                        format!("occurrence {}, font {}: {reason}", usage.locations[0], usage.font.short_id()),
                    ))
                }
            }
        }
        for i in usage.locations {
            let site = &mut self.report.occurrences[i];
            site.embedded = self.fonts.contains_key(key);
            site.fallback = fallback.clone();
            if site.embedded {
                self.report.embedded += site.glyphs;
            } else {
                self.report.outlined += site.glyphs;
            }
        }
        Ok(())
    }
}

pub(super) fn draw(
    content: &mut Content,
    stamp: &StampedAsset2D,
    text: &TextAsset,
    ox: f32,
    oy: f32,
    ctx: &mut PdfRenderCtx,
) -> Result<(), PdfError> {
    if !ctx.text.visible.contains(&std::ptr::from_ref(stamp)) {
        return Ok(());
    }
    let color = text.color;
    content.save_state();
    let gs = ctx.gs_name_for(color.a);
    content.set_parameters(pdf_writer::Name(gs.as_bytes()));
    content.set_fill_rgb(color.r, color.g, color.b);
    if let Some(enc) = ctx.text.fonts.get(text.run.font.key()) {
        let placement =
            text.placement(stamp.rect).ok_or_else(|| PdfError("PDF_POSITION", "invalid rectangle".into()))?;
        show::draw(content, &text.run, enc, placement, [ox, oy], &mut ctx.used_fonts)?;
    } else {
        for path in text.paths(stamp.rect)?.into_iter().filter(|p| !p.is_empty()) {
            super::overlay::emit_pdf_path_cmds(content, &path, ox, oy);
            content.fill_nonzero();
        }
    }
    content.restore_state();
    Ok(())
}

#[test]
fn fs_type_versions_and_restrictions() {
    assert_eq!(permission(0, 0x300), Ok("Installable"));
    assert_eq!(permission(1, 0x104), Ok("Preview & Print"));
    assert_eq!(permission(2, 12), Ok("Editable"));
    assert_eq!(permission(4, 0), Ok("Installable"));
    assert_eq!(permission(4, 12), Err("unknown or conflicting OS/2 fsType"));
    for bits in [1, 2, 6, 12, 256, 512, 516] {
        assert!(permission(3, bits).is_err());
    }
}
