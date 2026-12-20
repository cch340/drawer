//! Annotation types, tools and sizes. Port of the Mac `Annotations.swift` model.
//! All geometry is in image pixels with a top-left origin.

use super::text::{Fonts, Weight};
use egui::{Color32, Pos2, Rect, Vec2};

/// The 12 editor tools. Title, key and icon live only here.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    Select,
    Arrow,
    Line,
    Box,
    Oval,
    Pen,
    Highlight,
    Text,
    Step,
    Blur,
    Crop,
    Ruler,
}

impl Tool {
    pub const ALL: [Tool; 12] = [
        Tool::Select,
        Tool::Arrow,
        Tool::Line,
        Tool::Box,
        Tool::Oval,
        Tool::Pen,
        Tool::Highlight,
        Tool::Text,
        Tool::Step,
        Tool::Blur,
        Tool::Crop,
        Tool::Ruler,
    ];

    /// The tools Settings offers as the one a new editor starts with: all but Crop and
    /// Ruler, which act on the whole screenshot rather than mark it up.
    pub const STARTING: [Tool; 10] =
        [Tool::Select, Tool::Arrow, Tool::Line, Tool::Box, Tool::Oval, Tool::Pen, Tool::Highlight, Tool::Text, Tool::Step, Tool::Blur];

    pub fn title(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Arrow => "Arrow",
            Tool::Line => "Line",
            Tool::Box => "Box",
            Tool::Oval => "Oval",
            Tool::Pen => "Pen",
            Tool::Highlight => "Highlight",
            Tool::Text => "Text",
            Tool::Step => "Numbered step",
            Tool::Blur => "Blur",
            Tool::Crop => "Crop",
            Tool::Ruler => "Ruler",
        }
    }

    /// Single-key shortcut in the editor.
    pub fn key(self) -> char {
        match self {
            Tool::Select => 'v',
            Tool::Arrow => 'a',
            Tool::Line => 'l',
            Tool::Box => 'r',
            Tool::Oval => 'o',
            Tool::Pen => 'p',
            Tool::Highlight => 'h',
            Tool::Text => 't',
            Tool::Step => 'n',
            Tool::Blur => 'b',
            Tool::Crop => 'c',
            Tool::Ruler => 'm',
        }
    }

    pub fn from_key(c: char) -> Option<Tool> {
        let c = c.to_ascii_lowercase();
        Tool::ALL.into_iter().find(|t| t.key() == c)
    }

    /// A Segoe Fluent Icons code point.
    pub fn icon(self) -> char {
        match self {
            Tool::Select => '\u{E8B0}',
            Tool::Arrow => '\u{E8AD}',
            Tool::Line => '\u{F7AF}',
            Tool::Box => '\u{E739}',
            Tool::Oval => '\u{EA3A}',
            Tool::Pen => '\u{EE56}',
            Tool::Highlight => '\u{E7E6}',
            Tool::Text => '\u{E8D2}',
            Tool::Step => '\u{F146}',
            Tool::Blur => '\u{E80A}',
            Tool::Crop => '\u{E7A8}',
            Tool::Ruler => '\u{ECC6}',
        }
    }
}

/// Line width and text size, in points; the canvas multiplies by the capture's scale.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StrokeSize {
    Small,
    #[default]
    Medium,
    Large,
    ExtraLarge,
}

impl StrokeSize {
    pub const ALL: [StrokeSize; 4] = [StrokeSize::Small, StrokeSize::Medium, StrokeSize::Large, StrokeSize::ExtraLarge];

    fn index(self) -> usize {
        self as usize
    }

    pub fn title(self) -> &'static str {
        ["Small", "Medium", "Large", "Extra large"][self.index()]
    }
    pub fn line_width(self) -> f32 {
        [2.0, 3.0, 5.0, 8.0][self.index()]
    }
    pub fn font_size(self) -> f32 {
        [14.0, 20.0, 28.0, 40.0][self.index()]
    }
    /// Diameter of the preview dot in the palette.
    pub fn dot(self) -> f32 {
        [5.0, 8.0, 11.0, 15.0][self.index()]
    }
    pub fn smaller(self) -> StrokeSize {
        StrokeSize::ALL[self.index().saturating_sub(1)]
    }
    pub fn larger(self) -> StrokeSize {
        StrokeSize::ALL[(self.index() + 1).min(3)]
    }
}

