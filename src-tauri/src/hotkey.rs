//! 熱鍵監聽（規格第 3.1 節）。
//! 在獨立執行緒以 rdev::listen 監聽鍵盤，把目標鍵（預設右 Alt）的按下／放開轉成 `HotkeyEvent`
//! 送給 controller。要不要開始／停止錄音由 controller 依目前狀態決定，這裡只描述「按鍵發生了什麼」。
//!
//! 2026-12-01 起同時支援兩種用法（使用者要求，不需要另外設定）：
//! - 快速按一下放開 → Toggle：開始錄音，之後再按一下才停止。
//! - 按住超過 `HOLD_THRESHOLD` → 按住說話：放開就停止。
//!
//! 為了按住說話時不漏掉開頭，按下的瞬間就送出 `Down` 讓錄音開始；若按住期間又按了別的鍵
//! （例如右 Ctrl＋C），代表使用者是在按組合鍵，送出 `Combo` 讓 controller 取消剛開始的錄音。
//! rdev 只能旁聽、攔不下按鍵，所以熱鍵本身照樣會送進目前的程式。

use rdev::{listen, Event, EventType, Key};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// 按住超過這個時間才算「按住說話」，否則算快速按一下（Toggle）。一般快速按鍵約 0.1～0.2 秒。
pub const HOLD_THRESHOLD: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// 熱鍵按下（按住時的自動重複不會重送）。
    Down,
    /// 熱鍵放開，而且按住期間沒有按其他鍵。`held` 為 true 表示按住超過 `HOLD_THRESHOLD`。
    Up { held: bool },
    /// 熱鍵按住期間按了其他鍵：這是組合鍵，不是要錄音。放開時不會再送 `Up`。
    Combo,
}

/// 把設定字串轉成 rdev::Key。Windows 上右 Alt 回報為 AltGr。
pub fn parse_key(s: &str) -> Option<Key> {
    let norm = s.to_lowercase().replace([' ', '-'], "_");
    match norm.as_str() {
        "right_alt" | "alt_right" | "altgr" | "ralt" => Some(Key::AltGr),
        "right_ctrl" | "ctrl_right" | "right_control" | "rctrl" => Some(Key::ControlRight),
        "right_shift" | "shift_right" | "rshift" => Some(Key::ShiftRight),
        _ => None,
    }
}

/// 把原始按鍵事件轉成 `HotkeyEvent` 的狀態機（不碰執行緒與 channel，方便單元測試）。
pub struct Detector {
    target: Key,
    /// 目標鍵按下的時間；`None` 表示目前沒有按著。
    down_at: Option<Instant>,
    /// 這次按住期間是否已經按過別的鍵。
    combo: bool,
}

impl Detector {
    pub fn new(target: Key) -> Self {
        Self {
            target,
            down_at: None,
            combo: false,
        }
    }

    pub fn on_press(&mut self, key: Key, now: Instant) -> Option<HotkeyEvent> {
        if key == self.target {
            if self.down_at.is_some() {
                return None; // 按住時的自動重複
            }
            self.down_at = Some(now);
            self.combo = false;
            return Some(HotkeyEvent::Down);
        }
        // 有 AltGr 的鍵盤配置，Windows 會在右 Alt 旁邊自動補送左 Ctrl（按住時也會跟著重複），
        // 那不是使用者按的組合鍵，不能因此取消錄音。
        if self.target == Key::AltGr && key == Key::ControlLeft {
            return None;
        }
        if self.down_at.is_some() && !self.combo {
            self.combo = true;
            return Some(HotkeyEvent::Combo);
        }
        None
    }

    pub fn on_release(&mut self, key: Key, now: Instant) -> Option<HotkeyEvent> {
        if key != self.target {
            return None;
        }
        let pressed_at = self.down_at.take()?;
        if self.combo {
            return None;
        }
        Some(HotkeyEvent::Up {
            held: now.duration_since(pressed_at) >= HOLD_THRESHOLD,
        })
    }
}

