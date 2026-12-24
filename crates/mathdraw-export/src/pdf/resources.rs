use flate2::write::ZlibEncoder;
use flate2::Compression;
use pdf_writer::{Filter, Name, Pdf, Rect, Ref};
use std::collections::{BTreeMap, HashMap};

use super::mesh_shading::{CoordBits, MeshShadingStream};
use std::io::Write;

struct FormXObjEntry {
    panel: bool,
    fonts: BTreeMap<String, Ref>,
    name: String,
    obj_ref: Ref,
    bbox: Rect,
    stream: Vec<u8>,
    shading_refs: Vec<(String, Ref)>,
    children: Vec<(String, Ref)>,
}

struct ImageXObjEntry {
    name: String,
    obj_ref: Ref,
    width: u32,
    height: u32,
    interpolate: bool,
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
    pub(super) text: super::text::TextPlan,
    pub(super) used_fonts: BTreeMap<String, Ref>,
    pub(super) failure: Option<super::PdfError>,
    next_id: i32,
    scopes: Vec<HashMap<String, Ref>>,
    alpha_map: HashMap<(u32, u32), (String, Ref)>,
    xobjects: Vec<FormXObjEntry>,
    images: Vec<ImageXObjEntry>,
    shadings: Vec<ShadingEntry>,
    pub(super) anti_seam_bevel_pt: f32,
    pub(super) coord_bits: CoordBits,
    pub(super) direct_opaque_l0: bool,
}

impl PdfRenderCtx {
    pub(super) fn new(first_dynamic_id: i32) -> Self {
        Self {
            next_id: first_dynamic_id,
            text: Default::default(),
            used_fonts: BTreeMap::new(),
            failure: None,
            scopes: Vec::new(),
            alpha_map: HashMap::new(),
            xobjects: Vec::new(),
            images: Vec::new(),
            shadings: Vec::new(),
            anti_seam_bevel_pt: 0.18,
            coord_bits: CoordBits::DEFAULT,
            direct_opaque_l0: false,
        }
    }

    pub(super) fn shading_count(&self) -> usize {
        self.shadings.len()
    }

    pub(super) fn alloc_ref(&mut self) -> Ref {
        let id = Ref::new(self.next_id);
        self.next_id += 1;
        id
    }

    pub(super) fn gs_name_for(&mut self, alpha: f32) -> String {
        self.paint_state(alpha, alpha)
    }

    pub(super) fn paint_state(&mut self, fill: f32, stroke: f32) -> String {
        let bits = |a: f32| a.clamp(0., 1.).to_bits();
        let key = (bits(fill), bits(stroke));
        if let Some((name, _)) = self.alpha_map.get(&key) {
            return name.clone();
        }
        let name = format!("GS{}_{}", key.0, key.1);
        let id = self.alloc_ref();
        self.alpha_map.insert(key, (name.clone(), id));
        name
    }

    pub(super) fn begin_group(&mut self) {
        self.scopes.push(HashMap::new());
    }

    pub(super) fn finish_group(&mut self, bbox: Rect, stream: Vec<u8>) -> String {
        let children = self.scopes.pop().expect("balanced transparency group");
        let name = self.register_xobject(bbox, stream, vec![]);
        self.xobjects.last_mut().unwrap().children = children.into_iter().collect();
        name
    }

    pub(super) fn panel_form(&mut self, bbox: Rect, draw: impl FnOnce(&mut Self) -> Vec<u8>) -> String {
        let start = self.shadings.len();
        self.begin_group();
        let page_fonts = std::mem::take(&mut self.used_fonts);
        let bytes = draw(self);
        let name = self.finish_group(bbox, bytes);
        let panel = self.xobjects.last_mut().unwrap();
        // A translated panel is a plain form. Its internal groups already
        // implement the requested transparency and blending semantics.
        panel.panel = true;
        panel.fonts = std::mem::replace(&mut self.used_fonts, page_fonts);
        for sh in self.shadings[start..].iter_mut().filter(|s| s.page_level) {
            panel.shading_refs.push((sh.name.clone(), sh.obj_ref));
            sh.page_level = false;
        }
        name
    }

