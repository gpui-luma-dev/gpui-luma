//! Color math on the CPU: camera to the linear Rec.2020 working space, and working to display.
use anyhow::{Context as _, Result};
use xgpui_color::{BradfordAdaptation, RgbDefinition, RgbSpace, WhitePoint, cct::Cct, wgsl};

pub type Matrix = [[f64; 3]; 3];

pub fn mul(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

pub fn mul_vec(a: Matrix, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}

pub fn invert(m: Matrix) -> Result<Matrix> {
    let cof = |r: usize, c: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
        m[r1][c1] * m[r2][c2] - m[r1][c2] * m[r2][c1]
    };
    let det: f64 = (0..3).map(|c| m[0][c] * cof(0, c)).sum();
    anyhow::ensure!(det.is_finite() && det.abs() > 1e-12, "singular color matrix");
    Ok(std::array::from_fn(|i| std::array::from_fn(|j| cof(j, i) / det)))
}

/// Camera RGB (black subtracted, scaled to 0..1) to linear Rec.2020.
///
/// The camera's `ColorMatrix` maps XYZ to camera RGB under the calibration illuminant. Inverting it
/// gives the XYZ of the scene; the as-shot neutral's XYZ is the scene white, which Bradford adapts
/// to D65. Y is scaled so the as-shot neutral lands on 1.0, so camera white is display white.
pub fn camera_to_working(xyz_to_cam: Matrix, neutral: [f64; 3]) -> Result<Matrix> {
    let cam_to_xyz = invert(xyz_to_cam)?;
    let scene_white = mul_vec(cam_to_xyz, neutral);
    let white = WhitePoint::from_xyz(scene_white).context("the as-shot white is not a valid color")?;
    let adapt = BradfordAdaptation::new(white, WhitePoint::D65).matrix();
    let scale = 1.0 / scene_white[1];
    let to_xyz: Matrix = mul(adapt, cam_to_xyz).map(|row| row.map(|v| v * scale));
    Ok(mul(working().xyz_d65_to_linear_matrix(), to_xyz))
}

/// A color matrix and the color temperature of the illuminant it was measured under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Illuminated {
    pub kelvin: f64,
    pub matrix: Matrix,
}

/// A camera's calibration: XYZ to camera RGB under daylight, and usually under a warm light too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    pub daylight: Illuminated,
    pub warm: Option<Illuminated>,
}

impl Calibration {
    /// A camera with one matrix, taken as measured under D65.
    pub fn single(matrix: Matrix) -> Self {
        Self { daylight: Illuminated { kelvin: 6504.0, matrix }, warm: None }
    }

    /// The matrix for a scene lit at `kelvin`: the DNG rule, blending the two linearly in 1 / T and
    /// holding the nearer one outside their range.
    pub fn at(&self, kelvin: f64) -> Matrix {
        let Some(warm) = self.warm else {
            return self.daylight.matrix;
        };
        let day = self.daylight;
        let weight = ((1.0 / kelvin - 1.0 / day.kelvin) / (1.0 / warm.kelvin - 1.0 / day.kelvin)).clamp(0.0, 1.0);
        std::array::from_fn(|i| {
            std::array::from_fn(|j| day.matrix[i][j] + (warm.matrix[i][j] - day.matrix[i][j]) * weight)
        })
    }

    /// The matrix for the scene whose white the camera recorded as `neutral`. The temperature of
    /// that white depends on the matrix, so the two are found together by iteration.
    pub fn for_neutral(&self, neutral: [f64; 3]) -> Matrix {
        let mut matrix = self.daylight.matrix;
        for _ in 0..30 {
            let Ok(white) = as_shot_cct(matrix, neutral) else { break };
            let next = self.at(white.kelvin());
            let moved = (0..9).map(|k| (next[k / 3][k % 3] - matrix[k / 3][k % 3]).abs()).fold(0.0, f64::max);
            matrix = next;
            if moved < 1e-10 {
                break;
            }
        }
        matrix
    }
}

/// The scene white the camera saw: the as-shot neutral through the inverse color matrix.
pub fn scene_white(xyz_to_cam: Matrix, neutral: [f64; 3]) -> Result<WhitePoint> {
    WhitePoint::from_xyz(mul_vec(invert(xyz_to_cam)?, neutral)).context("the as-shot white is not a valid color")
}

