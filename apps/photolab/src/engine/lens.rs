//! Lens correction from DNG opcode lists.
//!
//! A DNG can carry opcode lists: small programs the camera writes for the raw converter. This parses
//! the lists and keeps the one correction the pipeline applies, `WarpRectilinear` (distortion and
//! lateral chromatic aberration), from list 3, which runs on the demosaiced image. Every other
//! opcode is reported, not applied, so a file that needs more than we do is visible as such.
//!
//! Checked against a Leica Q3 43 file: with the warp applied, a render lines up with the camera's own
//! corrected JPEG to the pixel in every corner; without it, the corners are about 100 px off.
use anyhow::{Result, bail, ensure};

const WARP_RECTILINEAR: u32 = 1;
const OPTIONAL: u32 = 1;

/// A radial and tangential warp, per color plane: the DNG `WarpRectilinear` opcode.
#[derive(Clone, Debug, PartialEq)]
pub struct WarpRectilinear {
    /// Per plane (red, green, blue): `kr0..kr3` (radial) then `kt0`, `kt1` (tangential).
    pub planes: [[f64; 6]; 3],
    /// The optical center, as a fraction of the active area.
    pub center: [f64; 2],
}

/// An opcode this program saw but does not apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub list: u8,
    pub id: u32,
    /// An optional opcode may be ignored without changing what the file means.
    pub optional: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LensCorrection {
    pub warp: Option<WarpRectilinear>,
    pub skipped: Vec<Skipped>,
}

/// The warp's uniform: per-plane coefficients and the geometry that normalizes a position.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WarpUniform {
    /// Two vec4 per plane: `[kr0, kr1, kr2, kr3]`, then `[kt0, kt1, 0, 0]`.
    pub planes: [[f32; 4]; 6],
    /// Optical center in active-area pixels, then the reciprocal of the normalizing radius.
    pub geometry: [f32; 3],
}

impl WarpRectilinear {
    /// The farthest-corner distance from the center, in pixels: the radius that normalizes to 1.
    pub fn normalizing_radius(&self, active: [u32; 2]) -> f64 {
        let (w, h) = (f64::from(active[0]), f64::from(active[1]));
        let (cx, cy) = (self.center[0] * w, self.center[1] * h);
        (cx.max(w - cx)).hypot(cy.max(h - cy))
    }

    /// Where the corrected image takes pixel `position` (active-area pixels, edges at integers)
    /// from: the source position for this plane. The CPU statement of `warp_source` in the shader,
    /// which the GPU tests check it against.
    #[cfg(test)]
    pub fn source(&self, plane: usize, position: [f64; 2], active: [u32; 2]) -> [f64; 2] {
        let m = self.normalizing_radius(active);
        let center = [self.center[0] * f64::from(active[0]), self.center[1] * f64::from(active[1])];
        let (x, y) = ((position[0] - center[0]) / m, (position[1] - center[1]) / m);
        let [kr0, kr1, kr2, kr3, kt0, kt1] = self.planes[plane];
        let r2 = x * x + y * y;
        let f = kr0 + r2 * (kr1 + r2 * (kr2 + r2 * kr3));
        let sx = f * x + kt0 * 2.0 * x * y + kt1 * (r2 + 2.0 * x * x);
        let sy = f * y + kt1 * 2.0 * x * y + kt0 * (r2 + 2.0 * y * y);
        [sx * m + center[0], sy * m + center[1]]
    }

    pub fn uniform(&self, active: [u32; 2]) -> WarpUniform {
        let m = self.normalizing_radius(active);
        let planes = std::array::from_fn(|i| {
            let k = &self.planes[i / 2];
            if i % 2 == 0 {
                [k[0] as f32, k[1] as f32, k[2] as f32, k[3] as f32]
            } else {
                [k[4] as f32, k[5] as f32, 0.0, 0.0]
            }
        });
        WarpUniform {
            planes,
            geometry: [
                (self.center[0] * f64::from(active[0])) as f32,
                (self.center[1] * f64::from(active[1])) as f32,
                (1.0 / m) as f32,
            ],
        }
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        ensure!(self.0.len() >= n, "the opcode list ends early");
        let (head, tail) = self.0.split_at(n);
        self.0 = tail;
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().expect("four bytes")))
    }

    fn f64(&mut self) -> Result<f64> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into().expect("eight bytes")))
    }
}

