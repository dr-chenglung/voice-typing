//! 多組 API 連線（語音辨識 STT、AI 整理 LLM 各自一份清單）。
//! 設計見 `docs/superpowers/specs/2026-11-30-multi-api-profiles-design.md`。
//!
//! 清單是正式資料，存在 `api_profiles.json`；`config.toml` 的 `stt_*`／`llm_*` 六個欄位
//! 永遠等於「使用中」那一組（由 `Config::sync_active` 同步），錄音流程只讀那六個欄位。

use serde::{Deserialize, Serialize};
use std::path::Path;

const NOT_FOUND: &str = "找不到這組連線，可能已被刪除";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Stt,
    Llm,
}

impl Kind {
    pub fn prefix(self) -> &'static str {
        match self {
            Kind::Stt => "stt",
            Kind::Llm => "llm",
        }
    }
}

/// 一組連線實際用到的三個值（也就是 config.toml 裡同種類的三個單組欄位）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Endpoint {
    pub api_url: String,
    pub api_key: String,
    pub model: String,
}

impl Endpoint {
    /// 比對時金鑰前後空白不算差異（存檔時本來就會 trim）。
    fn same_as(&self, other: &Endpoint) -> bool {
        self.api_url == other.api_url
            && self.api_key.trim() == other.api_key.trim()
            && self.model == other.model
    }
}

/// 個人詞彙要不要送給這組語音辨識連線（只有 STT 連線用得到，AI 模型連線一律是預設值）。
/// 設計見 `docs/superpowers/specs/2026-12-01-stt-vocabulary-mode-design.md`。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VocabMode {
    /// 送完整詞彙；結果異常就不帶詞彙重送，並在本次執行期間記住（見 `vocab.rs`）。
    #[default]
    Auto,
    /// 永遠送完整詞彙，不檢查結果。
    Always,
    /// 不送給語音辨識（詞彙仍會用在 AI 潤飾與翻譯）。
    Never,
}

impl VocabMode {
    pub fn is_auto(&self) -> bool {
        *self == VocabMode::Auto
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// 由程式配發（`stt-N`／`llm-N`），建立後不再改變；改名只改 `name`。
    pub id: String,
    pub name: String,
    pub api_url: String,
    pub api_key: String,
    pub model: String,
    /// 預設值（自動）不寫進檔案：AI 模型連線與沒改過的連線，檔案內容與舊版相同；
    /// 舊檔沒有這個欄位時讀成自動。不屬於 `Endpoint`，不參與啟動對帳。
    #[serde(default, skip_serializing_if = "VocabMode::is_auto")]
    pub vocab_mode: VocabMode,
}

impl Profile {
    pub fn endpoint(&self) -> Endpoint {
        Endpoint {
            api_url: self.api_url.clone(),
            api_key: self.api_key.clone(),
            model: self.model.clone(),
        }
    }