/// The eight annotation colors, in palette order.
pub const PALETTE: [(&str, Color32); 8] = [
    ("Red", Color32::from_rgb(0xFF, 0x3B, 0x30)),
    ("Orange", Color32::from_rgb(0xFF, 0x95, 0x00)),
    ("Yellow", Color32::from_rgb(0xFF, 0xCC, 0x00)),
    ("Green", Color32::from_rgb(0x34, 0xC7, 0x59)),
    ("Blue", Color32::from_rgb(0x00, 0x7A, 0xFF)),
    ("Magenta", Color32::from_rgb(0xE0, 0x21, 0x8A)),
    ("Black", Color32::from_rgb(0x00, 0x00, 0x00)),
    ("White", Color32::from_rgb(0xFF, 0xFF, 0xFF)),
];

#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Arrow { from: Pos2, to: Pos2 },
    Line { from: Pos2, to: Pos2 },
    Box(Rect),
    Oval(Rect),
    Highlight(Rect),
    Pen(Vec<Pos2>),
    Text { text: String, at: Pos2 },
    Step { at: Pos2 },
    Blur(Rect),
}

#[derive(Clone, PartialEq, Debug)]
pub struct Annotation {
    pub shape: Shape,
    pub color: Color32,
    pub line_width: f32,
    pub font_size: f32,
}

impl Annotation {
    pub fn step_radius(&self) -> f32 {
        self.font_size * 0.8
    }

    /// The undo menu title.
    pub fn action_name(&self) -> &'static str {
        match self.shape {
            Shape::Arrow { .. } => "Arrow",
            Shape::Line { .. } => "Line",
            Shape::Box(_) => "Box",
            Shape::Oval(_) => "Oval",
            Shape::Highlight(_) => "Highlight",
            Shape::Pen(_) => "Pen",
            Shape::Text { .. } => "Text",
            Shape::Step { .. } => "Step",
            Shape::Blur(_) => "Blur",
        }
    }

    /// Too small to be intentional (a click rather than a drag).
    pub fn is_tiny(&self) -> bool {
        match &self.shape {
            Shape::Arrow { from, to } | Shape::Line { from, to } => from.distance(*to) < 4.0,
            Shape::Box(r) | Shape::Oval(r) | Shape::Highlight(r) | Shape::Blur(r) => r.width() < 4.0 || r.height() < 4.0,
            Shape::Pen(points) => points.len() < 2,
            Shape::Text { text, .. } => text.trim().is_empty(),
            Shape::Step { .. } => false,
        }
    }

    /// The area the annotation covers, for the selection outline.
    pub fn bounds(&self, fonts: &Fonts) -> Rect {
        match &self.shape {
            Shape::Arrow { from, to } | Shape::Line { from, to } => Rect::from_two_pos(*from, *to).expand(self.line_width * 2.0),
            Shape::Box(r) | Shape::Oval(r) | Shape::Highlight(r) | Shape::Blur(r) => *r,
            Shape::Pen(points) => match points.first() {
                None => Rect::NOTHING,
                Some(first) => points
                    .iter()
                    .fold(Rect::from_min_max(*first, *first), |r, p| r.union(Rect::from_min_max(*p, *p)))
                    .expand(self.line_width),
            },
            Shape::Text { text, at } => Rect::from_min_size(*at, fonts.measure(text, self.font_size, Weight::Semibold)),
            Shape::Step { at } => Rect::from_center_size(*at, Vec2::splat(self.step_radius() * 2.0)),
        }
    }

    /// Whether a click at `p` lands on this annotation.
    pub fn contains(&self, p: Pos2, tolerance: f32, fonts: &Fonts) -> bool {
        match &self.shape {
            Shape::Arrow { from, to } | Shape::Line { from, to } => {
                distance_to_segment(p, *from, *to) <= self.line_width / 2.0 + tolerance
            }
            Shape::Pen(points) => points
                .windows(2)
                .any(|w| distance_to_segment(p, w[0], w[1]) <= self.line_width / 2.0 + tolerance),
            Shape::Step { at } => p.distance(*at) <= self.step_radius() + tolerance,
            _ => self.bounds(fonts).expand(tolerance).contains(p),
        }
    }

    pub fn offset(&self, d: Vec2) -> Annotation {
        let shape = match &self.shape {
            Shape::Arrow { from, to } => Shape::Arrow { from: *from + d, to: *to + d },
            Shape::Line { from, to } => Shape::Line { from: *from + d, to: *to + d },
            Shape::Box(r) => Shape::Box(r.translate(d)),
            Shape::Oval(r) => Shape::Oval(r.translate(d)),
            Shape::Highlight(r) => Shape::Highlight(r.translate(d)),
            Shape::Blur(r) => Shape::Blur(r.translate(d)),
            Shape::Pen(points) => Shape::Pen(points.iter().map(|p| *p + d).collect()),
            Shape::Text { text, at } => Shape::Text { text: text.clone(), at: *at + d },
            Shape::Step { at } => Shape::Step { at: *at + d },
        };
        Annotation { shape, ..self.clone() }
    }
}

