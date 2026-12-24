//! Optional source-frame mouth cues, independent of playback rate.
use serde_json::Value;
const NAMES: [&str; 20] = [
    "aa", "ih", "ou", "ee", "oh", "SIL", "PP", "FF", "TH", "DD", "KK", "CH", "SS", "NN", "RR",
    "AA", "E", "I", "O", "U",
];
#[derive(Debug)]
pub(super) struct Cue {
    start: u64,
    end: u64,
    shape: u8,
}
pub(super) fn parse(meta: &Value, frames: u64) -> Result<Option<Vec<Cue>>, String> {
    let Some(list) = meta.get("visemes") else {
        return Ok(None);
    };
    let list = list.as_array().ok_or("visemes must be an array")?;
    if list.len() > 32768 {
        return Err("too many viseme cues".into());
    }
    let mut cues = Vec::with_capacity(list.len());
    let mut end = 0;
    for row in list {
        let start = row["start"].as_u64().ok_or("invalid viseme start")?;
        let next = row["end"].as_u64().ok_or("invalid viseme end")?;
        let name = row["shape"].as_str().ok_or("invalid viseme shape")?;
        let shape = NAMES
            .iter()
            .position(|s| *s == name)
            .ok_or("unknown viseme shape")? as u8;
        if start < end || next <= start || next > frames {
            return Err("overlapping or out of range viseme".into());
        }
        cues.push(Cue {
            start,
            end: next,
            shape,
        });
        end = next;
    }
    Ok(Some(cues))
}
pub(super) fn shape(cues: Option<&[Cue]>, position: f64) -> u8 {
    let Some(cues) = cues else { return 0 };
    if !position.is_finite() || position < 0. {
        return 5;
    }
    let n = cues.partition_point(|c| c.start as f64 <= position);
    n.checked_sub(1)
        .and_then(|i| cues.get(i))
        .filter(|c| position < (c.end as f64))
        .map_or(5, |c| c.shape)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn c12_half_open_cues_gaps_and_all_names() {
        assert_eq!(shape(None, 123.), 0);
        for (i, name) in NAMES.iter().enumerate() {
            let cues = parse(
                &json!({"visemes":[{"start":480,"end":960,"shape":name}]}),
                1920,
            )
            .unwrap()
            .unwrap();
            assert_eq!(shape(Some(&cues), 479.99), 5);
            assert_eq!(shape(Some(&cues), 480.), i as u8);
            assert_eq!(shape(Some(&cues), 959.99), i as u8);
            assert_eq!(shape(Some(&cues), 960.), 5);
        }
    }
    #[test]
    fn c12_invalid_timings_fail() {
        for rows in [
            json!([{"start":0,"end":10,"shape":"bad"}]),
            json!([{"start":10,"end":9,"shape":"aa"}]),
            json!([{"start":0,"end":200,"shape":"aa"}]),
            json!([{"start":0,"end":20,"shape":"aa"},{"start":10,"end":30,"shape":"ih"}]),
        ] {
            assert!(parse(&json!({"visemes":rows}), 100).is_err())
        }
    }
}
