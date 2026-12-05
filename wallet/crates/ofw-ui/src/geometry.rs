//! This module holds points, sizes, rectangles and padding in logical toolkit points.

/// `Point` is a position in logical points, with x pointing right and y pointing down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    /// This is the horizontal offset from the origin.
    pub x: f32,
    /// This is the vertical offset from the origin.
    pub y: f32,
}

impl Point {
    /// This point sits at the origin.
    pub const ZERO: Point = Point { x: 0.0, y: 0.0 };

    /// `new` builds a point from logical coordinates.
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    /// `offset` shifts the point by `dx` and `dy`.
    pub fn offset(self, dx: f32, dy: f32) -> Point {
        Point::new(self.x + dx, self.y + dy)
    }

    /// `is_finite` reports whether both coordinates are finite numbers.
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }
}

/// `Size` is a width and height in logical points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    /// This is the width in logical points.
    pub w: f32,
    /// This is the height in logical points.
    pub h: f32,
}

impl Size {
    /// This size has zero width and zero height.
    pub const ZERO: Size = Size { w: 0.0, h: 0.0 };

    /// `new` builds a size from logical dimensions.
    pub const fn new(w: f32, h: f32) -> Size {
        Size { w, h }
    }

    /// `is_finite` reports whether both dimensions are finite numbers.
    pub fn is_finite(self) -> bool {
        self.w.is_finite() && self.h.is_finite()
    }

    /// `is_empty` reports whether the size has no positive area or holds a non-finite number.
    pub fn is_empty(self) -> bool {
        !self.is_finite() || self.w <= 0.0 || self.h <= 0.0
    }
}

/// `Rect` is a rectangle in logical points, from its top-left corner at (`x`, `y`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// This is the left edge.
    pub x: f32,
    /// This is the top edge.
    pub y: f32,
    /// This is the width.
    pub w: f32,
    /// This is the height.
    pub h: f32,
}

impl Rect {
    /// This rectangle sits at the origin with zero area.
    pub const ZERO: Rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    /// `new` builds a rectangle from its corner and dimensions.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// `from_origin_size` builds a rectangle from a top-left point and a size.
    pub const fn from_origin_size(origin: Point, size: Size) -> Rect {
        Rect {
            x: origin.x,
            y: origin.y,
            w: size.w,
            h: size.h,
        }
    }

    /// `origin` returns the top-left corner.
    pub const fn origin(self) -> Point {
        Point::new(self.x, self.y)
    }

    /// `size` returns the rectangle dimensions.
    pub const fn size(self) -> Size {
        Size::new(self.w, self.h)
    }

    /// `right` returns the right edge coordinate.
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    /// `bottom` returns the bottom edge coordinate.
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    /// `is_empty` reports whether the rectangle has no positive finite area.
    pub fn is_empty(self) -> bool {
        !self.origin().is_finite()
            || !self.size().is_finite()
            || !self.right().is_finite()
            || !self.bottom().is_finite()
            || self.w <= 0.0
            || self.h <= 0.0
    }

    /// `contains` reports whether `point` lies inside the rectangle.
    pub fn contains(self, point: Point) -> bool {
        !self.is_empty()
            && point.is_finite()
            && point.x >= self.x
            && point.x < self.right()
            && point.y >= self.y
            && point.y < self.bottom()
    }

    /// `intersect` returns the shared region of two rectangles, or `None` when they stay apart.
    pub fn intersect(self, other: Rect) -> Option<Rect> {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        (x1 > x0 && y1 > y0).then(|| Rect::new(x0, y0, x1 - x0, y1 - y0))
    }

    /// `union` returns the smallest rectangle that encloses both rectangles.
    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = self.right().max(other.right());
        let y1 = self.bottom().max(other.bottom());
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }

    /// `inset` shrinks every edge inward by `amount`.
    pub fn inset(self, amount: f32) -> Rect {
        let twice = amount * 2.0;
        Rect::new(
            self.x + amount,
            self.y + amount,
            (self.w - twice).max(0.0),
            (self.h - twice).max(0.0),
        )
    }

    /// `outset` expands every edge outward by `amount`.
    pub fn outset(self, amount: f32) -> Rect {
        let twice = amount * 2.0;
        Rect::new(
            self.x - amount,
            self.y - amount,
            (self.w + twice).max(0.0),
            (self.h + twice).max(0.0),
        )
    }

    /// `translate` shifts the rectangle origin by `delta`.
    pub fn translate(self, delta: Point) -> Rect {
        Rect::new(self.x + delta.x, self.y + delta.y, self.w, self.h)
    }

    /// `to_device` converts logical points to device pixels at `scale`, snapping edges in `f64`.
    pub fn to_device(self, scale: f32) -> ofw_raster::Rect {
        let s = f64::from(scale);
        let x0 = round_device(f64::from(self.x) * s);
        let y0 = round_device(f64::from(self.y) * s);
        let x1 = round_device((f64::from(self.x) + f64::from(self.w)) * s);
        let y1 = round_device((f64::from(self.y) + f64::from(self.h)) * s);
        ofw_raster::Rect::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32)
    }
}

/// An edge that lands on half a device pixel comes out a little above or below the half,
/// depending on the order its offsets were added in. That float noise stays under 0.004 pixels
/// even at the 16,384-pixel canvas limit. This bias sits above it, so every such edge rounds up,
/// and it stays small, so a real width like 10.49 points still rounds down.
const HALF_PIXEL_BIAS: f64 = 1.0 / 128.0;

/// `round_device` rounds a device coordinate to a whole pixel, so two neighbours that share an
/// edge in points also share it in pixels.
pub(crate) fn round_device(value: f64) -> f64 {
    (value + 0.5 + HALF_PIXEL_BIAS).floor()
}

/// `Padding` holds inner spacing on each side of a container in logical points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
    /// This is the spacing above the content.
    pub top: f32,
    /// This is the spacing to the right of the content.
    pub right: f32,
    /// This is the spacing below the content.
    pub bottom: f32,
    /// This is the spacing to the left of the content.
    pub left: f32,
}

impl Padding {
    /// This padding adds zero spacing on every side.
    pub const ZERO: Padding = Padding {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// `new` sets each side individually.
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Padding {
        Padding {
            top,
            right,
            bottom,
            left,
        }
    }

    /// `all` sets the same spacing on every side.
    pub const fn all(value: f32) -> Padding {
        Padding {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// `xy` sets horizontal and vertical spacing separately.
    pub const fn xy(horizontal: f32, vertical: f32) -> Padding {
        Padding {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    /// `horizontal` returns the combined left and right spacing.
    pub fn horizontal(self) -> f32 {
        (f64::from(non_neg(self.left)) + f64::from(non_neg(self.right))).min(f64::from(f32::MAX))
            as f32
    }

    /// `vertical` returns the combined top and bottom spacing.
    pub fn vertical(self) -> f32 {
        (f64::from(non_neg(self.top)) + f64::from(non_neg(self.bottom))).min(f64::from(f32::MAX))
            as f32
    }

    pub(crate) fn sanitized(self) -> Padding {
        Padding {
            top: non_neg(self.top),
            right: non_neg(self.right),
            bottom: non_neg(self.bottom),
            left: non_neg(self.left),
        }
    }
}

impl From<f32> for Padding {
    fn from(value: f32) -> Padding {
        Padding::all(value)
    }
}

pub(crate) fn non_neg(value: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}