/// Shift-drag: lines and arrows snap to 45°, everything else becomes a square.
pub fn constrained(tool: Tool, start: Pos2, p: Pos2) -> Pos2 {
    let d = p - start;
    match tool {
        Tool::Arrow | Tool::Line => {
            let step = std::f32::consts::FRAC_PI_4;
            let angle = (d.y.atan2(d.x) / step).round() * step;
            start + Vec2::new(angle.cos(), angle.sin()) * d.length()
        }
        _ => {
            let side = d.x.abs().max(d.y.abs());
            start + Vec2::new(side.copysign(d.x), side.copysign(d.y))
        }
    }
}

/// The annotation a drag from `a` to `b` makes with a drag tool.
pub fn annotation_from_drag(tool: Tool, a: Pos2, b: Pos2, color: Color32, size: StrokeSize, scale: f32) -> Annotation {
    let rect = Rect::from_two_pos(a, b);
    let shape = match tool {
        Tool::Line => Shape::Line { from: a, to: b },
        Tool::Box => Shape::Box(rect),
        Tool::Oval => Shape::Oval(rect),
        Tool::Highlight => Shape::Highlight(rect),
        Tool::Blur => Shape::Blur(rect),
        _ => Shape::Arrow { from: a, to: b },
    };
    Annotation { shape, color, line_width: size.line_width() * scale, font_size: size.font_size() * scale }
}