/// The scene white as a color temperature and Duv. Fails for whites off the locus code's range.
pub fn as_shot_cct(xyz_to_cam: Matrix, neutral: [f64; 3]) -> Result<Cct> {
    scene_white(xyz_to_cam, neutral)?
        .cct()
        .context("the as-shot white is outside the temperature range")
}

/// The camera RGB a white of this chromaticity would produce, scaled so green is 1.
pub fn neutral_for(xyz_to_cam: Matrix, white: WhitePoint) -> [f64; 3] {
    let neutral = mul_vec(xyz_to_cam, white.xyz());
    neutral.map(|v| v / neutral[1])
}

/// Re-balance working-space pixels developed with the as-shot white balance to `target`: the
/// scene illuminant the user now says it was. Identity when `target` is the as-shot illuminant. The
/// camera matrix follows the temperature, as the as-shot one did.
pub fn wb_correction(calibration: &Calibration, as_shot: [f64; 3], target: Cct) -> Result<Matrix> {
    let matrix = calibration.at(target.kelvin());
    let wanted = camera_to_working(matrix, neutral_for(matrix, target.white_point()?))?;
    let shot = camera_to_working(calibration.for_neutral(as_shot), as_shot)?;
    Ok(mul(wanted, invert(shot)?))
}

/// The working space: linear Rec.2020.
pub fn working() -> RgbDefinition {
    RgbDefinition::linear_space(RgbSpace::Rec2020)
}

/// The working space's luma weights: the Y row of its RGB to XYZ matrix.
pub fn working_luma() -> [f64; 3] {
    working().linear_to_xyz_d65_matrix()[1]
}

/// The display space's luma weights: the Y row of Display P3's RGB to XYZ matrix.
pub fn display_luma() -> [f64; 3] {
    RgbDefinition::linear_space(RgbSpace::DisplayP3).linear_to_xyz_d65_matrix()[1]
}

/// Linear Rec.2020 to linear Display P3, the surface's format.
pub fn working_to_display() -> Matrix {
    working().linear_to_linear_matrix(&RgbDefinition::linear_space(RgbSpace::DisplayP3))
}