    fn set_endpoint(&mut self, e: &Endpoint) {
        self.api_url = e.api_url.clone();
        self.api_key = e.api_key.trim().to_string();
        self.model = e.model.clone();
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileList {
    pub active: String,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profiles {
    pub stt: ProfileList,
    pub llm: ProfileList,
}

impl Profiles {
    pub fn get(&self, kind: Kind) -> &ProfileList {
        match kind {
            Kind::Stt => &self.stt,
            Kind::Llm => &self.llm,
        }
    }

    pub fn get_mut(&mut self, kind: Kind) -> &mut ProfileList {
        match kind {
            Kind::Stt => &mut self.stt,
            Kind::Llm => &mut self.llm,
        }
    }
}

impl ProfileList {
    /// 只有一組名為「預設」的連線，內容取自目前的單組欄位（升級或重建時使用）。
    pub fn new_default(kind: Kind, flat: &Endpoint) -> Self {
        let id = format!("{}-1", kind.prefix());
        let mut p = Profile {
            id: id.clone(),
            name: "預設".to_string(),
            api_url: String::new(),
            api_key: String::new(),
            model: String::new(),
            vocab_mode: VocabMode::Auto,
        };
        p.set_endpoint(flat);
        ProfileList { active: id, profiles: vec![p] }
    }

    pub fn active_profile(&self) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == self.active)
    }

    /// 新增（`id` 為空）或更新一組連線，回傳存好的內容（含新配發的 id）。
    pub fn upsert(&mut self, kind: Kind, mut p: Profile) -> Result<Profile, String> {
        p.name = p.name.trim().to_string();
        p.api_key = p.api_key.trim().to_string();
        // 從文件複製時常夾帶前後空白，畫面上看不出來，模型名稱帶空白會被供應商回「找不到模型」。
        p.api_url = p.api_url.trim().to_string();
        p.model = p.model.trim().to_string();
        if p.name.is_empty() {
            return Err("名稱不可空白".to_string());
        }
        if self.profiles.iter().any(|o| o.name == p.name && o.id != p.id) {
            return Err(format!("已經有名為「{}」的連線", p.name));
        }
        if p.id.is_empty() {
            p.id = self.next_id(kind);
            self.profiles.push(p.clone());
        } else {
            let slot = self
                .profiles
                .iter_mut()
                .find(|o| o.id == p.id)
                .ok_or_else(|| NOT_FOUND.to_string())?;
            *slot = p.clone();
        }
        Ok(p)
    }

    fn next_id(&self, kind: Kind) -> String {
        let prefix = format!("{}-", kind.prefix());
        let max = self
            .profiles
            .iter()
            .filter_map(|p| p.id.strip_prefix(&prefix)?.parse::<u32>().ok())
            .max()
            .unwrap_or(0);
        format!("{prefix}{}", max + 1)
    }

    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        if id == self.active {
            return Err("不能刪除使用中的連線，請先把別組設為使用中".to_string());
        }
        let before = self.profiles.len();
        self.profiles.retain(|p| p.id != id);
        if self.profiles.len() == before {
            return Err(NOT_FOUND.to_string());
        }
        Ok(())
    }

    pub fn set_active(&mut self, id: &str) -> Result<(), String> {
        if !self.profiles.iter().any(|p| p.id == id) {
            return Err(NOT_FOUND.to_string());
        }
        self.active = id.to_string();
        Ok(())
    }

    /// 啟動時對帳：單組欄位（`flat`）是實際生效的值，可能被舊版 0.2.x 改過。
    /// 依序：修正指向不存在的 active → 與 active 相同就不動 → 等於另一組就切過去
    /// （存檔中斷的情況）→ 都不同就以 flat 覆蓋 active（舊版改過設定）。回傳清單是否被修改。
    pub fn reconcile(&mut self, flat: &Endpoint) -> bool {
        if self.profiles.is_empty() {
            return false;
        }
        let mut changed = false;
        if self.active_profile().is_none() {
            self.active = self.profiles[0].id.clone();
            changed = true;
        }
        if self.active_profile().is_some_and(|p| p.endpoint().same_as(flat)) {
            return changed;
        }
        if let Some(other) = self.profiles.iter().find(|p| p.endpoint().same_as(flat)) {
            self.active = other.id.clone();
            return true;
        }
        let active = self.active.clone();
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == active) {
            p.set_endpoint(flat);
        }
        true
    }
}

pub const PROFILES_FILE: &str = "api_profiles.json";
pub const BROKEN_FILE: &str = "api_profiles.broken.json";

/// `load_or_init` 的結果：`changed` 為 true 時呼叫端要把清單寫回檔案；
/// `notice` 有值時要發系統通知（檔案壞掉、已重建）。
pub struct Loaded {
    pub profiles: Profiles,
    pub changed: bool,
    pub notice: Option<String>,
}

/// 讀連線清單並與 config.toml 的單組欄位對帳（設計文件 §6）。
/// 檔案不存在、壞掉、某種類清單為空，都用單組欄位重建「預設」那組。
pub fn load_or_init(dir: &Path, stt_flat: &Endpoint, llm_flat: &Endpoint) -> Loaded {
    let path = dir.join(PROFILES_FILE);
    let mut notice = None;
    let parsed: Option<Profiles> = match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(p) => Some(p),
            Err(e) => {
                eprintln!("[profiles] {} 格式錯誤：{e}", path.display());
                if let Err(e) = std::fs::rename(&path, dir.join(BROKEN_FILE)) {
                    eprintln!("[profiles] 無法保留壞掉的連線設定檔：{e}");
                }
                notice = Some(format!(
                    "連線設定檔 {PROFILES_FILE} 已損壞，已改名為 {BROKEN_FILE} 保留，並用目前設定重建一組「預設」連線"
                ));
                None
            }
        },
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[profiles] 讀取 {} 失敗：{e}", path.display());
            }
            None
        }
    };

    let mut changed = parsed.is_none();
    let mut profiles = parsed.unwrap_or_default();
    for (kind, flat) in [(Kind::Stt, stt_flat), (Kind::Llm, llm_flat)] {
        let list = profiles.get_mut(kind);
        if list.profiles.is_empty() {
            *list = ProfileList::new_default(kind, flat);
            changed = true;
        } else if list.reconcile(flat) {
            changed = true;
        }
    }
    Loaded { profiles, changed, notice }
}