/// 阻塞式監聽迴圈，應在獨立執行緒呼叫。
pub fn run(target: Key, tx: Sender<HotkeyEvent>) {
    let mut detector = Detector::new(target);
    let callback = move |event: Event| {
        let now = Instant::now();
        let out = match event.event_type {
            EventType::KeyPress(k) => detector.on_press(k, now),
            EventType::KeyRelease(k) => detector.on_release(k, now),
            _ => None,
        };
        if let Some(ev) = out {
            let _ = tx.send(ev);
        }
    };
    if let Err(e) = listen(callback) {
        eprintln!("[hotkey] rdev listen 失敗: {:?}", e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_right_alt_aliases() {
        assert_eq!(parse_key("right_alt"), Some(Key::AltGr));
        assert_eq!(parse_key("Right-Alt"), Some(Key::AltGr));
        assert_eq!(parse_key("altgr"), Some(Key::AltGr));
    }

    #[test]
    fn parses_right_ctrl_aliases() {
        assert_eq!(parse_key("right_ctrl"), Some(Key::ControlRight));
    }

    #[test]
    fn parses_right_shift() {
        assert_eq!(parse_key("right_shift"), Some(Key::ShiftRight));
    }

    #[test]
    fn rejects_unknown_key() {
        assert_eq!(parse_key("caps_lock"), None);
    }

    #[test]
    fn no_longer_recognizes_removed_keys() {
        // 這三種鍵是雙熱鍵時代為了避免兩顆熱鍵搶用鍵位而加的，單熱鍵架構下移除，
        // 這個測試鎖定「確實已經移除辨識能力」，不是單純沒測到。
        assert_eq!(parse_key("scroll_lock"), None);
        assert_eq!(parse_key("pause"), None);
        assert_eq!(parse_key("insert"), None);
    }

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn quick_tap_is_not_held() {
        let t0 = Instant::now();
        let mut d = Detector::new(Key::ShiftRight);
        assert_eq!(d.on_press(Key::ShiftRight, t0), Some(HotkeyEvent::Down));
        assert_eq!(
            d.on_release(Key::ShiftRight, ms(t0, 120)),
            Some(HotkeyEvent::Up { held: false })
        );
    }

    #[test]
    fn long_press_is_held_and_auto_repeat_is_ignored() {
        let t0 = Instant::now();
        let mut d = Detector::new(Key::AltGr);
        assert_eq!(d.on_press(Key::AltGr, t0), Some(HotkeyEvent::Down));
        assert_eq!(d.on_press(Key::AltGr, ms(t0, 500)), None);
        assert_eq!(d.on_press(Key::AltGr, ms(t0, 530)), None);
        assert_eq!(
            d.on_release(Key::AltGr, ms(t0, 2000)),
            Some(HotkeyEvent::Up { held: true })
        );
    }

    #[test]
    fn another_key_while_holding_is_a_combo_and_release_is_silent() {
        let t0 = Instant::now();
        let mut d = Detector::new(Key::ControlRight);
        assert_eq!(d.on_press(Key::ControlRight, t0), Some(HotkeyEvent::Down));
        assert_eq!(d.on_press(Key::KeyC, ms(t0, 80)), Some(HotkeyEvent::Combo));
        assert_eq!(d.on_press(Key::KeyV, ms(t0, 200)), None, "同一次按住只送一次 Combo");
        assert_eq!(d.on_release(Key::ControlRight, ms(t0, 400)), None);
        // 下一次單獨按一下又恢復正常
        assert_eq!(d.on_press(Key::ControlRight, ms(t0, 1000)), Some(HotkeyEvent::Down));
        assert_eq!(
            d.on_release(Key::ControlRight, ms(t0, 1100)),
            Some(HotkeyEvent::Up { held: false })
        );
    }

    #[test]
    fn other_keys_while_not_holding_are_ignored() {
        let t0 = Instant::now();
        let mut d = Detector::new(Key::ShiftRight);
        assert_eq!(d.on_press(Key::KeyA, t0), None);
        assert_eq!(d.on_release(Key::KeyA, t0), None);
        assert_eq!(d.on_release(Key::ShiftRight, t0), None, "沒按下就放開不送事件");
    }

    #[test]
    fn altgr_fake_left_ctrl_is_not_a_combo() {
        let t0 = Instant::now();
        let mut d = Detector::new(Key::AltGr);
        assert_eq!(d.on_press(Key::AltGr, t0), Some(HotkeyEvent::Down));
        assert_eq!(d.on_press(Key::ControlLeft, ms(t0, 500)), None);
        assert_eq!(
            d.on_release(Key::AltGr, ms(t0, 1500)),
            Some(HotkeyEvent::Up { held: true })
        );
    }
}
