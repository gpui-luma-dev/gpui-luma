//! The command line: `photolab [file.dng]` opens the window; `photolab --render out.png file.dng` renders
//! one frame through the engine without a window and writes a PNG.
use crate::engine::adjust::Profile;
use std::ffi::OsString;
use std::path::PathBuf;

use anyhow::{Result, bail, ensure};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Zoom {
    Fit,
    /// Output pixels per image pixel.
    Scale(f32),
}

/// What to draw and how. Every adjustment is optional: unset ones keep the file as shot.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderOptions {
    pub file: PathBuf,
    pub output: PathBuf,
    pub size: [u32; 2],
    pub zoom: Zoom,
    /// Image pixel at the center of the output; the image center when unset.
    pub center: Option<[f32; 2]>,
    pub lens_correction: bool,
    pub bilinear: bool,
    pub exposure: Option<f32>,
    pub contrast: Option<f32>,
    pub saturation: Option<f32>,
    pub vibrance: Option<f32>,
    pub highlights: Option<f32>,
    pub shadows: Option<f32>,
    pub whites: Option<f32>,
    pub blacks: Option<f32>,
    pub texture: Option<f32>,
    pub clarity: Option<f32>,
    pub dehaze: Option<f32>,
    pub vignette: Option<f32>,
    pub temperature: Option<f32>,
    /// Color grading: hue (degrees), saturation (0..1) and luminance (-1..1) per range.
    pub grade_shadows: Option<[f32; 3]>,
    pub grade_midtones: Option<[f32; 3]>,
    pub grade_highlights: Option<[f32; 3]>,
    pub grade_global: Option<[f32; 3]>,
    pub grade_blending: Option<f32>,
    pub grade_balance: Option<f32>,
    pub profile: Profile,
    /// Quarter turns clockwise, on top of the file's own orientation, then mirroring.
    pub rotate: u8,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub straighten: Option<f32>,
    /// x, y, width, height as fractions of the turned image.
    pub crop: Option<[f32; 4]>,
    /// Noise reduction, 0..1.
    pub noise_luminance: Option<f32>,
    pub noise_color: Option<f32>,
    pub tint: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Window(Option<PathBuf>),
    /// The Darkroom studio window, an alternative layout for the same engine.
    Darkroom(Option<PathBuf>),
    Render(Box<RenderOptions>),
}

pub const USAGE: &str = "usage: photolab [--darkroom] [file.dng]\n       photolab --render out.png file.dng [--size WxH] [--zoom fit|N] [--center X,Y] [--no-lens]\n                [--bilinear] [--exposure EV] [--contrast C] [--saturation S] [--vibrance V] [--temperature K] [--tint T]\n                [--highlights H] [--shadows S] [--whites W] [--blacks B] [--texture T] [--clarity C] [--dehaze D]\n                [--vignette V] [--grade-shadows H,S,L] [--grade-midtones H,S,L] [--grade-highlights H,S,L]\n                [--grade-global H,S,L] [--grade-blending B] [--grade-balance B]\n                [--noise-luminance N] [--noise-color N]\n                [--profile standard|high-contrast]\n                [--rotate 90|180|270] [--flip horizontal|vertical] [--straighten DEG] [--crop X,Y,W,H]";

fn number(flag: &str, value: Option<OsString>) -> Result<f32> {
    let text = value.and_then(|v| v.into_string().ok());
    let Some(text) = text else {
        bail!("{flag} needs a number")
    };
    let parsed: f32 = text.parse().map_err(|_| anyhow::anyhow!("{flag}: {text:?} is not a number"))?;
    ensure!(parsed.is_finite(), "{flag}: {text:?} is not finite");
    Ok(parsed)
}

