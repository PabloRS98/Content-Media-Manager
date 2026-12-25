/// Parseo numérico seguro que rechaza NaN e infinitos (equivalente a `app/numeros.py`).
pub fn parse_finite_f64(raw: &str) -> Option<f64> {
    let trimmed = raw.trim().replace(',', ".");
    if trimmed.is_empty() {
        return None;
    }
    let val = trimmed.parse::<f64>().ok()?;
    if val.is_finite() {
        Some(val)
    } else {
        None
    }
}

pub fn parse_non_negative_f64(raw: &str) -> Option<f64> {
    parse_finite_f64(raw).filter(|v| *v >= 0.0)
}

pub fn parse_positive_i64(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    trimmed.parse::<i64>().ok().filter(|v| *v > 0)
}

pub fn parse_i64_in_range(raw: &str, min: i64, max: i64) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let val = trimmed.parse::<i64>().ok()?;
    if val >= min && val <= max {
        Some(val)
    } else {
        None
    }
}

pub fn parse_f64_in_range(raw: &str, min: f64, max: f64) -> Option<f64> {
    let val = parse_finite_f64(raw)?;
    if val >= min && val <= max {
        Some(val)
    } else {
        None
    }
}

/// Convierte una puntuación en cualquier escala a escala interna 0..=100.
pub fn rating_to_100(value: f64, escala: &str) -> Option<i64> {
    if !value.is_finite() {
        return None;
    }
    let scaled = match escala {
        "stars_5" => value * 20.0,
        "ten_decimal" => value * 10.0,
        "hundred" => value,
        _ => value * 10.0,
    };
    let rounded = scaled.round() as i64;
    if (0..=100).contains(&rounded) {
        Some(rounded)
    } else {
        None
    }
}

/// Parsea una duración de horas/minutos flexibles (p. ej. "2.5", "150m", "2h 30m").
pub fn parse_duration_minutes(raw: &str) -> Option<i64> {
    let s = raw.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    if s.contains('h') {
        let mut parts = s.splitn(2, 'h');
        let hours = parse_non_negative_f64(parts.next().unwrap_or("0"))?;
        let mins = parts
            .next()
            .map(|rest| rest.trim().trim_end_matches('m').trim())
            .filter(|r| !r.is_empty())
            .and_then(parse_non_negative_f64)
            .unwrap_or(0.0);
        return Some((hours * 60.0 + mins).round() as i64);
    }
    if let Some(m) = s.strip_suffix('m') {
        return parse_non_negative_f64(m).map(|v| v.round() as i64);
    }
    parse_positive_i64(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finite_rejects_nan_and_inf() {
        assert_eq!(parse_finite_f64("NaN"), None);
        assert_eq!(parse_finite_f64("inf"), None);
        assert_eq!(parse_finite_f64("-infinity"), None);
        assert_eq!(parse_finite_f64("3,5"), Some(3.5));
        assert_eq!(parse_finite_f64("  12.25 "), Some(12.25));
    }

    #[test]
    fn duration_parsing() {
        assert_eq!(parse_duration_minutes("2h 30m"), Some(150));
        assert_eq!(parse_duration_minutes("95m"), Some(95));
        assert_eq!(parse_duration_minutes("120"), Some(120));
        assert_eq!(parse_duration_minutes(""), None);
    }
}
