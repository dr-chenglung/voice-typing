//! 個人詞彙要不要送給語音辨識（STT）。
//! 設計見 `docs/superpowers/specs/2026-12-01-stt-vocabulary-mode-design.md`。
//!
//! 有些自架服務（實測：NKUST Whisper）處理不了較長的 `prompt`，會回傳重複亂碼，
//! HTTP 狀態卻是 200。每組 STT 連線因此有一個選項 `VocabMode`；預設「自動」：
//! 先送完整詞彙，結果異常就不帶詞彙重送一次，並在本次執行期間記住這組連線（不存檔）。

use crate::profiles::{Profile, VocabMode};
use std::collections::HashSet;
use std::sync::Mutex;

/// 這次 STT 呼叫要怎麼處理詞彙。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VocabPlan {
    /// 不送詞彙。
    Skip,
    /// 送詞彙，不檢查結果（使用者選「完整送」）。
    Send,
    /// 送詞彙；結果異常就不帶詞彙重送一次（「自動」）。
    SendWithFallback,
}

/// 依「有沒有詞彙」「連線選項」「本次執行是否已記住這組連線有問題」決定怎麼送。
pub fn plan(has_vocabulary: bool, mode: VocabMode, remembered: bool) -> VocabPlan {
    match (has_vocabulary, mode, remembered) {
        (false, _, _) | (_, VocabMode::Never, _) | (_, VocabMode::Auto, true) => VocabPlan::Skip,
        (true, VocabMode::Always, _) => VocabPlan::Send,
        (true, VocabMode::Auto, false) => VocabPlan::SendWithFallback,
    }
}

/// 單一字元要連續幾次才算異常。
const SINGLE_CHAR_REPEATS: usize = 10;
/// 2～10 個字元的片段要連續幾次才算異常。
const PHRASE_REPEATS: usize = 5;
const MAX_PHRASE_LEN: usize = 10;
/// 「幾乎全是標點」至少要有幾個字元才判斷（太短的「。。。」不算）。
const MIN_LEN_FOR_PUNCT_RULE: usize = 10;

/// 辨識結果看起來是不是 STT 輸出失控的亂碼（設計文件第 3 節）：
/// 1. 同一段文字連續重複：單一字元連續 10 次以上，或 2～10 個字元的片段連續 5 次以上；
/// 2. 幾乎全是標點：移除空白後至少 10 個字元，且標點占一半以上。
///
/// 比對前一律移除空白，避免「。 。 。」這種中間夾空白的情況漏掉。
pub fn looks_degenerate(text: &str) -> bool {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.len() >= MIN_LEN_FOR_PUNCT_RULE {
        let punct = chars.iter().filter(|c| is_punct(**c)).count();
        if punct * 2 >= chars.len() {
            return true;
        }
    }
    (1..=MAX_PHRASE_LEN).any(|unit| {
        let repeats = if unit == 1 { SINGLE_CHAR_REPEATS } else { PHRASE_REPEATS };
        has_periodic_run(&chars, unit, unit * repeats)
    })
}

