//! Small menu snapshots. Driving frames only read the state number.
use super::Play;
use serde_json::{Value, json};
impl Play {
    pub fn use_menu(&mut self) {
        self.dom_menu = true;
    }

    pub fn menu_state(&self) -> u8 {
        if self.visual().photo.is_some() || self.jukebox.active {
            return 0;
        }
        match self.drive.state() {
            "ready" => 1,
            "paused" => 2,
            "finished" if self.drive.menu_finished_ready() => 3,
            _ => 0,
        }
    }
    pub fn menu_view(&self) -> Value {
        let d = &self.drive;
        let phase = if d.state() == "finished" && !d.menu_finished_ready() {
            "finishing"
        } else {
            d.state()
        };
        let assist = match d.start.assist {
            rally::assist::Assist::Easy => "easy",
            rally::assist::Assist::Normal => "normal",
            rally::assist::Assist::Off => "off",
        };
        let mut out = json!({
            "phase":phase,
            "paused":d.paused,
            "gentle":d.start.gentle,
            "assist":assist,
            "canAssist":d.ready && !d.start.trial().fixed_ghosts,
            "first88":d.start.first88,
            "audioSyncMs":d.start.audio_sync_ms
        });
        if d.state() == "finished" {
            let s = d.observe();
            for key in ["clockMillis", "warped", "laps", "practice", "reference"] {
                out[key] = s[key].clone();
            }
        }
        out
    }
    pub fn menu_action(&mut self, name: &str, value: Value) -> Result<(), String> {
        let state = self.menu_state();
        if state == 0 {
            return Err("メニューを開いてから操作してください".into());
        }
        match name {
            "begin" if state == 1 => self.begin(),
            "resume" if state == 2 => self.begin(),
            "retry" if state == 2 || state == 3 => {
                self.drive.menu_stop();
                self.begin();
            }
            "title" if state == 2 || state == 3 => self.drive.menu_stop(),
            "setting" if state == 1 || state == 2 => {
                let key = value["key"].as_str().ok_or("設定の名前がありません")?;
                let v = &value["value"];
                let d = &mut self.drive;
                if matches!(key, "assist" | "first88") && (!d.ready || d.start.trial().fixed_ghosts)
                {
                    return Err("運転の補助はレース開始前に変更してください".into());
                }
                match key {
                    "gentle" => d.start.gentle = v.as_bool().ok_or("光の設定が正しくありません")?,
                    "first88" => {
                        d.start.first88 = v.as_bool().ok_or("補助の設定が正しくありません")?
                    }
                    "assist" => {
                        d.start.assist = match v.as_str() {
                            Some("easy") => rally::assist::Assist::Easy,
                            Some("normal") => rally::assist::Assist::Normal,
                            Some("off") => rally::assist::Assist::Off,
                            _ => return Err("補助の設定が正しくありません".into()),
                        }
                    }
                    "audioSyncMs" => {
                        let ms = v.as_i64().ok_or("音と光の設定が正しくありません")?;
                        if !(-100..=200).contains(&ms) {
                            return Err("音と光の設定が範囲外です".into());
                        }
                        d.start.audio_sync_ms = ms as i16;
                    }
                    _ => return Err("知らない設定です".into()),
                }
                d.race.set_assist(d.start.assist, d.start.first88);
                if d.start.recorded() {
                    let old = d.book.settings().unwrap_or_default();
                    d.book.configure(rally::save::Settings {
                        gentle: d.start.gentle,
                        assist: d.start.assist,
                        first88: d.start.first88,
                        audio_sync_ms: d.start.audio_sync_ms,
                        ..old
                    });
                }
            }
            _ => return Err("いま使えない操作です".into()),
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_validate_persist_and_titles_restart() {
        let mut models = crate::scene::Models::default();
        let mut play = Play::new(&mut models, crate::start::Start::load().unwrap()).unwrap();
        assert_eq!(play.menu_state(), 1);
        play.use_menu();
        assert!(play.picture(16. / 9.).hud.overlay_menu);
        play.menu_action("setting", json!({"key":"assist","value":"normal"}))
            .unwrap();
        assert_eq!(play.menu_view()["assist"], "normal");
        assert!(
            play.menu_action("setting", json!({"key":"audioSyncMs","value":201}))
                .is_err()
        );
        play.menu_action("setting", json!({"key":"audioSyncMs","value":125}))
            .unwrap();
        assert_eq!(play.menu_view()["audioSyncMs"], 125);
        assert_eq!(play.drive.book.settings().unwrap().audio_sync_ms, 125);
        play.menu_action("begin", Value::Null).unwrap();
        assert_eq!(play.menu_state(), 0);
        assert!(play.menu_action("title", Value::Null).is_err());
        play.blur();
        assert_eq!(play.menu_state(), 2);
        assert!(!play.menu_view()["canAssist"].as_bool().unwrap());
        assert!(
            play.menu_action("setting", json!({"key":"assist","value":"off"}))
                .is_err()
        );
        play.menu_action("title", Value::Null).unwrap();
        assert_eq!(play.menu_state(), 1);
        assert_eq!(play.menu_view()["audioSyncMs"], 125);
    }
}
