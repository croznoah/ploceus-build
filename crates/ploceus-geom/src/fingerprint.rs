//! Content fingerprints of geometry: every number that defines a curve or surface, fed
//! bit for bit to a hasher, for caches of results that depend only on the geometry.
//!
//! Each impl names every field (no `..`), so a field added later fails to compile here
//! until it is hashed or explicitly left out. Values derived from the others (a spline's
//! sample grid) are left out.

use crate::curve::{Curve, Section};
use crate::frame::Frame;
use crate::pcurve::{PCurve, Track};
use crate::surface::Surface;
use crate::vec::{Vec2, Vec3};
use std::hash::Hasher;

pub trait Fingerprint {
    fn fingerprint<H: Hasher>(&self, h: &mut H);
}

impl Fingerprint for f64 {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        h.write_u64(self.to_bits());
    }
}

impl Fingerprint for bool {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        h.write_u8(*self as u8);
    }
}

impl Fingerprint for usize {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        h.write_u64(*self as u64);
    }
}

impl Fingerprint for i8 {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        h.write_i8(*self);
    }
}

impl<T: Fingerprint> Fingerprint for [T] {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        h.write_usize(self.len());
        for x in self {
            x.fingerprint(h);
        }
    }
}

impl<T: Fingerprint> Fingerprint for Vec<T> {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        self.as_slice().fingerprint(h);
    }
}

impl<T: Fingerprint> Fingerprint for Option<T> {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        match self {
            None => h.write_u8(0),
            Some(x) => {
                h.write_u8(1);
                x.fingerprint(h);
            }
        }
    }
}

impl<T: Fingerprint> Fingerprint for std::sync::Arc<T> {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        (**self).fingerprint(h);
    }
}

impl Fingerprint for Vec2 {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        let Vec2 { x, y } = self;
        x.fingerprint(h);
        y.fingerprint(h);
    }
}

impl Fingerprint for Vec3 {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        let Vec3 { x, y, z } = self;
        x.fingerprint(h);
        y.fingerprint(h);
        z.fingerprint(h);
    }
}

impl Fingerprint for Frame {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        let Frame { origin, x, y, z } = self;
        origin.fingerprint(h);
        x.fingerprint(h);
        y.fingerprint(h);
        z.fingerprint(h);
    }
}

impl Fingerprint for Surface {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        match self {
            Surface::Plane { frame } => {
                h.write_u8(0);
                frame.fingerprint(h);
            }
            Surface::Cylinder { frame, radius } => {
                h.write_u8(1);
                frame.fingerprint(h);
                radius.fingerprint(h);
            }
            Surface::Cone { frame, radius, half_angle } => {
                h.write_u8(2);
                frame.fingerprint(h);
                radius.fingerprint(h);
                half_angle.fingerprint(h);
            }
            Surface::Sphere { frame, radius } => {
                h.write_u8(3);
                frame.fingerprint(h);
                radius.fingerprint(h);
            }
            Surface::Torus { frame, major, minor } => {
                h.write_u8(4);
                frame.fingerprint(h);
                major.fingerprint(h);
                minor.fingerprint(h);
            }
            Surface::Spline(s) => {
                h.write_u8(5);
                s.fingerprint(h);
            }
        }
    }
}

impl Fingerprint for Section {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        let Section { base, radius, slope, other, branch, tube, .. } = self;
        base.fingerprint(h);
        radius.fingerprint(h);
        slope.fingerprint(h);
        other.fingerprint(h);
        branch.fingerprint(h);
        tube.fingerprint(h);
    }
}

impl Fingerprint for Curve {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        match self {
            Curve::Line { origin, dir } => {
                h.write_u8(0);
                origin.fingerprint(h);
                dir.fingerprint(h);
            }
            Curve::Circle { frame, radius } => {
                h.write_u8(1);
                frame.fingerprint(h);
                radius.fingerprint(h);
            }
            Curve::Section(s) => {
                h.write_u8(2);
                s.fingerprint(h);
            }
            Curve::Spline(s) => {
                h.write_u8(3);
                s.fingerprint(h);
            }
        }
    }
}

impl Fingerprint for Track {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        let Track { t0, t1, uv } = self;
        t0.fingerprint(h);
        t1.fingerprint(h);
        uv.fingerprint(h);
    }
}

impl Fingerprint for PCurve {
    fn fingerprint<H: Hasher>(&self, h: &mut H) {
        match self {
            PCurve::Line { origin, dir } => {
                h.write_u8(0);
                origin.fingerprint(h);
                dir.fingerprint(h);
            }
            PCurve::Circle { center, ax, ay } => {
                h.write_u8(1);
                center.fingerprint(h);
                ax.fingerprint(h);
                ay.fingerprint(h);
            }
            PCurve::OnSurface { curve, surf, t_c, uv_c, slope, vslope, track } => {
                h.write_u8(2);
                curve.fingerprint(h);
                surf.fingerprint(h);
                t_c.fingerprint(h);
                uv_c.fingerprint(h);
                slope.fingerprint(h);
                vslope.fingerprint(h);
                track.fingerprint(h);
            }
        }
    }
}