/// Step numbers, counted at draw time: deleting step 2 renumbers the rest.
pub fn step_numbers(annotations: &[Annotation]) -> Vec<Option<u32>> {
    let mut n = 0;
    annotations
        .iter()
        .map(|a| match a.shape {
            Shape::Step { .. } => {
                n += 1;
                Some(n)
            }
            _ => None,
        })
        .collect()
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let d = b - a;
    let length_sq = d.length_sq();
    if length_sq == 0.0 {
        return p.distance(a);
    }
    let t = ((p - a).dot(d) / length_sq).clamp(0.0, 1.0);
    p.distance(a + d * t)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use egui::{pos2, vec2};

    pub(crate) fn f() -> &'static Fonts {
        Fonts::shared()
    }
    fn ann(shape: Shape, line_width: f32, font_size: f32) -> Annotation {
        Annotation { shape, color: PALETTE[0].1, line_width, font_size }
    }
    fn arrow(a: (f32, f32), b: (f32, f32)) -> Annotation {
        arrow_w(a, b, 3.0)
    }
    fn arrow_w(a: (f32, f32), b: (f32, f32), w: f32) -> Annotation {
        ann(Shape::Arrow { from: pos2(a.0, a.1), to: pos2(b.0, b.1) }, w, 20.0)
    }
    fn line(a: (f32, f32), b: (f32, f32), w: f32) -> Annotation {
        ann(Shape::Line { from: pos2(a.0, a.1), to: pos2(b.0, b.1) }, w, 20.0)
    }
    fn boxed(r: Rect) -> Annotation {
        ann(Shape::Box(r), 3.0, 20.0)
    }
    fn pen(points: &[(f32, f32)]) -> Annotation {
        ann(Shape::Pen(points.iter().map(|p| pos2(p.0, p.1)).collect()), 3.0, 20.0)
    }
    fn text(s: &str) -> Annotation {
        ann(Shape::Text { text: s.into(), at: pos2(0., 0.) }, 3.0, 20.0)
    }
    fn step(at: (f32, f32), font_size: f32) -> Annotation {
        ann(Shape::Step { at: pos2(at.0, at.1) }, 3.0, font_size)
    }

    #[test]
    fn arrow_shorter_than_4px_is_tiny() {
        assert!(arrow((0., 0.), (3., 0.)).is_tiny());
        assert!(!arrow((0., 0.), (4., 0.)).is_tiny());
    }
    #[test]
    fn thin_box_is_tiny() {
        assert!(boxed(Rect::from_min_size(pos2(0., 0.), vec2(3., 10.))).is_tiny());
        assert!(!boxed(Rect::from_min_size(pos2(0., 0.), vec2(4., 10.))).is_tiny());
    }
    #[test]
    fn blank_text_is_tiny() {
        assert!(text("  ").is_tiny());
        assert!(!text("a").is_tiny());
    }
    #[test]
    fn one_point_pen_is_tiny() {
        assert!(pen(&[(1., 1.)]).is_tiny());
        assert!(!pen(&[(1., 1.), (2., 2.)]).is_tiny());
    }
    #[test]
    fn line_hit_uses_half_width_plus_tolerance() {
        let a = line((0., 0.), (100., 0.), 4.0);
        assert!(a.contains(pos2(50., 5.), 3.0, f()));
        assert!(!a.contains(pos2(50., 5.1), 3.0, f()));
    }
    #[test]
    fn step_hit_uses_radius() {
        let s = step((50., 50.), 20.0); // r = 16
        assert!(s.contains(pos2(66., 50.), 0.0, f()));
        assert!(!s.contains(pos2(67., 50.), 0.0, f()));
    }
    #[test]
    fn arrow_bounds_pad_by_twice_width() {
        assert_eq!(arrow_w((10., 10.), (20., 30.), 3.0).bounds(f()), Rect::from_min_max(pos2(4., 4.), pos2(26., 36.)));
    }
    #[test]
    fn text_bounds_follow_measure() {
        let size = f().measure("Hello", 20.0, Weight::Semibold);
        assert_eq!(text("Hello").bounds(f()), Rect::from_min_size(pos2(0., 0.), size));
    }
    #[test]
    fn offset_moves_every_point() {
        assert_eq!(pen(&[(1., 1.), (2., 3.)]).offset(vec2(10., 20.)).shape, Shape::Pen(vec![pos2(11., 21.), pos2(12., 23.)]));
    }
    #[test]
    fn shift_snaps_lines_to_45_degrees() {
        let p = constrained(Tool::Line, pos2(0., 0.), pos2(10., 9.));
        assert!((p.x - p.y).abs() < 1e-3 && (p.x - 9.5131).abs() < 1e-3, "{p:?}");
    }
    #[test]
    fn shift_makes_squares() {
        assert_eq!(constrained(Tool::Box, pos2(0., 0.), pos2(10., -3.)), pos2(10., -10.));
    }
    #[test]
    fn drag_sizes_scale_with_capture() {
        let a = annotation_from_drag(Tool::Box, pos2(0., 0.), pos2(50., 50.), PALETTE[0].1, StrokeSize::Medium, 1.25);
        assert_eq!(a.line_width, 3.75);
        assert_eq!(a.font_size, 25.0);
        assert_eq!(a.shape, Shape::Box(Rect::from_min_max(pos2(0., 0.), pos2(50., 50.))));
    }
    #[test]
    fn drag_with_other_tools_makes_arrows() {
        let a = annotation_from_drag(Tool::Select, pos2(0., 0.), pos2(5., 5.), PALETTE[0].1, StrokeSize::Small, 1.0);
        assert_eq!(a.shape, Shape::Arrow { from: pos2(0., 0.), to: pos2(5., 5.) });
    }
    #[test]
    fn steps_number_in_order_and_renumber() {
        let v = vec![step((0., 0.), 20.), arrow((0., 0.), (9., 9.)), step((5., 5.), 20.)];
        assert_eq!(step_numbers(&v), vec![Some(1), None, Some(2)]);
    }
    #[test]
    fn tool_keys_round_trip() {
        for t in Tool::ALL {
            assert_eq!(Tool::from_key(t.key()), Some(t));
        }
        assert_eq!(Tool::from_key('R'), Some(Tool::Box));
        assert_eq!(Tool::from_key('z'), None);
    }
    #[test]
    fn size_steps_clamp() {
        assert_eq!(StrokeSize::Small.smaller(), StrokeSize::Small);
        assert_eq!(StrokeSize::ExtraLarge.larger(), StrokeSize::ExtraLarge);
        assert_eq!(StrokeSize::Medium.larger(), StrokeSize::Large);
    }
    #[test]
    fn size_values_match_mac() {
        let lw: Vec<f32> = StrokeSize::ALL.iter().map(|s| s.line_width()).collect();
        let fs: Vec<f32> = StrokeSize::ALL.iter().map(|s| s.font_size()).collect();
        assert_eq!(lw, vec![2., 3., 5., 8.]);
        assert_eq!(fs, vec![14., 20., 28., 40.]);
    }
}
