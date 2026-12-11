//! RAW decode behind a plain struct. The decoder (`rawler`, LGPL-2.1) stays in this file only, so
//! it can be replaced without touching the pipeline.
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use rawler::decoders::RawDecodeParams;
use rawler::imgop::xyz::Illuminant;
use rawler::rawimage::RawImageData;
use rawler::rawsource::RawSource;

use super::geometry::Orientation;
use super::color::{Calibration, Illuminated, Matrix};
use super::lens::{self, LensCorrection};
use super::noise::{self, NoiseModel};

/// A decoded sensor frame: the mosaic as stored, plus what the file says about rendering it.
#[derive(Clone, Debug)]
pub struct RawFrame {
    pub label: String,
    /// Full sensor size, samples as stored.
    pub width: u32,
    pub height: u32,
    pub samples: Vec<u16>,
    /// The active area (x, y, width, height) in sensor pixels: what opcode lists are relative to.
    pub active: [u32; 4],
    /// Recommended crop (x, y, width, height) in sensor pixels.
    pub crop: [u32; 4],
    /// Color index (0 red, 1 green, 2 blue) of the sensor sites (0,0), (1,0), (0,1), (1,1).
    pub cfa: [u32; 4],
    /// Black level per site, in the same order.
    pub black: [f32; 4],
    pub white: f32,
    /// XYZ to camera RGB, row-major, under daylight and, when the file has it, a warm light.
    pub calibration: Calibration,
    /// As-shot neutral: the camera RGB of the scene's white, scaled so green is 1.
    pub neutral: [f64; 3],
    /// The lens correction the file asks for, and any opcodes that are not applied.
    pub lens: LensCorrection,
    /// The noise measured in this frame.
    pub noise: NoiseModel,
    /// Which way up the file says the picture is.
    pub orientation: Orientation,
}

