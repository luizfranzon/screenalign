//! Decide para onde o cursor vai numa travessia. Sem chamadas ao Windows.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Monitor {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// `y_direita = scale * y_esquerda + offset`, com cada `y` medido a partir
/// do topo do próprio monitor. Dois pares de linhas de referência definem os dois números.
#[derive(Clone, Copy, Debug)]
pub struct Calibration {
    pub scale: f64,
    pub offset: f64,
}

impl Calibration {
    /// Cada array tem as alturas das duas linhas de referência naquele monitor,
    /// na mesma ordem. `None` se as linhas não definem uma calibração plausível.
    pub fn from_lines(left: [i32; 2], right: [i32; 2]) -> Option<Self> {
        let (dl, dr) = (left[1] - left[0], right[1] - right[0]);
        if dl.abs() < 50 || dr.abs() < 50 {
            return None;
        }
        let scale = dr as f64 / dl as f64;
        if !(0.2..=5.0).contains(&scale) {
            return None;
        }
        Some(Calibration { scale, offset: right[0] as f64 - scale * left[0] as f64 })
    }

    /// `raise_cm`: quanto o topo do monitor esquerdo está acima do topo do direito.
    #[cfg(test)]
    pub fn from_physical(left_px_per_cm: f64, right_px_per_cm: f64, raise_cm: f64) -> Self {
        Calibration {
            scale: right_px_per_cm / left_px_per_cm,
            offset: -raise_cm * right_px_per_cm,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Setup {
    pub left: Monitor,
    pub right: Monitor,
    pub calibration: Calibration,
}

impl Setup {
    /// `from` é onde o cursor está, `to` é para onde o movimento o levaria (sem clamp).
    /// Retorna o destino corrigido, ou `None` se o movimento não é uma travessia.
    pub fn cross(&self, from: (i32, i32), to: (i32, i32)) -> Option<(i32, i32)> {
        let (l, r) = (&self.left, &self.right);
        let Calibration { scale, offset } = self.calibration;

        let (src, dst, border) = if l.contains(from.0, from.1) && to.0 >= l.right {
            (l, r, l.right)
        } else if r.contains(from.0, from.1) && to.0 < r.left {
            (r, l, r.left)
        } else {
            return None;
        };
        let to_right = src == l;
        let ratio = if to_right { scale } else { 1.0 / scale };

        // Onde a reta do movimento corta a borda.
        let t = (border - from.0) as f64 / (to.0 - from.0) as f64;
        let exit = (from.1 as f64 + t * (to.1 - from.1) as f64)
            .clamp(src.top as f64, (src.bottom - 1) as f64);
        let local = exit - src.top as f64;
        let entry = dst.top as f64
            + if to_right { scale * local + offset } else { (local - offset) / scale };
        let entry = entry.round().clamp(dst.top as f64, (dst.bottom - 1) as f64);

        // O resto do movimento acontece no destino, na mesma escala nos dois eixos.
        let edge = if to_right { dst.left } else { dst.right };
        let x = edge + ((to.0 - border) as f64 * ratio).round() as i32;
        let y = (entry + (to.1 as f64 - exit) * ratio).round() as i32;
        Some((x.clamp(dst.left, dst.right - 1), y.clamp(dst.top, dst.bottom - 1)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> Setup {
        Setup {
            left: Monitor { left: -3440, top: -148, right: 0, bottom: 1292 },
            right: Monitor { left: 0, top: 0, right: 1920, bottom: 1080 },
            // 40 px/cm à esquerda, 36 à direita, esquerdo 2 cm mais alto.
            calibration: Calibration::from_physical(40.0, 36.0, 2.0),
        }
    }

    #[test]
    fn two_line_pairs_define_scale_and_offset() {
        let c = Calibration::from_lines([400, 1000], [288, 828]).unwrap();
        assert!((c.scale - 0.9).abs() < 1e-9 && (c.offset + 72.0).abs() < 1e-9);
    }

    #[test]
    fn line_order_does_not_matter_if_consistent() {
        let c = Calibration::from_lines([1000, 400], [828, 288]).unwrap();
        assert!((c.scale - 0.9).abs() < 1e-9);
    }

    #[test]
    fn crossed_or_collapsed_lines_are_rejected() {
        assert!(Calibration::from_lines([400, 1000], [828, 288]).is_none());
        assert!(Calibration::from_lines([400, 420], [288, 828]).is_none());
        assert!(Calibration::from_lines([400, 1000], [288, 300]).is_none());
    }

    #[test]
    fn left_to_right_keeps_physical_height() {
        // 400 px abaixo do topo esquerdo = 10 cm = 8 cm abaixo do topo direito = 288 px.
        assert_eq!(setup().cross((-1, 252), (5, 252)), Some((5, 288)));
    }

    #[test]
    fn right_to_left_is_the_inverse() {
        assert_eq!(setup().cross((0, 288), (-6, 288)), Some((-7, 252)));
    }

    #[test]
    fn unpaired_top_slides_to_nearest_point() {
        assert_eq!(setup().cross((-1, -140), (5, -140)), Some((5, 0)));
    }

    #[test]
    fn unpaired_bottom_slides_to_nearest_point() {
        assert_eq!(setup().cross((-1, 1290), (5, 1290)), Some((5, 1079)));
    }

    #[test]
    fn crosses_even_where_windows_layout_has_no_neighbour() {
        // y = 1200 não tem monitor à direita no arranjo do Windows.
        assert!(setup().cross((-1, 1200), (5, 1200)).is_some());
    }

    #[test]
    fn diagonal_overshoot_stays_inside_destination() {
        assert_eq!(setup().cross((-1, 100), (300, -900)).unwrap().1, 0);
    }

    #[test]
    fn diagonal_keeps_its_angle_left_to_right() {
        // Entra no direito na altura mapeada de y = 501 e deve seguir a 45°.
        let (x, y) = setup().cross((-1, 500), (119, 620)).unwrap();
        assert!((x - (y - 512)).abs() <= 1, "saiu em ({x}, {y})");
    }

    #[test]
    fn diagonal_keeps_its_angle_right_to_left() {
        let (x, y) = setup().cross((0, 400), (-120, 520)).unwrap();
        let entry = -148 + ((400.0_f64 + 72.0) / 0.9).round() as i32;
        assert!((-x - (y - entry)).abs() <= 1, "saiu em ({x}, {y})");
    }

    #[test]
    fn movement_inside_one_monitor_is_untouched() {
        assert_eq!(setup().cross((-100, 500), (-50, 520)), None);
        assert_eq!(setup().cross((100, 500), (50, 520)), None);
    }

    #[test]
    fn outer_edges_are_untouched() {
        assert_eq!(setup().cross((-3440, 500), (-3450, 500)), None);
        assert_eq!(setup().cross((1919, 500), (1930, 500)), None);
    }
}
