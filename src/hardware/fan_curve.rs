#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CurvePoint {
    pub temp: i32,
    pub speed: i32,
}

impl CurvePoint {
    pub const fn new(temp: i32, speed: i32) -> Self {
        Self { temp, speed }
    }
}

pub fn default_curve() -> Vec<CurvePoint> {
    vec![
        CurvePoint::new(30, 10),
        CurvePoint::new(45, 15),
        CurvePoint::new(55, 30),
        CurvePoint::new(65, 50),
        CurvePoint::new(72, 65),
        CurvePoint::new(80, 80),
        CurvePoint::new(88, 92),
        CurvePoint::new(100, 100),
    ]
}

pub fn normalize(points: Option<&[CurvePoint]>) -> Vec<CurvePoint> {
    let Some(pts) = points else {
        return default_curve();
    };
    if pts.len() < 2 {
        return default_curve();
    }

    let mut out: Vec<CurvePoint> = pts
        .iter()
        .map(|p| CurvePoint::new(p.temp.clamp(30, 100), p.speed.clamp(0, 100)))
        .collect();
    out.sort_by_key(|p| p.temp);
    out[0].temp = 30;
    if let Some(last) = out.last_mut() {
        last.temp = 100;
    }
    out
}

pub fn interpolate(curve: &[CurvePoint], temp: i32) -> i32 {
    if curve.is_empty() {
        return 50;
    }
    if temp <= curve[0].temp {
        return curve[0].speed;
    }
    let last = curve[curve.len() - 1];
    if temp >= last.temp {
        return last.speed;
    }

    for pair in curve.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if temp >= a.temp && temp <= b.temp {
            let span = (b.temp - a.temp) as f32;
            if span == 0.0 {
                return a.speed;
            }
            let t = (temp - a.temp) as f32 / span;
            return (a.speed as f32 + t * (b.speed - a.speed) as f32).round() as i32;
        }
    }
    last.speed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_pins_endpoints() {
        let messy = [
            CurvePoint::new(500, 500),
            CurvePoint::new(10, -20),
            CurvePoint::new(60, 60),
            CurvePoint::new(60, 61),
        ];
        let n = normalize(Some(&messy));
        assert_eq!(n.len(), messy.len());
        assert_eq!(n[0].temp, 30);
        assert_eq!(n.last().unwrap().temp, 100);
        for w in n.windows(2) {
            assert!(w[0].temp <= w[1].temp);
        }
        assert!(normalize(None).len() >= 2);
        assert!(normalize(Some(&[CurvePoint::new(50, 50)])).len() >= 2);
    }

    #[test]
    fn interpolates_linearly() {
        let curve = [CurvePoint::new(30, 10), CurvePoint::new(70, 90)];
        assert_eq!(interpolate(&curve, 20), 10);
        assert_eq!(interpolate(&curve, 50), 50);
        assert_eq!(interpolate(&curve, 90), 90);
    }
}
