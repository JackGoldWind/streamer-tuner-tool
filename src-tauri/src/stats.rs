use serde::{Deserialize, Serialize};

/// Estadísticas de una serie de muestras.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SeriesStats {
    pub avg: f32,
    pub p95: f32,
    pub max: f32,
    pub n: usize,
}

/// Calcula media, p95 (rango más cercano) y máximo. `None` si la serie está vacía.
pub fn series_stats(values: &[f32]) -> Option<SeriesStats> {
    if values.is_empty() {
        return None;
    }
    let n = values.len();
    let sum: f64 = values.iter().map(|&v| v as f64).sum();
    let avg = (sum / n as f64) as f32;
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);

    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    // Rango más cercano: ceil(0.95 * n) con aritmética entera, índice = rango - 1.
    let rank = (95 * n + 99) / 100;
    let p95 = sorted[rank - 1];

    Some(SeriesStats { avg, p95, max, n })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f32 = 1e-4;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < EPS
    }

    #[test]
    fn empty_is_none() {
        assert_eq!(series_stats(&[]), None);
    }

    #[test]
    fn basic() {
        let s = series_stats(&[10.0, 20.0, 30.0, 40.0, 50.0, 60.0, 70.0, 80.0, 90.0, 100.0])
            .expect("serie no vacía");
        assert!(close(s.avg, 55.0), "avg={}", s.avg);
        assert!(close(s.p95, 100.0), "p95={}", s.p95);
        assert!(close(s.max, 100.0), "max={}", s.max);
        assert_eq!(s.n, 10);
    }

    #[test]
    fn single() {
        let s = series_stats(&[7.0]).expect("serie no vacía");
        assert!(close(s.avg, 7.0));
        assert!(close(s.p95, 7.0));
        assert!(close(s.max, 7.0));
        assert_eq!(s.n, 1);
    }
}
