//! キーボードとパッドの入力を受け、計算の1回ぶんの操作へまとめる。
//! 割り当ての正は `docs/features/driving/design.md` の操作表。
//! キーボードの舵の時間変化は `rally` 側が受け持つ。

const KEY_LEFT_ARROW: u16 = 1 << 0;
const KEY_LEFT_A: u16 = 1 << 1;
const KEY_RIGHT_ARROW: u16 = 1 << 2;
const KEY_RIGHT_D: u16 = 1 << 3;
const KEY_UP_ARROW: u16 = 1 << 4;
const KEY_UP_W: u16 = 1 << 5;
const KEY_DOWN_ARROW: u16 = 1 << 6;
const KEY_DOWN_S: u16 = 1 << 7;
const KEY_SPACE: u16 = 1 << 8;
const KEY_SHIFT_LEFT: u16 = 1 << 9;
const KEY_SHIFT_RIGHT: u16 = 1 << 10;
const KEY_R: u16 = 1 << 11;
const KEY_H: u16 = 1 << 12;
const KEY_ESCAPE: u16 = 1 << 13;

// W3C Standard Gamepad のボタン番号。
const BTN_A: usize = 0; // ドリフト
const BTN_X: usize = 2; // ニトロ
const BTN_Y: usize = 3; // 復帰
const BTN_RB: usize = 5; // ニトロ
const BTN_LT: usize = 6; // ブレーキ
const BTN_RT: usize = 7; // アクセル
const BTN_START: usize = 9; // ポーズ
const BTN_L3: usize = 10; // クラクション

const PAD_X: u8 = 1 << 0;
const PAD_RB: u8 = 1 << 1;
const PAD_Y: u8 = 1 << 2;
const PAD_L3: u8 = 1 << 3;
const PAD_START: u8 = 1 << 4;

const BUTTON_THRESHOLD: f32 = 0.5;

#[derive(Debug, Default)]
pub struct Input {
    keys: u16,
    pad_buttons: u8,
    pad_steer_raw: f64,
    analog_steer: bool,
    pad_throttle: f64,
    pad_brake: f64,
    pad_drift: bool,
    nitro: bool,
    reset: bool,
    horn: bool,
    pause: bool,
}

impl Input {
    /// DOM の `event.code` を受け取る。本体が使うキーなら `true` を返す。
    pub fn key(&mut self, code: &str, down: bool) -> bool {
        let bit = match code {
            "ArrowLeft" => KEY_LEFT_ARROW,
            "KeyA" => KEY_LEFT_A,
            "ArrowRight" => KEY_RIGHT_ARROW,
            "KeyD" => KEY_RIGHT_D,
            "ArrowUp" => KEY_UP_ARROW,
            "KeyW" => KEY_UP_W,
            "ArrowDown" => KEY_DOWN_ARROW,
            "KeyS" => KEY_DOWN_S,
            "Space" => KEY_SPACE,
            "ShiftLeft" => KEY_SHIFT_LEFT,
            "ShiftRight" => KEY_SHIFT_RIGHT,
            "KeyR" => KEY_R,
            "KeyH" => KEY_H,
            "Escape" => KEY_ESCAPE,
            _ => return false,
        };

        let was = (self.keys & bit) != 0;
        if down {
            self.keys |= bit;
            if !was {
                match bit {
                    KEY_SHIFT_LEFT | KEY_SHIFT_RIGHT => self.nitro = true,
                    KEY_R => self.reset = true,
                    KEY_H => self.horn = true,
                    KEY_ESCAPE => self.pause = true,
                    _ => {}
                }
            }
        } else {
            self.keys &= !bit;
        }
        true
    }

    /// 標準パッドの軸とボタンの値を毎フレーム受け取る。
    pub fn pad(&mut self, axes: &[f32], buttons: &[f32]) {
        if axes.is_empty() {
            self.analog_steer = false;
        }
        self.pad_steer_raw = axes
            .first()
            .copied()
            .filter(|v| v.is_finite())
            .map(|v| {
                let s = -(v as f64).clamp(-1.0, 1.0);
                if s == 0.0 { 0.0 } else { s }
            })
            .unwrap_or(0.0);

        self.pad_throttle = button_value(buttons, BTN_RT);
        self.pad_brake = button_value(buttons, BTN_LT);
        self.pad_drift = button_down(buttons, BTN_A);

        let mut now = 0u8;
        if button_down(buttons, BTN_X) {
            now |= PAD_X;
        }
        if button_down(buttons, BTN_RB) {
            now |= PAD_RB;
        }
        if button_down(buttons, BTN_Y) {
            now |= PAD_Y;
        }
        if button_down(buttons, BTN_L3) {
            now |= PAD_L3;
        }
        if button_down(buttons, BTN_START) {
            now |= PAD_START;
        }

        let pressed = now & !self.pad_buttons;
        self.pad_buttons = now;

        if (pressed & (PAD_X | PAD_RB)) != 0 {
            self.nitro = true;
        }
        if (pressed & PAD_Y) != 0 {
            self.reset = true;
        }
        if (pressed & PAD_L3) != 0 {
            self.horn = true;
        }
        if (pressed & PAD_START) != 0 {
            self.pause = true;
        }
    }