/// 是否有一段長度至少 `min_len`、以 `unit` 個字元為週期不斷重複的文字。
/// 週期為 `unit` 的文字，每個位置都等於往前 `unit` 個位置的字元；
/// 連續相等的位置數加上 `unit`，就是這段重複文字的長度。
fn has_periodic_run(chars: &[char], unit: usize, min_len: usize) -> bool {
    if chars.len() < min_len {
        return false;
    }
    let mut run = 0;
    for i in unit..chars.len() {
        if chars[i] == chars[i - unit] {
            run += 1;
            if run + unit >= min_len {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

/// ASCII 標點，加上中日韓標點（U+3000–303F）、全形標點與省略號等。
fn is_punct(c: char) -> bool {
    c.is_ascii_punctuation()
        || ('\u{3000}'..='\u{303F}').contains(&c)
        || ('\u{FF01}'..='\u{FF0F}').contains(&c)
        || ('\u{FF1A}'..='\u{FF20}').contains(&c)
        || matches!(c, '…' | '‧' | '·' | '—')
}

fn key(p: &Profile) -> String {
    format!("{}\n{}\n{}", p.id, p.api_url, p.model)
}

/// 本次執行期間「帶詞彙會辨識出亂碼」的 STT 連線，只在記憶體（使用者決定不存檔）。
/// 鍵是「id＋網址＋模型」：改了網址或模型就視為不同的服務，會重新試著送。
#[derive(Default)]
pub struct VocabFallback(Mutex<HashSet<String>>);

impl VocabFallback {
    pub fn contains(&self, p: &Profile) -> bool {
        self.0.lock().unwrap().contains(&key(p))
    }

    pub fn remember(&self, p: &Profile) {
        self.0.lock().unwrap().insert(key(p));
    }

    /// 使用者手動改了選項時呼叫，清掉這組連線的記憶。
    pub fn forget(&self, id: &str) {
        let prefix = format!("{id}\n");
        self.0.lock().unwrap().retain(|k| !k.starts_with(&prefix));
    }

    /// 清單裡目前被記住的連線 id（給設定頁顯示提示用）。
    pub fn remembered_ids(&self, profiles: &[Profile]) -> Vec<String> {
        let set = self.0.lock().unwrap();
        profiles.iter().filter(|p| set.contains(&key(p))).map(|p| p.id.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prof(id: &str, url: &str, model: &str) -> Profile {
        Profile {
            id: id.into(),
            name: id.into(),
            api_url: url.into(),
            api_key: "k".into(),
            model: model.into(),
            vocab_mode: VocabMode::Auto,
        }
    }

    #[test]
    fn plan_covers_every_combination() {
        use VocabMode::*;
        use VocabPlan::*;
        for remembered in [false, true] {
            for mode in [Auto, Always, Never] {
                assert_eq!(plan(false, mode, remembered), Skip, "沒有詞彙一律不送");
            }
            assert_eq!(plan(true, Never, remembered), Skip);
            assert_eq!(plan(true, Always, remembered), Send, "完整送不看記憶");
        }
        assert_eq!(plan(true, Auto, false), SendWithFallback);
        assert_eq!(plan(true, Auto, true), Skip, "已記住有問題就直接不送");
    }

    /// NKUST Whisper 帶 25 個詞時實際回傳的三種亂碼（2026-12-01 實測，節錄）。
    #[test]
    fn nkust_garbage_is_degenerate() {
        let samples = [
            " 。 。 。 迅呃 。 迅呃 。 迅呃 。 迅呃 。 迅迅迅迅迅迅迅迅迅迅迅迅迅迅迅迅",
            "今天天天天天天天天天天天天 天 天 天 天 天 天 天 天 天 天 天 天 天 ",
            " 。 。 。 。 。 。 。 。 。 。 。 。 。 。 。 。 。 。 。 。",
        ];
        for s in samples {
            assert!(looks_degenerate(s), "應判定為異常：{s}");
        }
    }

    #[test]
    fn a_phrase_repeated_five_times_is_degenerate() {
        assert!(looks_degenerate("謝謝觀看謝謝觀看謝謝觀看謝謝觀看謝謝觀看"));
        assert!(!looks_degenerate("謝謝觀看謝謝觀看謝謝觀看謝謝觀看"), "4 次還不算");
    }

    #[test]
    fn normal_text_is_not_degenerate() {
        let samples = [
            "",
            "   ",
            "今天天气很好,我们下午三点开会。",
            "今天天氣很好，我們下午三點開會。",
            "好好好",
            "對對對，就是這樣。",
            "哈哈哈哈哈哈哈哈",
            "I will push the commit to GitHub and open a pull request.",
            "嗯。",
            "1. 準備資料 2. 訓練模型 3. 評估結果",
            // 短的標點不算（不到 10 個字元）
            "。。。",
        ];
        for s in samples {
            assert!(!looks_degenerate(s), "應判定為正常：{s}");
        }
    }

    #[test]
    fn single_char_needs_ten_in_a_row() {
        assert!(!looks_degenerate("啊啊啊啊啊啊啊啊啊"));
        assert!(looks_degenerate("啊啊啊啊啊啊啊啊啊啊"));
    }

    #[test]
    fn fallback_is_keyed_by_id_url_and_model() {
        let fb = VocabFallback::default();
        let p = prof("stt-2", "https://a/v1", "Asr");
        assert!(!fb.contains(&p));
        fb.remember(&p);
        assert!(fb.contains(&p));
        assert!(!fb.contains(&prof("stt-2", "https://b/v1", "Asr")), "改網址就重新試");
        assert!(!fb.contains(&prof("stt-2", "https://a/v1", "Asr2")), "改模型就重新試");
        assert!(!fb.contains(&prof("stt-3", "https://a/v1", "Asr")), "不同連線互不影響");
    }

    #[test]
    fn forget_and_remembered_ids() {
        let fb = VocabFallback::default();
        let a = prof("stt-1", "u1", "m1");
        let b = prof("stt-2", "u2", "m2");
        fb.remember(&a);
        fb.remember(&b);
        let edited_b = prof("stt-2", "u2-new", "m2");
        assert_eq!(fb.remembered_ids(&[a.clone(), edited_b]), vec!["stt-1".to_string()]);
        fb.forget("stt-1");
        assert!(!fb.contains(&a));
        assert!(fb.contains(&b));
    }
}
