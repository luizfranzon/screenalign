//! A calibração salva, junto com o arranjo de monitores para o qual ela vale.

use crate::crossing::{Calibration, Monitor, Setup};
use std::{fs, io, path::PathBuf};

pub fn path() -> PathBuf {
    let dir = match std::env::var_os("SCREENALIGN_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("ScreenAlign"),
    };
    dir.join("calibracao.txt")
}

pub fn load() -> Option<Setup> {
    parse(&fs::read_to_string(path()).ok()?)
}

pub fn save(setup: &Setup) -> io::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // Grava ao lado e renomeia, pra uma queda no meio não deixar o arquivo pela metade.
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serialize(setup))?;
    fs::rename(&tmp, &path)
}

fn serialize(s: &Setup) -> String {
    let m = |m: &Monitor| format!("{},{},{},{}", m.left, m.top, m.right, m.bottom);
    format!(
        "left={}\nright={}\nscale={}\noffset={}\n",
        m(&s.left),
        m(&s.right),
        s.calibration.scale,
        s.calibration.offset
    )
}

fn parse(text: &str) -> Option<Setup> {
    let get = |key: &str| {
        text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(str::trim)
    };
    let monitor = |key: &str| {
        let v: Vec<i32> = get(key)?.split(',').map(|n| n.parse().ok()).collect::<Option<_>>()?;
        match v[..] {
            [left, top, right, bottom] if left < right && top < bottom => {
                Some(Monitor { left, top, right, bottom })
            }
            _ => None,
        }
    };
    let scale: f64 = get("scale")?.parse().ok()?;
    let offset: f64 = get("offset")?.parse().ok()?;
    if !(0.2..=5.0).contains(&scale) || !offset.is_finite() {
        return None;
    }
    Some(Setup {
        left: monitor("left")?,
        right: monitor("right")?,
        calibration: Calibration { scale, offset },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "left=-3440,-148,0,1292\nright=0,0,1920,1080\nscale=0.84\noffset=-148.5\n";

    #[test]
    fn round_trip() {
        assert_eq!(serialize(&parse(TEXT).unwrap()), TEXT);
    }

    #[test]
    fn rejects_damaged_files() {
        assert!(parse("").is_none());
        assert!(parse(&TEXT.replace("0.84", "0")).is_none());
        assert!(parse(&TEXT.replace("0.84", "NaN")).is_none());
        assert!(parse(&TEXT.replace("-148.5", "inf")).is_none());
        assert!(parse(&TEXT.replace("0,0,1920,1080", "0,0,1920")).is_none());
    }
}