    /// フォーカスを失ったとき、押している入力を全部離す。
    pub fn blur(&mut self) {
        self.analog_steer = false;
        self.keys = 0;
        self.pad_buttons = 0;
        self.pad_steer_raw = 0.0;
        self.pad_throttle = 0.0;
        self.pad_brake = 0.0;
        self.pad_drift = false;
        self.nitro = false;
        self.reset = false;
        self.horn = false;
        self.pause = false;
    }

    /// ポーズの押下を一度だけ取り出す。
    pub fn take_pause(&mut self) -> bool {
        std::mem::take(&mut self.pause)
    }

    pub fn pad_retry(&self) -> bool {
        self.reset && self.pad_buttons & PAD_Y != 0
    }

    /// 再挑戦の境目。保持中のキーとボタンはそのまま、使い切りの操作だけ捨てる。
    pub fn clear_triggers(&mut self) {
        self.nitro = false;
        self.reset = false;
        self.horn = false;
        self.pause = false;
    }

    /// 計算の1回ぶんの入力を取り出す。単発の押下(ニトロ・復帰・クラクション)は一度だけ消費する。
    pub fn take(&mut self, deadzone: f64) -> rally::Controls {
        let kb_left = (self.keys & (KEY_LEFT_ARROW | KEY_LEFT_A)) != 0;
        let kb_right = (self.keys & (KEY_RIGHT_ARROW | KEY_RIGHT_D)) != 0;
        let kb_steer = (kb_left as i8 - kb_right as i8) as f64;

        let pad_steer = apply_deadzone(self.pad_steer_raw, deadzone);
        let steer = if pad_steer != 0.0 {
            self.analog_steer = true;
            pad_steer
        } else if kb_left || kb_right {
            self.analog_steer = false;
            kb_steer
        } else {
            0.0
        };

        let kb_throttle: f64 = if (self.keys & (KEY_UP_ARROW | KEY_UP_W)) != 0 {
            1.0
        } else {
            0.0
        };
        let kb_brake: f64 = if (self.keys & (KEY_DOWN_ARROW | KEY_DOWN_S)) != 0 {
            1.0
        } else {
            0.0
        };
        let kb_drift = (self.keys & KEY_SPACE) != 0;

        rally::Controls {
            throttle: kb_throttle.max(self.pad_throttle),
            brake: kb_brake.max(self.pad_brake),
            steer,
            analog: self.analog_steer,
            drift: kb_drift || self.pad_drift,
            nitro: std::mem::take(&mut self.nitro),
            reset: std::mem::take(&mut self.reset),
            horn: std::mem::take(&mut self.horn),
        }
    }
}

fn button_value(buttons: &[f32], index: usize) -> f64 {
    buttons
        .get(index)
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| (v as f64).clamp(0.0, 1.0))
        .unwrap_or(0.0)
}

fn button_down(buttons: &[f32], index: usize) -> bool {
    buttons
        .get(index)
        .copied()
        .is_some_and(|v| v.is_finite() && v >= BUTTON_THRESHOLD)
}