fn pair(flag: &str, value: Option<OsString>, separator: char) -> Result<[f32; 2]> {
    let text = value.and_then(|v| v.into_string().ok()).unwrap_or_default();
    let Some((a, b)) = text.split_once(separator) else {
        bail!("{flag} needs two numbers like 1400{separator}900")
    };
    let parse = |t: &str| -> Result<f32> { t.parse().map_err(|_| anyhow::anyhow!("{flag}: {t:?} is not a number")) };
    Ok([parse(a)?, parse(b)?])
}

/// Three comma-separated numbers: hue, saturation, luminance.
fn triple(flag: &str, value: Option<OsString>) -> Result<[f32; 3]> {
    let text = value.and_then(|v| v.into_string().ok()).unwrap_or_default();
    let parts: Vec<f32> = text.split(',').filter_map(|t| t.parse().ok()).filter(|v: &f32| v.is_finite()).collect();
    match parts[..] {
        [hue, saturation, luminance] if text.split(',').count() == 3 => Ok([hue, saturation, luminance]),
        _ => bail!("{flag} needs hue,saturation,luminance like 40,0.3,0"),
    }
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Command> {
    let mut args = args.into_iter();
    let mut file = None;
    let mut output = None;
    let mut darkroom = false;
    let mut options = RenderOptions {
        file: PathBuf::new(),
        output: PathBuf::new(),
        size: [1400, 900],
        zoom: Zoom::Fit,
        center: None,
        lens_correction: true,
        bilinear: false,
        exposure: None,
        contrast: None,
        saturation: None,
        vibrance: None,
        highlights: None,
        shadows: None,
        whites: None,
        blacks: None,
        texture: None,
        clarity: None,
        dehaze: None,
        vignette: None,
        temperature: None,
        grade_shadows: None,
        grade_midtones: None,
        grade_highlights: None,
        grade_global: None,
        grade_blending: None,
        grade_balance: None,
        profile: Profile::Standard,
        rotate: 0,
        flip_horizontal: false,
        flip_vertical: false,
        straighten: None,
        crop: None,
        noise_luminance: None,
        noise_color: None,
        tint: None,
    };
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--render") => {
                output =
                    Some(PathBuf::from(args.next().ok_or_else(|| anyhow::anyhow!("--render needs an output path"))?))
            }
            Some("--darkroom") => darkroom = true,
            Some("--size") => {
                let [w, h] = pair("--size", args.next(), 'x')?;
                ensure!(
                    w >= 1.0 && h >= 1.0 && w.fract() == 0.0 && h.fract() == 0.0,
                    "--size needs whole numbers of at least 1"
                );
                options.size = [w as u32, h as u32];
            }
            Some("--zoom") => {
                options.zoom = match args.next().and_then(|v| v.into_string().ok()).as_deref() {
                    Some("fit") => Zoom::Fit,
                    other => {
                        let scale: f32 = other
                            .and_then(|t| t.parse().ok())
                            .ok_or_else(|| anyhow::anyhow!("--zoom needs fit or a number"))?;
                        ensure!(scale.is_finite() && scale > 0.0, "--zoom must be positive");
                        Zoom::Scale(scale)
                    }
                }
            }
            Some("--center") => options.center = Some(pair("--center", args.next(), ',')?),
            Some("--no-lens") => options.lens_correction = false,
            Some("--bilinear") => options.bilinear = true,
            Some("--exposure") => options.exposure = Some(number("--exposure", args.next())?),
            Some("--contrast") => options.contrast = Some(number("--contrast", args.next())?),
            Some("--saturation") => options.saturation = Some(number("--saturation", args.next())?),
            Some("--vibrance") => options.vibrance = Some(number("--vibrance", args.next())?),
            Some("--highlights") => options.highlights = Some(number("--highlights", args.next())?),
            Some("--shadows") => options.shadows = Some(number("--shadows", args.next())?),
            Some("--whites") => options.whites = Some(number("--whites", args.next())?),
            Some("--blacks") => options.blacks = Some(number("--blacks", args.next())?),
            Some("--texture") => options.texture = Some(number("--texture", args.next())?),
            Some("--clarity") => options.clarity = Some(number("--clarity", args.next())?),
            Some("--dehaze") => options.dehaze = Some(number("--dehaze", args.next())?),
            Some("--vignette") => options.vignette = Some(number("--vignette", args.next())?),
            Some("--temperature") => options.temperature = Some(number("--temperature", args.next())?),
            Some("--grade-shadows") => options.grade_shadows = Some(triple("--grade-shadows", args.next())?),
            Some("--grade-midtones") => options.grade_midtones = Some(triple("--grade-midtones", args.next())?),
            Some("--grade-highlights") => {
                options.grade_highlights = Some(triple("--grade-highlights", args.next())?);
            }
            Some("--grade-global") => options.grade_global = Some(triple("--grade-global", args.next())?),
            Some("--grade-blending") => options.grade_blending = Some(number("--grade-blending", args.next())?),
            Some("--noise-luminance") => options.noise_luminance = Some(number("--noise-luminance", args.next())?),
            Some("--noise-color") => options.noise_color = Some(number("--noise-color", args.next())?),
            Some("--rotate") => {
                let degrees = number("--rotate", args.next())?;
                ensure!(degrees % 90.0 == 0.0, "--rotate needs a multiple of 90; use --straighten for other angles");
                options.rotate = (degrees / 90.0).rem_euclid(4.0) as u8;
            }
            Some("--flip") => match args.next().as_deref().and_then(|value| value.to_str()) {
                Some("horizontal") => options.flip_horizontal = true,
                Some("vertical") => options.flip_vertical = true,
                _ => bail!("--flip needs horizontal or vertical"),
            },
            Some("--straighten") => options.straighten = Some(number("--straighten", args.next())?),
            Some("--crop") => {
                let text = args.next().and_then(|v| v.into_string().ok()).unwrap_or_default();
                let parts: Vec<f32> = text.split(',').filter_map(|t| t.parse().ok()).collect();
                let valid = |&[x, y, w, h]: &[f32; 4]| {
                    x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= 1.0 && y + h <= 1.0
                };
                let crop = <[f32; 4]>::try_from(parts).ok().filter(valid);
                ensure!(crop.is_some(), "--crop needs x,y,width,height as fractions, like 0.1,0.1,0.8,0.8");
                options.crop = crop;
            }
            Some("--profile") => {
                options.profile = match args.next().as_deref().and_then(|value| value.to_str()) {
                    Some("standard") => Profile::Standard,
                    Some("high-contrast") => Profile::HighContrast,
                    _ => bail!("--profile needs standard or high-contrast"),
                };
            }
            Some("--grade-balance") => options.grade_balance = Some(number("--grade-balance", args.next())?),
            Some("--tint") => options.tint = Some(number("--tint", args.next())?),
            Some(flag) if flag.starts_with("--") => bail!("unknown option {flag}\n{USAGE}"),
            _ => {
                ensure!(file.is_none(), "more than one file given\n{USAGE}");
                file = Some(PathBuf::from(arg));
            }
        }
    }
    match (output, file) {
        (Some(_), _) if darkroom => bail!("--darkroom opens a window; it does not combine with --render\n{USAGE}"),
        (None, file) if darkroom => Ok(Command::Darkroom(file)),
        (None, file) => Ok(Command::Window(file)),
        (Some(output), Some(file)) => Ok(Command::Render(Box::new(RenderOptions { file, output, ..options }))),
        (Some(_), None) => bail!("--render needs a file to render\n{USAGE}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_all(args: &[&str]) -> Result<Command> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_or_a_file_opens_the_window() {
        assert_eq!(parse_all(&[]).unwrap(), Command::Window(None));
        assert_eq!(parse_all(&["a.dng"]).unwrap(), Command::Window(Some("a.dng".into())));
        assert_eq!(parse_all(&["--darkroom", "a.dng"]).unwrap(), Command::Darkroom(Some("a.dng".into())));
        assert_eq!(parse_all(&["--darkroom"]).unwrap(), Command::Darkroom(None));
        assert!(parse_all(&["--darkroom", "--render", "out.png", "a.dng"]).is_err());
    }

    #[test]
    fn render_reads_every_option() {
        let Command::Render(options) = parse_all(&[
            "--render",
            "out.png",
            "a.dng",
            "--size",
            "800x600",
            "--zoom",
            "0.5",
            "--center",
            "100,200",
            "--no-lens",
            "--bilinear",
            "--exposure",
            "1.5",
            "--contrast",
            "-0.2",
            "--saturation",
            "0.3",
            "--temperature",
            "5000",
            "--tint",
            "10",
            "--highlights",
            "-0.5",
            "--shadows",
            "0.4",
            "--whites",
            "0.1",
            "--blacks",
            "-0.1",
            "--texture",
            "0.2",
            "--clarity",
            "0.6",
            "--dehaze",
            "0.7",
            "--vignette",
            "-0.5",
            "--vibrance",
            "0.25",
            "--grade-shadows",
            "220,0.5,-0.1",
            "--grade-balance",
            "0.2",
            "--grade-global",
            "30,0.1,0",
        ])
        .unwrap() else {
            panic!("expected a render")
        };
        assert_eq!(options.file, PathBuf::from("a.dng"));
        assert_eq!(options.output, PathBuf::from("out.png"));
        assert_eq!(options.size, [800, 600]);
        assert_eq!(options.zoom, Zoom::Scale(0.5));
        assert_eq!(options.center, Some([100.0, 200.0]));
        assert_eq!(options.dehaze, Some(0.7));
        assert_eq!(options.vignette, Some(-0.5));
        assert_eq!(options.vibrance, Some(0.25));
        assert_eq!(options.grade_shadows, Some([220.0, 0.5, -0.1]));
        assert_eq!(options.grade_global, Some([30.0, 0.1, 0.0]));
        assert_eq!((options.grade_balance, options.grade_midtones), (Some(0.2), None));
        assert!(!options.lens_correction && options.bilinear);
        assert_eq!(
            [options.exposure, options.contrast, options.saturation, options.temperature, options.tint],
            [Some(1.5), Some(-0.2), Some(0.3), Some(5000.0), Some(10.0)]
        );
        assert_eq!(
            [
                options.highlights,
                options.shadows,
                options.whites,
                options.blacks,
                options.texture,
                options.clarity
            ],
            [Some(-0.5), Some(0.4), Some(0.1), Some(-0.1), Some(0.2), Some(0.6)]
        );
        let Command::Render(defaults) = parse_all(&["--render", "o.png", "a.dng"]).unwrap() else {
            panic!()
        };
        assert_eq!((defaults.size, defaults.zoom, defaults.lens_correction), ([1400, 900], Zoom::Fit, true));
    }

    #[test]
    fn bad_arguments_are_refused_with_a_reason() {
        for args in [
            &["--render"][..],
            &["--render", "o.png"],
            &["--render", "o.png", "a.dng", "--size", "800"],
            &["--render", "o.png", "a.dng", "--size", "0x10"],
            &["--render", "o.png", "a.dng", "--zoom", "-1"],
            &["--render", "o.png", "a.dng", "--zoom", "wide"],
            &["--render", "o.png", "a.dng", "--exposure", "much"],
            &["--render", "o.png", "a.dng", "--exposure", "inf"],
            &["--render", "o.png", "a.dng", "--sideways"],
            &["--render", "o.png", "a.dng", "--grade-shadows", "40,0.3"],
            &["--render", "o.png", "a.dng", "--grade-shadows", "40,x,0"],
            &["a.dng", "b.dng"],
        ] {
            assert!(parse_all(args).is_err(), "{args:?} should be refused");
        }
    }
}