/// 寫出連線清單；資料夾不存在時先建立。
pub fn write(dir: &Path, p: &Profiles) -> anyhow::Result<()> {
    use anyhow::Context;
    std::fs::create_dir_all(dir).with_context(|| format!("建立設定目錄失敗: {}", dir.display()))?;
    let path = dir.join(PROFILES_FILE);
    let text = serde_json::to_string_pretty(p).context("連線設定序列化失敗")?;
    std::fs::write(&path, text).with_context(|| format!("寫入連線設定檔失敗: {}", path.display()))
}

/// 測試連線前的檢查：缺欄位就不送請求，直接回原因。
pub fn precheck(p: &Profile) -> Option<String> {
    if p.api_key.trim().is_empty() {
        Some("尚未填 API Key".to_string())
    } else if p.api_url.trim().is_empty() {
        Some("尚未填 API URL".to_string())
    } else if p.model.trim().is_empty() {
        Some("尚未填模型名稱".to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(url: &str, key: &str, model: &str) -> Endpoint {
        Endpoint { api_url: url.into(), api_key: key.into(), model: model.into() }
    }

    fn prof(id: &str, name: &str, url: &str, key: &str, model: &str) -> Profile {
        Profile {
            id: id.into(),
            name: name.into(),
            api_url: url.into(),
            api_key: key.into(),
            model: model.into(),
            vocab_mode: VocabMode::Auto,
        }
    }

    #[test]
    fn vocab_mode_auto_is_not_written_and_missing_reads_as_auto() {
        let p = prof("stt-1", "a", "u", "k", "m");
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("vocab_mode"), "{json}");
        let old = r#"{"id":"stt-1","name":"a","api_url":"u","api_key":"k","model":"m"}"#;
        assert_eq!(serde_json::from_str::<Profile>(old).unwrap().vocab_mode, VocabMode::Auto);
    }

    #[test]
    fn vocab_mode_always_and_never_round_trip() {
        for (mode, text) in [(VocabMode::Always, "always"), (VocabMode::Never, "never")] {
            let p = Profile { vocab_mode: mode, ..prof("stt-1", "a", "u", "k", "m") };
            let json = serde_json::to_string(&p).unwrap();
            assert!(json.contains(&format!(r#""vocab_mode":"{text}""#)), "{json}");
            assert_eq!(serde_json::from_str::<Profile>(&json).unwrap(), p);
        }
    }

    fn list(active: &str, profiles: Vec<Profile>) -> ProfileList {
        ProfileList { active: active.into(), profiles }
    }

    #[test]
    fn new_default_creates_one_active_profile() {
        let l = ProfileList::new_default(Kind::Stt, &ep("u", "k", "m"));
        assert_eq!(l.profiles.len(), 1);
        assert_eq!(l.profiles[0].id, "stt-1");
        assert_eq!(l.profiles[0].name, "預設");
        assert_eq!(l.profiles[0].endpoint(), ep("u", "k", "m"));
        assert_eq!(l.active, "stt-1");
    }

    #[test]
    fn upsert_assigns_next_id() {
        let mut l = list(
            "llm-1",
            vec![prof("llm-1", "A", "u", "k", "m"), prof("llm-3", "B", "u", "k", "m")],
        );
        let saved = l.upsert(Kind::Llm, prof("", "C", "u", "k", "m")).unwrap();
        assert_eq!(saved.id, "llm-4");
        assert_eq!(l.profiles.len(), 3);
    }

    #[test]
    fn upsert_trims_key_and_name() {
        let mut l = list("stt-1", vec![prof("stt-1", "A", "u", "k", "m")]);
        let saved = l.upsert(Kind::Stt, prof("", "  Groq ", "u", " gsk ", "m")).unwrap();
        assert_eq!(saved.name, "Groq");
        assert_eq!(saved.api_key, "gsk");
    }

    #[test]
    fn upsert_trims_url_and_model() {
        let mut l = list("stt-1", vec![prof("stt-1", "A", "u", "k", "m")]);
        let saved = l.upsert(Kind::Stt, prof("", "B", " https://x/v1 ", "k", " gpt-4o-mini-transcribe ")).unwrap();
        assert_eq!(saved.api_url, "https://x/v1");
        assert_eq!(saved.model, "gpt-4o-mini-transcribe");
    }

    #[test]
    fn upsert_rejects_blank_name() {
        let mut l = list("stt-1", vec![prof("stt-1", "A", "u", "k", "m")]);
        assert_eq!(
            l.upsert(Kind::Stt, prof("", "  ", "u", "k", "m")).unwrap_err(),
            "名稱不可空白"
        );
    }

    #[test]
    fn upsert_rejects_duplicate_name() {
        let mut l = list("stt-1", vec![prof("stt-1", "Groq", "u", "k", "m")]);
        assert_eq!(
            l.upsert(Kind::Stt, prof("", "Groq", "u", "k", "m")).unwrap_err(),
            "已經有名為「Groq」的連線"
        );
        assert!(l.upsert(Kind::Stt, prof("stt-1", "Groq", "u2", "k", "m")).is_ok());
        assert_eq!(l.profiles[0].api_url, "u2");
    }

    #[test]
    fn upsert_unknown_id_is_error() {
        let mut l = list("stt-1", vec![prof("stt-1", "A", "u", "k", "m")]);
        assert_eq!(
            l.upsert(Kind::Stt, prof("stt-9", "B", "u", "k", "m")).unwrap_err(),
            "找不到這組連線，可能已被刪除"
        );
    }

    #[test]
    fn delete_active_is_rejected() {
        let mut l = list(
            "stt-1",
            vec![prof("stt-1", "A", "u", "k", "m"), prof("stt-2", "B", "u", "k", "m")],
        );
        assert_eq!(
            l.delete("stt-1").unwrap_err(),
            "不能刪除使用中的連線，請先把別組設為使用中"
        );
        assert!(l.delete("stt-2").is_ok());
        assert_eq!(l.profiles.len(), 1);
    }

    #[test]
    fn set_active_unknown_id_is_error() {
        let mut l = list("stt-1", vec![prof("stt-1", "A", "u", "k", "m")]);
        assert_eq!(l.set_active("stt-9").unwrap_err(), "找不到這組連線，可能已被刪除");
        assert_eq!(l.active, "stt-1");
    }

    #[test]
    fn reconcile_noop_when_active_matches() {
        let mut l = list("stt-1", vec![prof("stt-1", "A", "u", "k", "m")]);
        let before = l.clone();
        assert!(!l.reconcile(&ep("u", " k ", "m")));
        assert_eq!(l, before);
    }

    #[test]
    fn reconcile_switches_to_matching_profile() {
        let mut l = list(
            "stt-1",
            vec![prof("stt-1", "A", "u1", "k1", "m1"), prof("stt-2", "B", "u2", "k2", "m2")],
        );
        assert!(l.reconcile(&ep("u2", "k2", "m2")));
        assert_eq!(l.active, "stt-2");
        assert_eq!(l.profiles[0].endpoint(), ep("u1", "k1", "m1"));
        assert_eq!(l.profiles[1].endpoint(), ep("u2", "k2", "m2"));
    }

    #[test]
    fn reconcile_prefers_active_when_duplicates() {
        let mut l = list(
            "stt-1",
            vec![prof("stt-1", "A", "u", "k", "m"), prof("stt-2", "B", "u", "k", "m")],
        );
        assert!(!l.reconcile(&ep("u", "k", "m")));
        assert_eq!(l.active, "stt-1");
    }

    #[test]
    fn reconcile_overwrites_active_when_nothing_matches() {
        let mut l = list(
            "stt-1",
            vec![prof("stt-1", "A", "u1", "k1", "m1"), prof("stt-2", "B", "u2", "k2", "m2")],
        );
        assert!(l.reconcile(&ep("u3", "k3", "m3")));
        assert_eq!(l.active, "stt-1");
        assert_eq!(l.profiles[0], prof("stt-1", "A", "u3", "k3", "m3"));
        assert_eq!(l.profiles[1], prof("stt-2", "B", "u2", "k2", "m2"));
    }

    #[test]
    fn reconcile_fixes_dangling_active() {
        let mut l = list("stt-9", vec![prof("stt-1", "A", "u1", "k1", "m1")]);
        assert!(l.reconcile(&ep("u3", "k3", "m3")));
        assert_eq!(l.active, "stt-1");
        assert_eq!(l.profiles[0].endpoint(), ep("u3", "k3", "m3"));
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vt-profiles-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn missing_file_creates_default_from_flat() {
        let d = temp_dir("missing");
        let got = load_or_init(&d, &ep("su", "sk", "sm"), &ep("lu", "lk", "lm"));
        assert!(got.changed);
        assert_eq!(got.notice, None);
        assert_eq!(got.profiles.stt.profiles[0].name, "預設");
        assert_eq!(got.profiles.stt.active_profile().unwrap().endpoint(), ep("su", "sk", "sm"));
        assert_eq!(got.profiles.llm.active_profile().unwrap().endpoint(), ep("lu", "lk", "lm"));
    }

    #[test]
    fn existing_file_round_trips() {
        let d = temp_dir("roundtrip");
        let p = Profiles {
            stt: list(
                "stt-2",
                vec![prof("stt-1", "A", "u1", "k1", "m1"), prof("stt-2", "B", "u2", "k2", "m2")],
            ),
            llm: list("llm-1", vec![prof("llm-1", "C", "u3", "k3", "m3")]),
        };
        write(&d, &p).unwrap();
        let got = load_or_init(&d, &ep("u2", "k2", "m2"), &ep("u3", "k3", "m3"));
        assert!(!got.changed);
        assert_eq!(got.profiles, p);
    }

    #[test]
    fn empty_list_is_rebuilt_from_flat_fields() {
        let d = temp_dir("empty");
        let p = Profiles {
            stt: ProfileList::default(),
            llm: list("llm-1", vec![prof("llm-1", "C", "u3", "k3", "m3")]),
        };
        write(&d, &p).unwrap();
        let got = load_or_init(&d, &ep("su", "sk", "sm"), &ep("u3", "k3", "m3"));
        assert!(got.changed);
        assert_eq!(got.profiles.stt.profiles[0].name, "預設");
        assert_eq!(got.profiles.stt.active_profile().unwrap().endpoint(), ep("su", "sk", "sm"));
        assert_eq!(got.profiles.llm, p.llm);
    }

    #[test]
    fn broken_file_is_kept_and_rebuilt() {
        let d = temp_dir("broken");
        std::fs::write(d.join(PROFILES_FILE), "{not json").unwrap();
        let got = load_or_init(&d, &ep("su", "sk", "sm"), &ep("lu", "lk", "lm"));
        assert!(got.changed);
        assert!(got.notice.as_deref().unwrap().contains("api_profiles.broken.json"));
        assert_eq!(std::fs::read_to_string(d.join(BROKEN_FILE)).unwrap(), "{not json");
        assert_eq!(got.profiles.stt.profiles[0].name, "預設");
    }

    #[test]
    fn flat_fields_from_old_version_win() {
        let d = temp_dir("oldwins");
        let p = Profiles {
            stt: list("stt-1", vec![prof("stt-1", "A", "u", "old", "m")]),
            llm: list("llm-1", vec![prof("llm-1", "C", "u3", "k3", "m3")]),
        };
        write(&d, &p).unwrap();
        let got = load_or_init(&d, &ep("u", "new", "m"), &ep("u3", "k3", "m3"));
        assert!(got.changed);
        assert_eq!(got.profiles.stt.profiles[0].api_key, "new");
    }

    #[test]
    fn precheck_reports_missing_fields() {
        assert_eq!(precheck(&prof("", "A", "u", " ", "m")).as_deref(), Some("尚未填 API Key"));
        assert_eq!(precheck(&prof("", "A", "", "k", "m")).as_deref(), Some("尚未填 API URL"));
        assert_eq!(precheck(&prof("", "A", "u", "k", " ")).as_deref(), Some("尚未填模型名稱"));
        assert_eq!(precheck(&prof("", "A", "u", "k", "m")), None);
    }
}