/// A WGSL `mat3x3<f32>`: three padded columns.
pub fn wgsl_matrix(m: Matrix) -> Result<[[f32; 4]; 3]> {
    wgsl::mat3x3_from_row_major(m).context("matrix does not fit in f32")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: [f64; 3], b: [f64; 3], tolerance: f64) {
        for i in 0..3 {
            assert!((a[i] - b[i]).abs() < tolerance, "{a:?} != {b:?}");
        }
    }

    /// The Leica Q3 43's D65 matrix and as-shot neutral, from a sample DNG's tags.
    const Q3_D65: Matrix = [[0.6869, -0.1996, -0.0548], [-0.445, 1.1611, 0.2411], [-0.1223, 0.2018, 0.5204]];
    const Q3_NEUTRAL: [f64; 3] = [0.4553134727, 1.0, 0.5553145336];

    #[test]
    fn as_shot_neutral_maps_to_working_white() {
        let m = camera_to_working(Q3_D65, Q3_NEUTRAL).unwrap();
        close(mul_vec(m, Q3_NEUTRAL), [1., 1., 1.], 1e-6);
        // Half the neutral is half the white: the transform is linear.
        close(mul_vec(m, Q3_NEUTRAL.map(|v| v * 0.5)), [0.5, 0.5, 0.5], 1e-6);
    }

    #[test]
    fn white_balance_follows_the_neutral() {
        // The same camera under a warmer scene: its own neutral must still land on white.
        let warm = [0.35, 1.0, 0.75];
        let m = camera_to_working(Q3_D65, warm).unwrap();
        close(mul_vec(m, warm), [1., 1., 1.], 1e-6);
    }

    #[test]
    fn display_matrix_keeps_white_and_widens_nothing_for_neutrals() {
        close(mul_vec(working_to_display(), [1., 1., 1.]), [1., 1., 1.], 1e-6);
        close(mul_vec(working_to_display(), [0.18; 3]), [0.18; 3], 1e-6);
    }

    #[test]
    fn rebalancing_to_the_as_shot_illuminant_changes_nothing() {
        let shot = as_shot_cct(Q3_D65, Q3_NEUTRAL).unwrap();
        let m = wb_correction(&Calibration::single(Q3_D65), Q3_NEUTRAL, shot).unwrap();
        for i in 0..3 {
            close(m[i], std::array::from_fn(|j| f64::from(u8::from(i == j))), 1e-6);
        }
        // The Q3 sample's scene white is a plausible daylight-ish temperature.
        assert!((2500.0..9000.0).contains(&shot.kelvin()), "{}", shot.kelvin());
    }

    #[test]
    fn a_higher_temperature_warms_and_a_higher_duv_goes_green() {
        let shot = as_shot_cct(Q3_D65, Q3_NEUTRAL).unwrap();
        let warm = Cct::new(shot.kelvin() + 1500.0, shot.duv()).unwrap();
        let gray = mul_vec(wb_correction(&Calibration::single(Q3_D65), Q3_NEUTRAL, warm).unwrap(), [1., 1., 1.]);
        assert!(gray[0] > gray[2], "warmer should push red over blue: {gray:?}");
        let green = Cct::new(shot.kelvin(), shot.duv() + 0.01).unwrap();
        let gray = mul_vec(wb_correction(&Calibration::single(Q3_D65), Q3_NEUTRAL, green).unwrap(), [1., 1., 1.]);
        // Claiming a greener illuminant removes green from the image: magenta wins.
        assert!(gray[1] < gray[0] && gray[1] < gray[2], "{gray:?}");
    }

    /// The same camera's second matrix, for illuminant A.
    const Q3_A: Matrix = [[0.9777, -0.357, 0.0704], [-0.4939, 1.3891, 0.4112], [-0.0747, 0.1591, 0.7624]];

    fn q3() -> Calibration {
        Calibration {
            daylight: Illuminated { kelvin: 6504.0, matrix: Q3_D65 },
            warm: Some(Illuminated { kelvin: 2856.0, matrix: Q3_A }),
        }
    }

    #[test]
    fn the_matrix_follows_the_illuminant_between_the_two_calibrations() {
        let cal = q3();
        assert_eq!(cal.at(6504.0), Q3_D65);
        assert_eq!(cal.at(2856.0), Q3_A);
        // Held outside the range.
        assert_eq!((cal.at(12000.0), cal.at(2000.0)), (Q3_D65, Q3_A));
        // Halfway in reciprocal temperature is the mean of the two.
        let middle = cal.at(2.0 / (1.0 / 6504.0 + 1.0 / 2856.0));
        assert!((middle[0][0] - (Q3_D65[0][0] + Q3_A[0][0]) / 2.0).abs() < 1e-12);
        // One matrix is that matrix at any temperature.
        assert_eq!(Calibration::single(Q3_D65).at(3000.0), Q3_D65);
    }

    #[test]
    fn the_as_shot_matrix_agrees_with_the_temperature_it_implies() {
        let cal = q3();
        let matrix = cal.for_neutral(Q3_NEUTRAL);
        let white = as_shot_cct(matrix, Q3_NEUTRAL).unwrap();
        let again = cal.at(white.kelvin());
        assert!((matrix[1][1] - again[1][1]).abs() < 1e-8);
        // This daylight-ish shot leans mostly on the daylight matrix, with some of the warm one.
        assert!(matrix != Q3_D65 && (matrix[0][0] - Q3_D65[0][0]).abs() < (matrix[0][0] - Q3_A[0][0]).abs());
        // Rebalancing to the as-shot temperature still changes nothing.
        let identity = wb_correction(&cal, Q3_NEUTRAL, white).unwrap();
        for i in 0..3 {
            close(identity[i], std::array::from_fn(|j| f64::from(u8::from(i == j))), 1e-6);
        }
    }

    #[test]
    fn inverse_round_trips() {
        let id = mul(Q3_D65, invert(Q3_D65).unwrap());
        for i in 0..3 {
            close(id[i], std::array::from_fn(|j| f64::from(u8::from(i == j))), 1e-9);
        }
    }
}
