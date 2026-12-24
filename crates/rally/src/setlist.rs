//! Five-lap era selection. The two-era prototype keeps its alternating order.
use crate::{rng::Rng, track::Era};

/// Select from the available era pool without consuming driving or visual RNG.
pub fn setlist(seed: u64, available: &[Era]) -> Result<[Era; 5], String> {
    use Era::*;
    if available
        .iter()
        .enumerate()
        .any(|(i, e)| available[..i].contains(e))
    {
        return Err("duplicate era".into());
    }
    let has = |e| available.contains(&e);
    if available.len() == 2 && has(Y1980) && has(Ancient) {
        return Ok([Y1980, Ancient, Y1980, Ancient, Y1980]);
    }
    if available.len() == 4 && [Y1980, Ancient, FarFuture].into_iter().all(has) {
        for middle in [NearFuture, Modern] {
            if has(middle) {
                return Ok([Y1980, Ancient, middle, Ancient, FarFuture]);
            }
        }
    }
    if ![5, 7].contains(&available.len()) || !has(Y1980) || !has(FarFuture) {
        return Err("unsupported era pool".into());
    }
    let mut rng = Rng::stream(seed, "setlist");
    let mut remaining: Vec<Era> = Era::ALL
        .into_iter()
        .filter(|e| has(*e) && ![Y1980, FarFuture].contains(e))
        .collect();
    let mut out = [Y1980; 5];
    out[4] = FarFuture;
    for (i, slot) in out[1..4].iter_mut().enumerate() {
        let choices: Vec<usize> = remaining
            .iter()
            .enumerate()
            .filter_map(|(n, e)| (i != 0 || ![Modern, NearFuture].contains(e)).then_some(n))
            .collect();
        if choices.is_empty() {
            return Err("no distinct first transition".into());
        }
        let chosen = choices[rng.below(choices.len() as u64) as usize];
        *slot = remaining.remove(chosen);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Era::*;
    #[test]
    fn s15_one_thousand_seeds_for_all_four_pools() {
        let pools = [
            vec![Y1980, Ancient],
            vec![Y1980, Ancient, Modern, FarFuture],
            vec![Y1980, Ancient, NearFuture, FarFuture],
            vec![Y1980, Ancient, Medieval, Modern, FarFuture],
            vec![Y1980, Ancient, Modern, NearFuture, FarFuture],
            Era::ALL.to_vec(),
        ];
        for pool in pools {
            let mut seen = std::collections::BTreeSet::new();
            for seed in 0..1000 {
                let order = setlist(seed, &pool).unwrap();
                assert_eq!(order, setlist(seed, &pool).unwrap());
                let mut reversed = pool.clone();
                reversed.reverse();
                assert_eq!(order, setlist(seed, &reversed).unwrap());
                assert_eq!(order[0], Y1980);
                assert!(order.iter().all(|e| pool.contains(e)));
                if pool.len() > 2 {
                    assert_eq!(order[4], FarFuture);
                }
                if pool.len() >= 5 {
                    assert!(![Modern, NearFuture].contains(&order[1]));
                    for (i, e) in order.iter().enumerate() {
                        assert!(!order[..i].contains(e));
                    }
                }
                seen.insert(order.map(|e| e.id()));
            }
            assert_eq!(
                seen.len(),
                match pool.len() {
                    2 | 4 => 1,
                    5 if pool.contains(&NearFuture) => 2,
                    5 => 4,
                    7 => 36,
                    _ => unreachable!(),
                }
            );
        }
    }
    #[test]
    fn invalid_pools_fail_before_random_selection() {
        assert!(setlist(0, &[]).is_err());
        assert!(setlist(0, &[Y1980, Y1980]).is_err());
        assert!(setlist(0, &[Y1980, Ancient, Modern]).is_err());
    }
}