    pub(super) fn register_xobject(&mut self, bbox: Rect, stream: Vec<u8>, shading_refs: Vec<(String, Ref)>) -> String {
        let name = format!("XO{}", self.xobjects.len());
        let obj_ref = self.alloc_ref();
        if let Some(group) = self.scopes.last_mut() {
            group.insert(name.clone(), obj_ref);
        }
        self.xobjects.push(FormXObjEntry {
            panel: false,
            fonts: BTreeMap::new(),
            name: name.clone(),
            obj_ref,
            bbox,
            stream,
            shading_refs,
            children: vec![],
        });
        name
    }

    pub(super) fn register_image(
        &mut self,
        width: u32,
        height: u32,
        rgb: &[u8],
        alpha: &[u8],
        interpolate: bool,
    ) -> String {
        if let Some(im) = self.images.iter().find(|i| {
            i.width == width
                && i.height == height
                && i.interpolate == interpolate
                && i.rgb == rgb
                && i.mask.as_ref().map_or_else(|| alpha.iter().all(|a| *a == 255), |(_, m)| m == alpha)
        }) {
            if let Some(group) = self.scopes.last_mut() {
                group.insert(im.name.clone(), im.obj_ref);
            }
            return im.name.clone();
        }
        let name = format!("IM{}", self.images.len());
        let obj_ref = self.alloc_ref();
        let mask = alpha.iter().any(|a| *a != 255).then(|| (self.alloc_ref(), alpha.to_vec()));
        if let Some(group) = self.scopes.last_mut() {
            group.insert(name.clone(), obj_ref);
        }
        self.images.push(ImageXObjEntry {
            interpolate,
            mask,
            name: name.clone(),
            obj_ref,
            width,
            height,
            rgb: rgb.to_vec(),
        });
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
    if !ctx.used_fonts.is_empty() {
        let mut fonts = resources.fonts();
        for (name, id) in &ctx.used_fonts {
            fonts.pair(Name(name.as_bytes()), *id);
        }
    }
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
    for (&(fill, stroke), (_, gs_ref)) in &ctx.alpha_map {
        let mut gs = pdf.ext_graphics(*gs_ref);
        gs.non_stroking_alpha(f32::from_bits(fill));
        gs.stroking_alpha(f32::from_bits(stroke));
    }
    for sh in &ctx.shadings {
        write_mesh_shading(pdf, sh.obj_ref, &sh.data);
    }
    for im in &ctx.images {
        if let Some((id, alpha)) = &im.mask {
            let bytes = compress_zlib(alpha);
            let mut mask = pdf.image_xobject(*id, &bytes);
            mask.interpolate(im.interpolate);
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
        img.interpolate(im.interpolate);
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
        if !xo.panel {
            form.group().transparency().isolated(true);
        }
        let mut res = form.resources();
        if !xo.fonts.is_empty() {
            let mut fonts = res.fonts();
            for (name, id) in &xo.fonts {
                fonts.pair(Name(name.as_bytes()), *id);
            }
        }
        if xo.panel || xo.shading_refs.is_empty() {
            let mut objects = res.x_objects();
            for (name, id) in &xo.children {
                objects.pair(Name(name.as_bytes()), *id);
            }
            drop(objects);
            let mut states = res.ext_g_states();
            for (name, id) in ctx.alpha_map.values() {
                states.pair(Name(name.as_bytes()), *id);
            }
        }
        if !xo.shading_refs.is_empty() {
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
    stream.pair(Name(b"BitsPerCoordinate"), data.bits_per_coord as i32);
    stream.pair(Name(b"BitsPerComponent"), 8i32);
    stream.pair(Name(b"BitsPerFlag"), 8i32);

    let [xmin, xmax, ymin, ymax] = data.decode_f32;
    let decode_vals = [xmin, xmax, ymin, ymax, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    let mut decode = stream.insert(Name(b"Decode")).array();
    for v in decode_vals {
        decode.item(v);
    }
}
