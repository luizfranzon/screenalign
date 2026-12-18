//! Quando o ScreenAlign corrige o cursor, e por que não quando não corrige.

use crate::crossing::{Monitor, Setup};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Active,
    Paused,
    Fullscreen,
    Calibrating,
    NotCalibrated,
    OtherMonitors,
}

impl Status {
    pub fn of(
        enabled: bool,
        calibrating: bool,
        fullscreen: bool,
        saved: Option<&Setup>,
        monitors: &[Monitor],
    ) -> Self {
        match saved {
            _ if calibrating => Status::Calibrating,
            None => Status::NotCalibrated,
            Some(s) if monitors != [s.left, s.right] => Status::OtherMonitors,
            _ if !enabled => Status::Paused,
            _ if fullscreen => Status::Fullscreen,
            _ => Status::Active,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Status::Active => "Ativo",
            Status::Paused => "Pausado",
            Status::Fullscreen => "Pausado: app em tela cheia",
            Status::Calibrating => "Calibrando",
            Status::NotCalibrated => "Inativo: falta calibrar",
            Status::OtherMonitors => "Inativo: monitores diferentes dos calibrados",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crossing::Calibration;

    const L: Monitor = Monitor { left: -3440, top: -148, right: 0, bottom: 1292 };
    const R: Monitor = Monitor { left: 0, top: 0, right: 1920, bottom: 1080 };
    const S: Setup = Setup { left: L, right: R, calibration: Calibration { scale: 1.0, offset: 0.0 } };

    #[test]
    fn active_only_with_everything_in_place() {
        assert_eq!(Status::of(true, false, false, Some(&S), &[L, R]), Status::Active);
        assert_eq!(Status::of(false, false, false, Some(&S), &[L, R]), Status::Paused);
        assert_eq!(Status::of(true, false, true, Some(&S), &[L, R]), Status::Fullscreen);
        assert_eq!(Status::of(true, true, false, Some(&S), &[L, R]), Status::Calibrating);
        assert_eq!(Status::of(true, false, false, None, &[L, R]), Status::NotCalibrated);
    }

    #[test]
    fn inactive_when_a_monitor_is_unplugged_or_changes_resolution() {
        assert_eq!(Status::of(true, false, false, Some(&S), &[R]), Status::OtherMonitors);
        let smaller = Monitor { right: 1280, bottom: 720, ..R };
        assert_eq!(Status::of(true, false, false, Some(&S), &[L, smaller]), Status::OtherMonitors);
    }
}
