/// Great-circle distance in metres (haversine, mean Earth radius).
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const R: f64 = 6_371_008.8;
    let p1 = lat1.to_radians();
    let p2 = lat2.to_radians();
    let dp = (lat2 - lat1).to_radians();
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * R * a.sqrt().min(1.0).asin()
}

/// Free-space path loss in dB: `20·log10(d_km) + 20·log10(f_MHz) + 32.44`.
pub fn fspl_db(distance_km: f64, frequency_mhz: f64) -> Option<f64> {
    if distance_km <= 0.0
        || frequency_mhz <= 0.0
        || !distance_km.is_finite()
        || !frequency_mhz.is_finite()
    {
        return None;
    }
    Some(20.0 * distance_km.log10() + 20.0 * frequency_mhz.log10() + 32.44)
}

/// Approximate frequency for a 3GPP band number, MHz (centre of the common downlink).
pub fn band_frequency_mhz(band: Option<u32>) -> f64 {
    match band {
        Some(1) => 2140.0,
        Some(2) => 1960.0,
        Some(3) => 1842.5,
        Some(5) => 881.5,
        Some(7) => 2655.0,
        Some(8) => 942.5,
        Some(20) => 806.0,
        Some(28) => 780.0,
        Some(38) => 2595.0,
        Some(40) => 2350.0,
        Some(41) => 2593.0,
        Some(77) => 3740.0,
        Some(78) => 3500.0,
        Some(79) => 4700.0,
        _ => 1800.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haversine_known_distance() {
        // ~111.2 km per degree of latitude
        let d = haversine_m(55.0, 37.0, 56.0, 37.0);
        assert!((d - 111_195.0).abs() < 500.0, "d={d}");
    }

    #[test]
    fn fspl_matches_reference() {
        // 1 km at 1000 MHz ≈ 92.45 dB
        assert!((fspl_db(1.0, 1000.0).unwrap() - 92.44).abs() < 0.01);
        assert!(fspl_db(0.0, 1000.0).is_none());
    }
}