fn parse_warp(data: &[u8]) -> Result<WarpRectilinear> {
    let mut reader = Reader(data);
    let planes = reader.u32()?;
    ensure!(planes == 1 || planes == 3, "WarpRectilinear for {planes} planes is not supported");
    ensure!(
        data.len() == 4 + 48 * planes as usize + 16,
        "WarpRectilinear has {} bytes for {planes} planes",
        data.len()
    );
    let mut coefficients = Vec::new();
    for _ in 0..planes {
        let mut plane = [0.0; 6];
        for value in &mut plane {
            *value = reader.f64()?;
            ensure!(value.is_finite(), "a WarpRectilinear coefficient is not finite");
        }
        coefficients.push(plane);
    }
    let center = [reader.f64()?, reader.f64()?];
    ensure!(
        center.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c)),
        "the WarpRectilinear center {center:?} lies outside the image"
    );
    // One plane applies to all three.
    let planes = std::array::from_fn(|i| coefficients[i.min(coefficients.len() - 1)]);
    Ok(WarpRectilinear { planes, center })
}

/// Parse the three opcode lists. Fails only on a list that is malformed; unknown opcodes are skipped.
pub fn parse(lists: [Option<&[u8]>; 3]) -> Result<LensCorrection> {
    let mut result = LensCorrection::default();
    for (index, list) in lists.into_iter().enumerate() {
        let Some(list) = list else { continue };
        let list_number = index as u8 + 1;
        let mut reader = Reader(list);
        for _ in 0..reader.u32()? {
            let (id, _version, flags, size) = (reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?);
            let data = reader.take(size as usize)?;
            if id == WARP_RECTILINEAR && list_number == 3 && result.warp.is_none() {
                result.warp = Some(parse_warp(data)?);
            } else {
                result.skipped.push(Skipped { list: list_number, id, optional: flags & OPTIONAL != 0 });
            }
        }
        if !reader.0.is_empty() {
            bail!("opcode list {list_number} has {} trailing bytes", reader.0.len());
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OpcodeList3 of a Leica Q3 43 (APO-Summicron 43 mm) DNG: one WarpRectilinear for three planes.
    /// Lens calibration numbers only, no image data.
    pub(crate) const Q3_OPCODE_LIST_3: [u8; 184] = [
        0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x01, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0xa4, 0x00, 0x00, 0x00, 0x03, 0x3f, 0xef, 0xcd, 0xa6, 0xbd, 0xec, 0x0c, 0x92, 0x3f, 0x8f, 0x75, 0x63,
        0x9e, 0x50, 0xe1, 0x62, 0xbf, 0xbd, 0x10, 0x70, 0x1b, 0xaf, 0x48, 0x34, 0x3f, 0x9b, 0x1c, 0x88, 0xb1, 0x0a,
        0xd7, 0x94, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x3f, 0xef, 0xcb, 0xb9, 0x74, 0xad, 0x10, 0x18, 0x3f, 0x90, 0x55, 0x0a, 0xa5, 0xb4, 0x68, 0xfd, 0xbf, 0xbd,
        0x3e, 0xc5, 0x69, 0xe1, 0x45, 0x90, 0x3f, 0x9b, 0x4e, 0x92, 0x91, 0xc3, 0x4b, 0x88, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0xef, 0xca, 0x1e, 0xeb, 0xab,
        0xbd, 0x25, 0x3f, 0x91, 0x50, 0x07, 0x44, 0xf0, 0x41, 0xfa, 0xbf, 0xbd, 0x83, 0xd3, 0x4a, 0x8a, 0x77, 0x44,
        0x3f, 0x9b, 0x8d, 0x3b, 0xe3, 0xaf, 0xd7, 0x0d, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0xe0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0xe0, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];

    const ACTIVE: [u32; 2] = [9536, 6344];

    #[test]
    fn the_leica_opcode_list_parses_to_three_planes_centered_in_the_image() {
        let lens = parse([None, None, Some(&Q3_OPCODE_LIST_3)]).unwrap();
        assert!(lens.skipped.is_empty());
        let warp = lens.warp.expect("a warp");
        assert_eq!(warp.center, [0.5, 0.5]);
        assert!((warp.planes[0][0] - 0.99385392).abs() < 1e-8);
        assert!((warp.planes[1][1] - 0.01594941).abs() < 1e-8);
        assert!((warp.planes[2][2] + 0.11529275).abs() < 1e-8);
        assert!(warp.planes.iter().all(|p| p[4] == 0.0 && p[5] == 0.0), "no tangential terms");
    }

    #[test]
    fn the_correction_is_nothing_at_the_center_and_pulls_the_corners_inward() {
        let warp = parse([None, None, Some(&Q3_OPCODE_LIST_3)]).unwrap().warp.unwrap();
        let center = [4768.0, 3172.0];
        for plane in 0..3 {
            let source = warp.source(plane, center, ACTIVE);
            assert!((source[0] - center[0]).abs() < 1e-9 && (source[1] - center[1]).abs() < 1e-9);
        }
        let m = warp.normalizing_radius(ACTIVE);
        assert!((m - 4768f64.hypot(3172.0)).abs() < 1e-9);
        // The far corner (r = 1) takes its pixels from about 446 px closer to the center.
        let corner = [0.0, 0.0];
        let source = warp.source(1, corner, ACTIVE);
        let pulled = (source[0] - corner[0]).hypot(source[1] - corner[1]);
        assert!((pulled - (m - warp.planes[1][..4].iter().sum::<f64>() * m)).abs() < 1.0, "{pulled}");
        assert!((440.0..455.0).contains(&(m - (source[0] - center[0]).hypot(source[1] - center[1]))), "{source:?}");
        // The planes differ by under a pixel at the corner: lateral chromatic aberration.
        let (red, blue) = (warp.source(0, corner, ACTIVE), warp.source(2, corner, ACTIVE));
        let spread = (red[0] - blue[0]).hypot(red[1] - blue[1]);
        assert!((0.5..2.0).contains(&spread), "{spread}");
    }

    #[test]
    fn a_tangential_term_moves_points_off_the_radial_line() {
        let mut warp = parse([None, None, Some(&Q3_OPCODE_LIST_3)]).unwrap().warp.unwrap();
        let on_axis = warp.source(1, [4768.0 + 1000.0, 3172.0], ACTIVE);
        assert!((on_axis[1] - 3172.0).abs() < 1e-9, "radial only: stays on the horizontal axis");
        warp.planes[1][4] = 0.01;
        let off_axis = warp.source(1, [4768.0 + 1000.0, 3172.0], ACTIVE);
        assert!((off_axis[1] - 3172.0).abs() > 0.01, "tangential kt0 pushes it vertically");
    }

    #[test]
    fn the_uniform_matches_the_cpu_math_for_a_single_plane_list() {
        // One plane applies to all three.
        let mut list = Q3_OPCODE_LIST_3[..20 + 4 + 48].to_vec();
        list.extend_from_slice(&Q3_OPCODE_LIST_3[20 + 4 + 48 * 3..]);
        list[16..20].copy_from_slice(&(4u32 + 48 + 16).to_be_bytes());
        list[20..24].copy_from_slice(&1u32.to_be_bytes());
        let warp = parse([None, None, Some(&list)]).unwrap().warp.unwrap();
        assert_eq!(warp.planes[0], warp.planes[2]);
        let uniform = warp.uniform(ACTIVE);
        assert_eq!(uniform.planes[0][0], warp.planes[0][0] as f32);
        assert_eq!(uniform.planes[2][0], uniform.planes[4][0]);
        assert!((uniform.geometry[2] as f64 - 1.0 / warp.normalizing_radius(ACTIVE)).abs() < 1e-9);
    }

    #[test]
    fn other_opcodes_are_reported_and_malformed_lists_are_rejected() {
        // Count 1: opcode 9 (GainMap) in list 2, optional flag set, three data bytes.
        let gain_map = [0, 0, 0, 1, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 3, 7, 7, 7];
        let lens = parse([None, Some(&gain_map), None]).unwrap();
        assert_eq!(lens.warp, None);
        assert_eq!(lens.skipped, [Skipped { list: 2, id: 9, optional: true }]);
        // A truncated list, trailing bytes, a bad plane count and a non-finite value all fail.
        assert!(parse([None, None, Some(&Q3_OPCODE_LIST_3[..100])]).is_err());
        let mut trailing = Q3_OPCODE_LIST_3.to_vec();
        trailing.push(0);
        assert!(parse([None, None, Some(&trailing)]).is_err());
        let mut planes = Q3_OPCODE_LIST_3;
        planes[23] = 2;
        assert!(parse([None, None, Some(&planes)]).is_err());
        let mut nan = Q3_OPCODE_LIST_3;
        nan[24..32].copy_from_slice(&f64::NAN.to_be_bytes());
        assert!(parse([None, None, Some(&nan)]).is_err());
        assert!(parse([None, None, None]).unwrap().warp.is_none());
    }
}
