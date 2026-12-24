//! 手元で許可された相棒の音。曲の読み込みとは別に失敗できる。
use sound::CallBank;
use std::sync::{Arc, OnceLock};

const LIMIT: usize = 12_000_000;
static CALLS: OnceLock<Result<Option<Arc<CallBank>>, String>> = OnceLock::new();

fn decode(bytes: &[u8]) -> Result<Arc<CallBank>, String> {
    if bytes.len() > LIMIT {
        return Err("companion pack exceeds its budget".into());
    }
    let pak = pak::Pak::parse(bytes)?;
    if pak.entries().is_empty()
        || pak.entries().iter().any(|e| {
            e.len() > 2 * 1024 * 1024
                || !sound::Call::ALL
                    .iter()
                    .any(|cue| e.name == format!("voice/{}/01.ogg", cue.name()))
        })
    {
        return Err("companion pack must contain known clips only".into());
    }
    CallBank::read(|name| pak.find(name).map(|entry| pak.read(entry)).transpose()).map(Arc::new)
}

#[cfg(not(target_arch = "wasm32"))]
fn load() -> Result<Option<Arc<CallBank>>, String> {
    use std::io::Read;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = exe
        .parent()
        .ok_or("executable has no parent")?
        .join("assets/companion.pak");
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::new();
    file.take((LIMIT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    decode(&bytes).map(Some)
}

fn installed() -> Option<&'static Result<Option<Arc<CallBank>>, String>> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(CALLS.get_or_init(load))
    }
    #[cfg(target_arch = "wasm32")]
    {
        CALLS.get()
    }
}

pub(super) fn bank() -> Option<Arc<CallBank>> {
    installed()?.as_ref().ok()?.clone()
}
pub(super) fn trouble() -> Option<String> {
    installed()?
        .as_ref()
        .err()
        .map(|e| format!("companion: {e}"))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = speakersCalls)]
pub fn install(bytes: &[u8]) -> Result<(), wasm_bindgen::JsError> {
    if CALLS.get().is_some() {
        return Err(wasm_bindgen::JsError::new("companion already installed"));
    }
    let bank = decode(bytes).map_err(|e| wasm_bindgen::JsError::new(&e))?;
    CALLS
        .set(Ok(Some(bank)))
        .map_err(|_| wasm_bindgen::JsError::new("companion already installed"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_and_oversized_banks_fail() {
        assert!(decode(b"broken").is_err());
        let unrelated = pak::build(&[("misc.ogg", b"other".as_slice())], 0).unwrap();
        assert!(decode(&unrelated).is_err());
        assert!(decode(&vec![0; LIMIT + 1]).is_err());
    }
}
