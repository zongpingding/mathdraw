use flate2::write::ZlibEncoder;
use flate2::Compression;
use pdf_writer::{Filter, Name, Pdf, Rect, Ref};
use std::collections::HashMap;

use super::mesh_shading::MeshShadingStream;
use std::io::Write;

struct FormXObjEntry {
    name: String,
    obj_ref: Ref,
    bbox: Rect,
    stream: Vec<u8>,
    shading_refs: Vec<(String, Ref)>,
}

struct ImageXObjEntry {
    name: String,
    obj_ref: Ref,
    width: u32,
    height: u32,
    rgb: Vec<u8>,
    mask: Option<(Ref, Vec<u8>)>,
}

struct ShadingEntry {
    name: String,
    obj_ref: Ref,
    data: MeshShadingStream,
    page_level: bool,
}

pub(super) struct PdfRenderCtx {
    next_id: i32,
    alpha_map: HashMap<u16, (String, Ref)>,
    xobjects: Vec<FormXObjEntry>,
    images: Vec<ImageXObjEntry>,
    shadings: Vec<ShadingEntry>,
    pub(super) anti_seam_bevel_pt: f32,
}

impl PdfRenderCtx {
    pub(super) fn new(first_dynamic_id: i32) -> Self {
        Self {
            next_id: first_dynamic_id,
            alpha_map: HashMap::new(),
            xobjects: Vec::new(),
            images: Vec::new(),
            shadings: Vec::new(),
            anti_seam_bevel_pt: 0.18,
        }
    }

    fn alloc_ref(&mut self) -> Ref {
        let id = Ref::new(self.next_id);
        self.next_id += 1;
        id
    }

    pub(super) fn gs_name_for(&mut self, alpha: f32) -> String {
        let key = (alpha.clamp(0.0, 1.0) * 1000.0).round() as u16;
        if let Some((name, _)) = self.alpha_map.get(&key) {
            return name.clone();
        }
        let name = format!("GS{}", key);
        let id = self.alloc_ref();
        self.alpha_map.insert(key, (name.clone(), id));
        name
    }

    pub(super) fn register_xobject(&mut self, bbox: Rect, stream: Vec<u8>, shading_refs: Vec<(String, Ref)>) -> String {
        let name = format!("XO{}", self.xobjects.len());
        let obj_ref = self.alloc_ref();
        self.xobjects.push(FormXObjEntry { name: name.clone(), obj_ref, bbox, stream, shading_refs });
        name
    }

    pub(super) fn register_image(&mut self, width: u32, height: u32, rgb: Vec<u8>, alpha: &[u8]) -> String {
        let name = format!("IM{}", self.images.len());
        let obj_ref = self.alloc_ref();
        let mask = alpha.iter().any(|a| *a != 255).then(|| (self.alloc_ref(), alpha.to_vec()));
        self.images.push(ImageXObjEntry { mask, name: name.clone(), obj_ref, width, height, rgb });
        name
    }

    pub(super) fn register_shading(&mut self, data: MeshShadingStream, page_level: bool) -> (String, Ref) {
        let name = format!("SH{}", self.shadings.len());
        let obj_ref = self.alloc_ref();
        self.shadings.push(ShadingEntry { name: name.clone(), obj_ref, data, page_level });
        (name, obj_ref)
    }
}

pub(super) fn write_page_resources(
    pdf: &mut Pdf,
    page_id: Ref,
    pages_id: Ref,
    content_id: Ref,
    page_rect: Rect,
    ctx: &PdfRenderCtx,
) {
    let mut page = pdf.page(page_id);
    page.parent(pages_id);
    page.media_box(page_rect);
    page.contents(content_id);
    let mut resources = page.resources();
    {
        let mut ext_gs = resources.ext_g_states();
        for (name, gs_ref) in ctx.alpha_map.values() {
            ext_gs.pair(Name(name.as_bytes()), *gs_ref);
        }
    }
    if !ctx.xobjects.is_empty() || !ctx.images.is_empty() {
        let mut xobjs = resources.x_objects();
        for xo in &ctx.xobjects {
            xobjs.pair(Name(xo.name.as_bytes()), xo.obj_ref);
        }
        for im in &ctx.images {
            xobjs.pair(Name(im.name.as_bytes()), im.obj_ref);
        }
    }
    if ctx.shadings.iter().any(|s| s.page_level) {
        let mut shs = resources.shadings();
        for sh in ctx.shadings.iter().filter(|s| s.page_level) {
            shs.pair(Name(sh.name.as_bytes()), sh.obj_ref);
        }
    }
}

pub(super) fn write_pdf_indirect_objects(pdf: &mut Pdf, ctx: &PdfRenderCtx) {
    for (&key, (_, gs_ref)) in &ctx.alpha_map {
        let a = key as f32 / 1000.0;
        let mut gs = pdf.ext_graphics(*gs_ref);
        gs.non_stroking_alpha(a);
        gs.stroking_alpha(a);
    }
    for sh in &ctx.shadings {
        write_mesh_shading(pdf, sh.obj_ref, &sh.data);
    }
    for im in &ctx.images {
        if let Some((id, alpha)) = &im.mask {
            let bytes = compress_zlib(alpha);
            let mut mask = pdf.image_xobject(*id, &bytes);
            mask.filter(Filter::FlateDecode);
            mask.width(im.width as i32);
            mask.height(im.height as i32);
            mask.color_space().device_gray();
            mask.bits_per_component(8);
        }
        let img_z = compress_zlib(&im.rgb);
        let mut img = pdf.image_xobject(im.obj_ref, &img_z);
        if let Some((id, _)) = &im.mask {
            img.s_mask(*id);
        }
        img.filter(Filter::FlateDecode);
        img.width(im.width as i32);
        img.height(im.height as i32);
        img.color_space().device_rgb();
        img.bits_per_component(8);
    }
    for xo in &ctx.xobjects {
        let xo_z = compress_zlib(&xo.stream);
        let mut form = pdf.form_xobject(xo.obj_ref, &xo_z);
        form.filter(Filter::FlateDecode);
        form.bbox(xo.bbox);
        form.group().transparency().isolated(true);
        if !xo.shading_refs.is_empty() {
            let mut res = form.resources();
            let mut shs = res.shadings();
            for (name, sref) in &xo.shading_refs {
                shs.pair(Name(name.as_bytes()), *sref);
            }
        }
    }
}

pub(super) fn compress_zlib(raw: &[u8]) -> Vec<u8> {
    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
    let _ = enc.write_all(raw);
    enc.finish().unwrap_or_else(|_| raw.to_vec())
}

/// Writes a compressed Type 4 shading dictionary and its mesh data.
fn write_mesh_shading(pdf: &mut Pdf, shading_ref: Ref, data: &MeshShadingStream) {
    let compressed = compress_zlib(&data.bytes);
    let mut stream = pdf.stream(shading_ref, &compressed);
    stream.filter(Filter::FlateDecode);
    stream.pair(Name(b"ShadingType"), 4i32);
    stream.pair(Name(b"ColorSpace"), Name(b"DeviceRGB"));
    stream.pair(Name(b"BitsPerCoordinate"), 16i32);
    stream.pair(Name(b"BitsPerComponent"), 8i32);
    stream.pair(Name(b"BitsPerFlag"), 8i32);

    let [xmin, xmax, ymin, ymax] = data.bounds;
    let decode_vals = [xmin, xmax, ymin, ymax, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let mut decode = stream.insert(Name(b"Decode")).array();
    for v in decode_vals {
        decode.item(v);
    }
}
