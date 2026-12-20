use super::GlyphRun;
use crate::{region_from_path, Asset2D, AssetFlattenSpec, ColorRgba, FillRule, PathCmd, VectorShape2D};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct TextAsset {
    pub run: Arc<GlyphRun>,
    pub color: ColorRgba,
}

#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub scale: [f64; 2],
    pub baseline: [f64; 2],
}

impl Placement {
    pub fn point(self, [x, y]: [f64; 2]) -> [f64; 2] {
        [self.baseline[0] + self.scale[0] * x, self.baseline[1] + self.scale[1] * y]
    }

    fn apply(self, cmd: &mut PathCmd) {
        let map = |x: &mut f64, y: &mut f64| {
            [*x, *y] = self.point([*x, *y]);
        };
        match cmd {
            PathCmd::MoveTo { x, y } | PathCmd::LineTo { x, y } => map(x, y),
            PathCmd::QuadTo { x1, y1, x, y } => {
                map(x1, y1);
                map(x, y);
            }
            PathCmd::CubicTo { x1, y1, x2, y2, x, y } => {
                map(x1, y1);
                map(x2, y2);
                map(x, y);
            }
            PathCmd::Close => (),
            PathCmd::ArcTo { .. } => unreachable!("font outlines contain no elliptical arcs"),
        }
    }
}

impl GlyphRun {
    pub fn asset(self: &Arc<Self>, color: ColorRgba) -> Asset2D {
        Asset2D::Text(TextAsset { run: self.clone(), color })
    }
}

impl TextAsset {
    pub fn size_pt(&self) -> (f64, f64) {
        match self.run.metrics.ink {
            Some([l, b, r, t]) if r > l && t > b => (r - l, t - b),
            _ => (self.run.size_pt, self.run.size_pt),
        }
    }

    pub fn placement(&self, rect: [f64; 4]) -> Option<Placement> {
        let [l, b, r, t] = self.run.metrics.ink?;
        let [x, y, w, h] = rect;
        if r <= l || t <= b || w <= 0. || h <= 0. {
            return None;
        }
        let scale = [w / (r - l), h / (t - b)];
        let baseline = [x - scale[0] * l, y - scale[1] * b];
        Some(Placement { scale, baseline })
    }

    pub fn paths(&self, rect: [f64; 4]) -> Result<Vec<Vec<PathCmd>>, super::TextError> {
        let Some(place) = self.placement(rect) else { return Ok(vec![]) };
        let mut paths = self.run.outlines()?;
        for cmd in paths.iter_mut().flatten() {
            place.apply(cmd);
        }
        Ok(paths)
    }

    pub fn geometry(&self, flatten: AssetFlattenSpec) -> Result<Asset2D, String> {
        let (width_pt, height_pt) = self.size_pt();
        let normalize = |p: [f64; 2]| [p[0] / width_pt, p[1] / height_pt];
        let mut shapes = vec![];
        for cmds in self.paths([0., 0., width_pt, height_pt]).map_err(|e| e.to_string())? {
            if cmds.is_empty() {
                continue;
            }
            let region = region_from_path(FillRule::NonZero, flatten, &cmds)?;
            for c in region.components {
                shapes.push(VectorShape2D {
                    exterior: c.outer.into_iter().map(normalize).collect(),
                    holes: c.holes.into_iter().map(|h| h.into_iter().map(normalize).collect()).collect(),
                    fill: Some(self.color),
                    stroke: None,
                });
            }
        }
        Ok(Asset2D::Vector { width_pt, height_pt, shapes })
    }
}