pub fn decode(path: &Path) -> Result<RawFrame> {
    let source = RawSource::new(path).with_context(|| format!("open {}", path.display()))?;
    let decoder = rawler::get_decoder(&source).context("not a supported raw file")?;
    let image = decoder.raw_image(&source, &RawDecodeParams::default(), false).context("decode raw data")?;
    ensure!(image.cpp == 1, "expected a single-channel mosaic, found {} channels per pixel", image.cpp);
    let RawImageData::Integer(samples) = image.data else {
        bail!("floating-point raw data is not supported yet");
    };
    ensure!(image.camera.cfa.width == 2 && image.camera.cfa.height == 2, "only 2x2 Bayer patterns are supported");
    let site = |row: usize, col: usize| image.camera.cfa.color_at(row, col) as u32;
    let cfa = [site(0, 0), site(0, 1), site(1, 0), site(1, 1)];
    ensure!(cfa.iter().all(|&c| c < 3), "unexpected color filter pattern");

    let levels = &image.blacklevel.levels;
    let level = |index: usize| -> f32 {
        let value = levels.get(index % levels.len().max(1)).copied().unwrap_or_default();
        value.n as f32 / value.d.max(1) as f32
    };
    let (bw, bh) = (image.blacklevel.width.max(1), image.blacklevel.height.max(1));
    let black = std::array::from_fn(|i| level((i / 2 % bh) * bw + (i % 2) % bw));
    let white = image.whitelevel.0.first().copied().context("no white level")? as f32;

    let wb = image.wb_coeffs;
    ensure!(wb[0].is_finite() && wb[1].is_finite() && wb[2].is_finite(), "no as-shot white balance in the file");
    ensure!(wb[0] > 0. && wb[1] > 0. && wb[2] > 0., "invalid as-shot white balance");
    let neutral = [wb[1] / wb[0], 1.0, wb[1] / wb[2]].map(f64::from);

    let matrix_of = |illuminant: Illuminant| -> Result<Option<Matrix>> {
        let Some(values) = image.color_matrix.get(&illuminant) else {
            return Ok(None);
        };
        ensure!(values.len() >= 9, "color matrix has {} values", values.len());
        Ok(Some(std::array::from_fn(|r| std::array::from_fn(|c| f64::from(values[r * 3 + c])))))
    };
    let calibration = match (matrix_of(Illuminant::D65)?, matrix_of(Illuminant::A)?) {
        (Some(daylight), warm) => Calibration {
            daylight: Illuminated { kelvin: 6504.0, matrix: daylight },
            warm: warm.map(|matrix| Illuminated { kelvin: 2856.0, matrix }),
        },
        // No D65 matrix: use whichever the file has, on its own.
        (None, _) => {
            let values = image.color_matrix.values().next().context("no color matrix in the file")?;
            ensure!(values.len() >= 9, "color matrix has {} values", values.len());
            Calibration::single(std::array::from_fn(|r| std::array::from_fn(|c| f64::from(values[r * 3 + c]))))
        }
    };
    let (width, height) = (image.width as u32, image.height as u32);
    ensure!(samples.len() == (width * height) as usize, "sample count does not match the image size");
    let crop = match image.crop_area.or(image.active_area) {
        Some(rect) => [rect.p.x as u32, rect.p.y as u32, rect.d.w as u32, rect.d.h as u32],
        None => [0, 0, width, height],
    };
    ensure!(
        crop[0] + crop[2] <= width && crop[1] + crop[3] <= height && crop[2] > 0 && crop[3] > 0,
        "crop {crop:?} lies outside the {width}x{height} sensor"
    );
    let active = image
        .active_area
        .map_or([0, 0, width, height], |rect| [rect.p.x as u32, rect.p.y as u32, rect.d.w as u32, rect.d.h as u32]);
    ensure!(
        active[0] + active[2] <= width && active[1] + active[3] <= height,
        "active area {active:?} lies outside the {width}x{height} sensor"
    );
    // A malformed or unsupported opcode list costs the correction, not the photo.
    let lens = read_opcode_lists(path)
        .and_then(|lists| lens::parse([lists[0].as_deref(), lists[1].as_deref(), lists[2].as_deref()]));
    let lens = lens.unwrap_or_else(|error| {
        log::warn!("ignoring the lens correction in {}: {error:#}", path.display());
        LensCorrection::default()
    });
    // Only the DNG decoder reports this; other formats come through as stored.
    let orientation = Orientation::from_exif(image.orientation.to_u16());
    let green = (0..4).find(|&i| cfa[i] == 1).context("no green site in the color filter")?;
    let noise = noise::estimate(&samples, width as usize, height as usize, (green % 2, green / 2), black[green], white);
    Ok(RawFrame {
        label: format!("{} {}", image.clean_make, image.clean_model),
        width,
        height,
        samples,
        active,
        crop,
        cfa,
        black,
        white,
        calibration,
        neutral,
        lens,
        noise,
        orientation,
    })
}

/// The raw bytes of DNG opcode lists 1, 2 and 3, read from the file's TIFF structure alone: this
/// walks the directories (under a millisecond), not the image data.
fn read_opcode_lists(path: &Path) -> Result<[Option<Vec<u8>>; 3]> {
    use rawler::formats::tiff::{GenericTiffReader, Value, reader::TiffReader};
    use rawler::tags::{DngTag, TiffCommonTag};
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let reader = GenericTiffReader::new(&mut file, 0, 0, None, &[TiffCommonTag::SubIFDs as u16])?;
    let read = |tag: DngTag| {
        reader.find_ifds_with_tag(tag).into_iter().find_map(|ifd| match &ifd.get_entry(tag)?.value {
            Value::Undefined(bytes) | Value::Byte(bytes) => Some(bytes.clone()),
            _ => None,
        })
    };
    Ok([read(DngTag::OpcodeList1), read(DngTag::OpcodeList2), read(DngTag::OpcodeList3)])
}