fn apply_deadzone(raw: f64, deadzone: f64) -> f64 {
    if !raw.is_finite() {
        return 0.0;
    }
    let dz = if deadzone.is_finite() {
        deadzone.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let abs = raw.abs();
    if abs <= dz || dz >= 1.0 {
        return 0.0;
    }
    let scaled = ((abs - dz) / (1.0 - dz)).clamp(0.0, 1.0);
    raw.signum() * scaled
}

#[cfg(test)]
mod tests {
    use super::*;

    const DZ: f64 = 0.15;

    #[test]
    fn パッドの中立復帰は即座でキーの戻りは時間変化を保つ() {
        let mut input = Input::default();
        input.pad(&[-1.], &[]);
        assert!(input.take(DZ).analog);
        input.pad(&[0.05], &[]);
        let center = input.take(DZ);
        assert_eq!(center.steer, 0.);
        assert!(center.analog);
        input.key("KeyD", true);
        assert!(!input.take(DZ).analog);
        input.pad(&[0.], &[]);
        input.key("KeyD", false);
        assert!(!input.take(DZ).analog);
        input.pad(&[-1.], &[]);
        assert!(input.take(DZ).analog);
        input.pad(&[], &[]);
        assert!(!input.take(DZ).analog);
    }

    #[test]
    fn スティックを戻した一回目で舵がゼロになりドリフトが戻る() {
        let tuning = rally::tuning::Table::load().unwrap().tuning().unwrap();
        let mut race = rally::Race::at(tuning, rally::track::Era::Y1980, 10., 15.).unwrap();
        race.release();
        let mut input = Input::default();
        let mut buttons = [0.; 16];
        buttons[BTN_A] = 1.;
        input.pad(&[-1.], &buttons);
        for _ in 0..10 {
            race.step(input.take(DZ));
        }
        let slip = race.car().slip.abs();
        assert_eq!(race.car().steer, 1.);
        assert!(slip > 0.);
        input.pad(&[0.05], &buttons);
        race.step(input.take(DZ));
        assert_eq!(race.car().steer, 0.);
        assert!(race.car().slip.abs() < slip);
    }

    #[test]
    fn 再挑戦で単発を捨てても押しっぱなしのボタンは再発火しない() {
        let mut input = Input::default();
        let mut buttons = [0.; 16];
        for i in [BTN_X, BTN_Y, BTN_L3, BTN_START] {
            buttons[i] = 1.;
        }
        input.pad(&[0.], &buttons);
        input.clear_triggers();
        input.pad(&[0.], &buttons);
        let c = input.take(DZ);
        assert!(!c.nitro && !c.reset && !c.horn && !input.take_pause());
        input.pad(&[0.], &[0.; 16]);
        input.pad(&[0.], &buttons);
        let c = input.take(DZ);
        assert!(c.nitro && c.reset && c.horn && input.take_pause());
    }

    #[test]
    fn 使うキーだけ真を返す() {
        let mut input = Input::default();
        for code in [
            "ArrowLeft",
            "ArrowRight",
            "ArrowUp",
            "ArrowDown",
            "KeyA",
            "KeyD",
            "KeyW",
            "KeyS",
            "Space",
            "ShiftLeft",
            "ShiftRight",
            "KeyR",
            "KeyH",
            "Escape",
        ] {
            assert!(input.key(code, true), "{code} down");
            assert!(input.key(code, false), "{code} up");
        }
        assert!(!input.key("KeyQ", true));
        assert!(!input.key("F5", false));
        assert!(!input.key("", true));
    }

    #[test]
    fn 複数同時押しと矢印とwasdの片方だけ離す() {
        let mut input = Input::default();
        input.key("ArrowUp", true);
        input.key("KeyW", true);
        input.key("ArrowLeft", true);
        input.key("KeyA", true);
        input.key("Space", true);

        let c = input.take(DZ);
        assert_eq!(c.throttle, 1.0);
        assert_eq!(c.steer, 1.0);
        assert!(!c.analog);
        assert!(c.drift);

        // 片方だけ離しても、もう片方が押されていれば効いたまま。
        input.key("ArrowUp", false);
        input.key("ArrowLeft", false);
        let c = input.take(DZ);
        assert_eq!(c.throttle, 1.0);
        assert_eq!(c.steer, 1.0);

        // 左右同時押しは打ち消し合う。
        input.key("ArrowRight", true);
        let c = input.take(DZ);
        assert_eq!(c.steer, 0.0);

        // 残りを離すと 0 に戻る。
        input.key("KeyW", false);
        input.key("KeyA", false);
        input.key("ArrowRight", false);
        input.key("Space", false);
        let c = input.take(DZ);
        assert_eq!(c.throttle, 0.0);
        assert_eq!(c.steer, 0.0);
        assert!(!c.drift);
    }

    #[test]
    fn shift左右と押して離すまでにstepが来ない場合とキーリピート() {
        let mut input = Input::default();

        // 押して離すまでに take が来なくても、次の1回で消費される。
        input.key("ShiftLeft", true);
        input.key("ShiftLeft", false);
        assert!(input.take(DZ).nitro);
        assert!(!input.take(DZ).nitro);

        // 右 Shift でも効き、キーリピートでは二重に立たない。
        input.key("ShiftRight", true);
        input.key("ShiftRight", true);
        assert!(input.take(DZ).nitro);
        input.key("ShiftRight", true);
        assert!(!input.take(DZ).nitro);

        // 復帰・クラクション・ポーズも単発消費かつリピート無視。
        input.key("KeyR", true);
        input.key("KeyR", true);
        input.key("KeyH", true);
        input.key("KeyH", false);
        input.key("Escape", true);
        input.key("Escape", true);

        let c = input.take(DZ);
        assert!(c.reset);
        assert!(c.horn);
        assert!(input.take_pause());

        let c2 = input.take(DZ);
        assert!(!c2.reset);
        assert!(!c2.horn);
        assert!(!input.take_pause());
    }

    #[test]
    fn blurで押しているキーを全部離す() {
        let mut input = Input::default();
        input.key("KeyW", true);
        input.key("KeyD", true);
        input.key("Space", true);
        input.key("ShiftLeft", true);
        input.blur();

        let c = input.take(DZ);
        assert_eq!(c.throttle, 0.0);
        assert_eq!(c.steer, 0.0);
        assert!(!c.drift);
        assert!(!c.nitro);

        // blur 後は、同じキーをもう一度押せば単発入力が効く。
        input.key("ShiftLeft", true);
        assert!(input.take(DZ).nitro);
    }

    #[test]
    fn パッドの軸の遊びとアナログと各ボタン() {
        let mut input = Input::default();

        // 遊びの内側は 0、analog は false。
        input.pad(&[-0.14], &[]);
        let c = input.take(DZ);
        assert_eq!(c.steer, 0.0);
        assert!(!c.analog);

        // 左に半分(0.15 と 1.0 の真ん中 = 0.575)倒すと左(+0.5)、analog は true。
        input.pad(&[-0.575], &[]);
        let c = input.take(DZ);
        assert!((c.steer - 0.5).abs() < 1e-6);
        assert!(c.analog);

        // 右いっぱいで -1.0。
        input.pad(&[1.0], &[]);
        let c = input.take(DZ);
        assert!((c.steer + 1.0).abs() < 1e-6);
        assert!(c.analog);

        // A(ドリフト)、LT(ブレーキ)、RT(アクセル)、X(ニトロ)、Y(復帰)、L3(クラクション)、Start(ポーズ)。
        let mut btns = [0.0f32; 16];
        btns[BTN_A] = 1.0;
        btns[BTN_LT] = 0.4;
        btns[BTN_RT] = 0.8;
        btns[BTN_X] = 1.0;
        btns[BTN_Y] = 1.0;
        btns[BTN_L3] = 1.0;
        btns[BTN_START] = 1.0;
        input.pad(&[0.0], &btns);

        let c = input.take(DZ);
        assert!(c.drift);
        assert!((c.brake - 0.4).abs() < 1e-6);
        assert!((c.throttle - 0.8).abs() < 1e-6);
        assert!(c.nitro);
        assert!(c.reset);
        assert!(c.horn);
        assert!(input.take_pause());

        // 押しっぱなしでは単発が再発火せず、継続入力(A/LT/RT)は残る。
        input.pad(&[0.0], &btns);
        let c = input.take(DZ);
        assert!(c.drift);
        assert!((c.brake - 0.4).abs() < 1e-6);
        assert!((c.throttle - 0.8).abs() < 1e-6);
        assert!(!c.nitro);
        assert!(!c.reset);
        assert!(!c.horn);
        assert!(!input.take_pause());

        // RB でもニトロが立つ。押して離すまでに take が来なくても消費される。
        btns[BTN_RB] = 1.0;
        input.pad(&[0.0], &btns);
        btns[BTN_RB] = 0.0;
        input.pad(&[0.0], &btns);
        assert!(input.take(DZ).nitro);
        assert!(!input.take(DZ).nitro);

        // パッドが遊びの内側なら、キーボード舵が効き analog は false。
        input.pad(&[0.05], &[]);
        input.key("KeyD", true);
        let c = input.take(DZ);
        assert_eq!(c.steer, -1.0);
        assert!(!c.analog);
        input.key("KeyD", false);

        // NaN や空配列で壊れない。
        input.pad(&[f32::NAN], &[f32::NAN; 16]);
        let c = input.take(DZ);
        assert_eq!(c.steer, 0.0);
        assert_eq!(c.throttle, 0.0);
        assert_eq!(c.brake, 0.0);
        assert!(!c.drift);
    }
}
