//! Paint a continuous projected stroke with edge colors. Interior color changes
//! are not dash boundaries. Both exporters consume the same sequence of spans.
use glam::DVec2;
use mathdraw_core::{ColorRgba, CurveSegment2D, LineCap, LineJoin, StrokeStyle};

fn midpoint(a: ColorRgba, b: ColorRgba, alpha: f32) -> ColorRgba {
    ColorRgba::new((a.r + b.r) * 0.5, (a.g + b.g) * 0.5, (a.b + b.b) * 0.5, alpha)
}

pub(crate) fn spans(
    seg: &CurveSegment2D,
    colors: &[ColorRgba],
    style: &StrokeStyle,
    mut emit: impl FnMut(&[DVec2], &StrokeStyle, f64),
) {
    if colors.len() != seg.points.len() || colors.len() < 2 {
        return;
    }
    let mut pen = style.clone();
    let first = colors[0];
    if !seg.varying_color() {
        pen.color = first.with_alpha(style.color.a);
        emit(&seg.points, &pen, seg.dash_offset_pt);
        return;
    }
    // With round joins and round caps the union of the edge strokes is exact.
    if style.line_join == LineJoin::Round && style.line_cap == LineCap::Round {
        let mut distance = seg.dash_offset_pt;
        for (pair, col) in seg.points.windows(2).zip(colors.windows(2)) {
            pen.color = midpoint(col[0], col[1], style.color.a);
            emit(pair, &pen, distance);
            distance += pair[0].distance(pair[1]);
        }
        return;
    }
    // Direct Rust callers can supply a panel without running scene validation.
    if !style.dash_pt.is_empty()
        && seg.dash_interval_bound(style) > mathdraw_core::ScreenTolerancePt::MAX_COLOR_DASH_INTERVALS
    {
        return;
    }
    pen.line_cap = LineCap::Butt;
    pen.dash_pt.clear();
    let mut painter = Painter { pen, cap: style.line_cap, pending: None, emit };
    let mut dash = Pattern::new(&style.dash_pt, style.dash_phase(seg.dash_offset_pt));
    for (pair, cols) in seg.points.windows(2).zip(colors.windows(2)) {
        let color = midpoint(cols[0], cols[1], style.color.a);
        painter.edge(pair[0], pair[1], color, &mut dash);
    }
    painter.finish();
}

struct Pattern<'a> {
    lengths: &'a [f32],
    index: usize,
    left: f64,
}

impl<'a> Pattern<'a> {
    fn new(lengths: &'a [f32], phase: f32) -> Self {
        let mut state = Self { lengths, index: 0, left: lengths.first().map_or(f64::INFINITY, |v| f64::from(*v)) };
        let mut offset = f64::from(phase);
        while offset > 0. && offset >= state.left {
            offset -= state.left;
            state.advance();
        }
        state.left -= offset;
        state
    }
    fn advance(&mut self) {
        self.index += 1;
        self.left = self.lengths[self.index % self.lengths.len()] as f64;
    }
}

struct Painter<F> {
    pen: StrokeStyle,
    cap: LineCap,
    pending: Option<(DVec2, DVec2)>,
    emit: F,
}

impl<F: FnMut(&[DVec2], &StrokeStyle, f64)> Painter<F> {
    fn edge(&mut self, a: DVec2, b: DVec2, color: ColorRgba, dash: &mut Pattern<'_>) {
        let length = a.distance(b);
        if length == 0. {
            return;
        }
        let direction = (b - a) / length;
        let mut pos = 0.;
        while pos < length {
            let step = dash.left.min(length - pos);
            let end = if step == length - pos { length } else { pos + step };
            if dash.index.is_multiple_of(2) {
                let p = a + direction * pos;
                let q = if end == length { b } else { a + direction * end };
                self.span(p, q, direction, color);
            }
            pos = end;
            dash.left -= step;
            if dash.left == 0. {
                dash.advance();
                if dash.left > 0. {
                    self.finish();
                }
            }
        }
    }

    // Carry each edge through its outgoing join. The next color paints the
    // shared half-edge inside the same isolated opacity group.
    fn span(&mut self, a: DVec2, b: DVec2, dir: DVec2, color: ColorRgba) {
        if let Some((start, vertex)) = self.pending.take() {
            (self.emit)(&[start, vertex, a.midpoint(b)], &self.pen, 0.);
        } else {
            self.pen.color = color;
            self.end_cap(a, -dir);
        }
        self.pen.color = color;
        if a == b {
            self.end_cap(b, dir);
        } else {
            self.pending = Some((a, b));
        }
    }

    fn finish(&mut self) {
        if let Some((a, b)) = self.pending.take() {
            (self.emit)(&[a, b], &self.pen, 0.);
            self.end_cap(b, (b - a).normalize_or_zero());
        }
    }

    fn end_cap(&mut self, p: DVec2, outward: DVec2) {
        match self.cap {
            LineCap::Butt => {}
            LineCap::Round => {
                self.pen.line_cap = LineCap::Round;
                (self.emit)(&[p, p], &self.pen, 0.);
                self.pen.line_cap = LineCap::Butt;
            }
            LineCap::Square => {
                let tip = p + outward * (self.pen.width_pt as f64 * 0.5);
                (self.emit)(&[p, tip], &self.pen, 0.);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_changes_keep_joins_and_only_cap_the_true_dash_ends() {
        let red = ColorRgba::rgb(1., 0., 0.);
        let blue = ColorRgba::rgb(0., 0., 1.);
        let seg = CurveSegment2D {
            points: vec![DVec2::ZERO, DVec2::new(10., 0.), DVec2::new(10., 10.)],
            colors: Some(vec![red, blue, blue]),
            visible: true,
            dash_offset_pt: 2.,
        };
        let mut pen = StrokeStyle::dashed(red, 4., 15., 4.);
        pen.line_join = LineJoin::Miter;
        pen.line_cap = LineCap::Square;
        let mut spans_out = vec![];
        spans(&seg, seg.colors.as_ref().unwrap(), &pen, |pts, st, _| {
            assert_eq!(st.line_cap, LineCap::Butt);
            assert_eq!(st.line_join, LineJoin::Miter);
            assert!(st.dash_pt.is_empty());
            spans_out.push(pts.to_vec());
        });
        assert_eq!(spans_out.len(), 7);
        assert_eq!(spans_out[0][1], DVec2::new(-2., 0.));
        assert_eq!(spans_out[1], [DVec2::ZERO, seg.points[1], DVec2::new(10., 1.5)]);
        assert_eq!(spans_out[2][1], DVec2::new(10., 3.));
        assert_eq!(spans_out[4][0], DVec2::new(10., 7.));
        assert_eq!(spans_out[6][1], DVec2::new(10., 12.));
        let mono = CurveSegment2D { colors: Some(vec![red; 3]), ..seg };
        let mut count = 0;
        spans(&mono, mono.colors.as_ref().unwrap(), &pen, |pts, style, offset| {
            assert_eq!(pts, mono.points);
            assert_eq!(style.line_cap, LineCap::Square);
            assert_eq!(offset, 2.);
            count += 1;
        });
        assert_eq!(count, 1);
    }
}
