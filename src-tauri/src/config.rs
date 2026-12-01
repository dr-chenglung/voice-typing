//! 設定檔讀取/儲存（規格第 7 節）。
//! 從 config.toml 讀取；API key 一律透過設定視窗填入，不支援環境變數、不硬編碼。
//! 權威存放位置是 `app_config_dir()`（Windows: `%APPDATA%\<identifier>\config.toml`），
//! 因為安裝後執行檔所在目錄通常沒有寫入權限；讀取時向後相容舊版（執行檔旁/當前目錄）的設定檔。

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

use crate::profiles::{self, Endpoint, Kind, ProfileList, Profiles};

/// 自訂整理提示詞的檔名，放在 `app_config_dir()`。獨立於 config.toml：舊版 0.2.x 存檔時
/// 會洗掉它不認得的欄位，文字放在另一個檔案才不會因為切回舊版而遺失。
const CUSTOM_PROMPT_FILE: &str = "custom_prompt.txt";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub stt_api_key: String,
    #[serde(default = "default_stt_api_url")]
    pub stt_api_url: String,
    #[serde(default = "default_stt")]
    pub stt_model: String,

    #[serde(default)]
    pub llm_api_key: String,
    #[serde(default = "default_llm_api_url")]
    pub llm_api_url: String,
    #[serde(default = "default_llm")]
    pub llm_model: String,

    #[serde(default = "default_true")]
    pub enable_correction: bool,
    #[serde(default = "default_hotkey")]
    pub hotkey: String,

    /// 個人詞彙表：常用專有名詞，逗號或換行分隔。空字串＝不啟用。
    /// 同時用於 STT（Whisper `prompt` 參數，引導拼字）與 LLM 校正提示（修正音譯/誤辨）。
    #[serde(default)]
    pub vocabulary: String,
    /// 智慧排版（opt-in，預設關閉）：開啟時長內容允許分段/條列並輕度濃縮成要點；
    /// 關閉時維持「只做輕度清理、不條列」的原規則。
    #[serde(default)]
    pub enable_formatting: bool,
    /// 翻譯輸出的目標語言（英文語言名稱，如 "English"／"Japanese"／"Traditional Chinese"）。
    /// 只決定「翻成什麼」，是否翻譯由 `translate_mode_active` 決定，與此欄位無關。
    #[serde(default = "default_target_language")]
    pub target_language: String,
    /// 翻譯模式開關：開啟時，下一次用熱鍵開始的錄音會被翻譯成 target_language，
    /// 而非一般校正。開始錄音當下讀取，不需要重啟程式即可生效。
    #[serde(default)]
    pub translate_mode_active: bool,
    /// 整理風格選「自訂」：用 `custom_prompt` 取代內建提示詞。只存這個開關，文字不放 config.toml。
    #[serde(default)]
    pub use_custom_prompt: bool,
    /// 自訂提示詞全文，啟動時從 `custom_prompt.txt` 載入；`#[serde(skip)]` 讓它不會寫進 config.toml。
    #[serde(skip)]
    pub custom_prompt: String,
    /// 多組 API 連線清單，存在 `api_profiles.json`（不進 config.toml，理由同 `custom_prompt`）。
    /// 上面的 `stt_*`／`llm_*` 六個欄位永遠等於各自「使用中」那組，由 `sync_active` 同步。
    #[serde(skip)]
    pub profiles: Profiles,
    /// 載入時發生、需要讓使用者知道的事（例如連線設定檔壞掉已重建），由 main.rs 發通知。
    #[serde(skip)]
    pub startup_notice: Option<String>,
}

fn default_stt_api_url() -> String {
    "https://api.groq.com/openai/v1/audio/transcriptions".to_string()
}
fn default_llm_api_url() -> String {
    "https://api.groq.com/openai/v1/chat/completions".to_string()
}
fn default_stt() -> String {
    "whisper-large-v3".to_string()
}
fn default_llm() -> String {
    "openai/gpt-oss-120b".to_string()
}
fn default_true() -> bool {
    true
}
fn default_hotkey() -> String {
    "right_alt".to_string()
}
fn default_target_language() -> String {
    "English".to_string()
}

impl Config {
    /// 依序找 app_config_dir/config.toml（權威位置）→ 執行檔目錄 → 當前目錄；
    /// 找不到則全用預設值。
    pub fn load(app: &AppHandle) -> Result<Self> {
        let mut cfg: Config = match find_config(app) {
            Some(path) => {
                let s = std::fs::read_to_string(&path)
                    .with_context(|| format!("讀取設定檔失敗: {}", path.display()))?;
                println!("[config] 載入設定檔: {}", path.display());
                toml::from_str(&s).with_context(|| "設定檔格式錯誤（config.toml）")?
            }
            None => {
                println!("[config] 找不到 config.toml，使用預設值（API key 需在設定視窗填入）");
                // 空字串解析即得到全部 serde 預設值。
                toml::from_str("").unwrap()
            }
        };
        if let Ok(dir) = config_dir(app) {
            cfg.custom_prompt = read_custom_prompt(&dir);
            let loaded = profiles::load_or_init(&dir, &cfg.endpoint(Kind::Stt), &cfg.endpoint(Kind::Llm));
            cfg.profiles = loaded.profiles;
            cfg.startup_notice = loaded.notice;
            if loaded.changed {
                if let Err(e) = profiles::write(&dir, &cfg.profiles) {
                    eprintln!("[config] 寫入連線設定檔失敗：{e}");
                }
            }
        } else {
            cfg.profiles = Profiles {
                stt: ProfileList::new_default(Kind::Stt, &cfg.endpoint(Kind::Stt)),
                llm: ProfileList::new_default(Kind::Llm, &cfg.endpoint(Kind::Llm)),
            };
        }
        if cfg.normalize_custom_prompt() {
            eprintln!("[config] use_custom_prompt 為開啟，但找不到自訂提示詞（custom_prompt.txt），已暫時改用內建風格");
        }
        Ok(cfg)
    }

    /// 開關是開的但自訂文字是空的（檔案被刪、只備份了 config.toml、檔案壞掉）：在記憶體中把開關關掉，
    /// 讓設定頁顯示與實際行為（退回內建風格）一致；否則每一頁存檔都會被「自訂提示詞還是空的」擋下。
    /// 不寫回檔案，下次任何頁面存檔時才一併更新。回傳是否有修正。
    pub fn normalize_custom_prompt(&mut self) -> bool {
        if self.use_custom_prompt && self.custom_prompt.trim().is_empty() {
            self.use_custom_prompt = false;
            true
        } else {
            false
        }
    }

    /// 執行時真正要用的自訂提示詞：必須選了「自訂」**而且**文字非空白才回 `Some`。
    /// 選了自訂但文字不見了（檔案被刪、被清空）時回 `None`，由呼叫端退回內建風格，
    /// 避免把空的 system prompt 送給模型。
    /// 目前的 AI 潤飾模式名稱，與設定頁（`ui/app/lib/settings.js` 的 `modeLabel`）用語相同：
    /// 不使用 AI 潤飾／基本型／積極型／自訂／翻譯 → 目標語言。托盤提示與啟動說明都用這個。
    pub fn mode_label(&self) -> String {
        if self.translate_mode_active {
            // 翻譯有開智慧排版時標註「積極型」，與設定頁勾選框的名稱一致。
            if self.enable_formatting {
                format!("翻譯 → {}（積極型）", self.target_language)
            } else {
                format!("翻譯 → {}", self.target_language)
            }
        } else if !self.enable_correction {
            "不使用 AI 潤飾".to_string()
        } else if self.use_custom_prompt {
            "自訂".to_string()
        } else if self.enable_formatting {
            "積極型".to_string()
        } else {
            "基本型".to_string()
        }
    }

    pub fn active_custom_prompt(&self) -> Option<&str> {
        if self.use_custom_prompt && !self.custom_prompt.trim().is_empty() {
            Some(self.custom_prompt.as_str())
        } else {
            None
        }
    }

    /// 取得 STT API key：讀 config.toml 的 stt_api_key。
    pub fn resolve_stt_api_key(&self) -> Result<String> {
        resolve_key(&self.stt_api_key, "STT")
    }

    /// 取得 LLM 校正 API key：讀 config.toml 的 llm_api_key。
    pub fn resolve_llm_api_key(&self) -> Result<String> {
        resolve_key(&self.llm_api_key, "LLM 校正")
    }

    /// 寫入 app_config_dir/config.toml（設定視窗存檔用，從此成為權威位置）。
    pub fn save(&self, app: &AppHandle) -> Result<()> {
        let path = config_path(app)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("建立設定目錄失敗: {}", parent.display()))?;
        }
        let s = toml::to_string_pretty(self).context("設定序列化失敗")?;
        std::fs::write(&path, s).with_context(|| format!("寫入設定檔失敗: {}", path.display()))?;
        println!("[config] 已儲存設定檔: {}", path.display());
        // 順序固定：先 config.toml 再連線清單。中途中斷時，下次啟動的對帳會發現單組欄位
        // 等於清單中的另一組而自動切過去（見 `ProfileList::reconcile`）。
        profiles::write(&config_dir(app)?, &self.profiles)?;
        Ok(())
    }

    /// 某種類目前生效的三個值（就是 config.toml 的單組欄位）。
    pub fn endpoint(&self, kind: Kind) -> Endpoint {
        match kind {
            Kind::Stt => Endpoint {
                api_url: self.stt_api_url.clone(),
                api_key: self.stt_api_key.clone(),
                model: self.stt_model.clone(),
            },
            Kind::Llm => Endpoint {
                api_url: self.llm_api_url.clone(),
                api_key: self.llm_api_key.clone(),
                model: self.llm_model.clone(),
            },
        }
    }

    pub fn set_endpoint(&mut self, kind: Kind, e: &Endpoint) {
        let (url, key, model) = match kind {
            Kind::Stt => (&mut self.stt_api_url, &mut self.stt_api_key, &mut self.stt_model),
            Kind::Llm => (&mut self.llm_api_url, &mut self.llm_api_key, &mut self.llm_model),
        };
        *url = e.api_url.clone();
        *key = e.api_key.trim().to_string();
        *model = e.model.clone();
    }

    /// 把清單中「使用中」那組寫進單組欄位。這是單組欄位唯一的寫入點（啟動對帳除外，那時方向相反）。
    pub fn sync_active(&mut self, kind: Kind) {
        if let Some(e) = self.profiles.get(kind).active_profile().map(|p| p.endpoint()) {
            self.set_endpoint(kind, &e);
        }
    }
}

fn resolve_key(from_cfg: &str, label: &str) -> Result<String> {
    let from_cfg = from_cfg.trim();
    if !from_cfg.is_empty() {
        return Ok(from_cfg.to_string());
    }
    bail!("找不到{label} API key：請在設定視窗填入");
}

/// 設定資料夾（Windows：`%APPDATA%\com.clhuang.voicetyping`），config.toml 與自訂提示詞都放這裡。
pub fn config_dir(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_config_dir()
        .context("無法取得設定目錄（app_config_dir）")
}

pub fn config_path(app: &AppHandle) -> Result<PathBuf> {
    Ok(config_dir(app)?.join("config.toml"))
}

/// 讀自訂提示詞；檔案不存在或讀不到都當作沒有（回空字串）。
/// 「不存在」是正常情況（還沒寫過），「存在卻讀不到」（權限、非 UTF-8 等）要留下 log，免得無聲消失。
pub fn read_custom_prompt(dir: &Path) -> String {
    let path = dir.join(CUSTOM_PROMPT_FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            eprintln!("[config] 讀取自訂提示詞失敗（{}）：{e}", path.display());
            String::new()
        }
    }
}

/// 寫自訂提示詞；資料夾還不存在時先建立。
pub fn write_custom_prompt(dir: &Path, text: &str) -> Result<()> {
    std::fs::create_dir_all(dir)
        .with_context(|| format!("建立設定目錄失敗: {}", dir.display()))?;
    let path = dir.join(CUSTOM_PROMPT_FILE);
    std::fs::write(&path, text).with_context(|| format!("寫入自訂提示詞失敗: {}", path.display()))
}

fn find_config(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(dir) = app.path().app_config_dir() {
        let p = dir.join("config.toml");
        if p.exists() {
            return Some(p);
        }
    }
    // 向後相容：設定視窗導入前，使用者習慣手改的位置。
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("config.toml");
            if p.exists() {
                return Some(p);
            }
        }
    }
    let cwd = PathBuf::from("config.toml");
    if cwd.exists() {
        return Some(cwd);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{Endpoint, Kind, Profile, ProfileList};

    fn prof(id: &str, url: &str, key: &str, model: &str) -> Profile {
        Profile {
            id: id.into(),
            name: id.into(),
            api_url: url.into(),
            api_key: key.into(),
            model: model.into(),
            vocab_mode: Default::default(),
        }
    }

    #[test]
    fn config_toml_has_no_profile_fields() {
        let mut cfg: Config = toml::from_str("").unwrap();
        cfg.profiles.stt = ProfileList { active: "stt-1".into(), profiles: vec![prof("stt-1", "u", "k", "m")] };
        cfg.startup_notice = Some("x".into());
        let s = toml::to_string_pretty(&cfg).unwrap();
        assert!(!s.contains("profiles"));
        assert!(!s.contains("startup_notice"));
        assert!(!s.contains("stt-1"));
    }

    #[test]
    fn sync_active_copies_active_profile_into_flat_fields() {
        let mut cfg: Config = toml::from_str("").unwrap();
        let stt_before = cfg.endpoint(Kind::Stt);
        cfg.profiles.llm = ProfileList {
            active: "llm-2".into(),
            profiles: vec![prof("llm-1", "u1", "k1", "m1"), prof("llm-2", "u2", "k2", "m2")],
        };
        cfg.sync_active(Kind::Llm);
        assert_eq!(cfg.llm_api_url, "u2");
        assert_eq!(cfg.llm_api_key, "k2");
        assert_eq!(cfg.llm_model, "m2");
        assert_eq!(cfg.endpoint(Kind::Stt), stt_before);
        assert_eq!(
            cfg.endpoint(Kind::Llm),
            Endpoint { api_url: "u2".into(), api_key: "k2".into(), model: "m2".into() }
        );
    }

    #[test]
    fn mode_label_matches_settings_page_wording() {
        let mut cfg: Config = toml::from_str("").unwrap();
        cfg.translate_mode_active = false;
        cfg.enable_correction = false;
        assert_eq!(cfg.mode_label(), "不使用 AI 潤飾");
        cfg.enable_correction = true;
        cfg.enable_formatting = false;
        cfg.use_custom_prompt = false;
        assert_eq!(cfg.mode_label(), "基本型");
        cfg.enable_formatting = true;
        assert_eq!(cfg.mode_label(), "積極型");
        cfg.use_custom_prompt = true;
        assert_eq!(cfg.mode_label(), "自訂");
        cfg.translate_mode_active = true;
        cfg.target_language = "Japanese".into();
        assert_eq!(cfg.mode_label(), "翻譯 → Japanese（積極型）");
        cfg.enable_formatting = false;
        assert_eq!(cfg.mode_label(), "翻譯 → Japanese");
    }

    #[test]
    fn target_language_default_is_english() {
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.target_language, "English");
    }

    #[test]
    fn translate_mode_active_defaults_to_false() {
        let cfg: Config = toml::from_str("").unwrap();
        assert!(!cfg.translate_mode_active);
    }

    #[test]
    fn translate_mode_active_round_trips_through_toml() {
        let mut cfg: Config = toml::from_str("").unwrap();
        cfg.translate_mode_active = true;
        let s = toml::to_string_pretty(&cfg).unwrap();
        let back: Config = toml::from_str(&s).unwrap();
        assert!(back.translate_mode_active);
    }

    fn unique_temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("voicetyping-test-{tag}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn use_custom_prompt_defaults_to_false() {
        let cfg: Config = toml::from_str("").unwrap();
        assert!(!cfg.use_custom_prompt);
    }

    /// 自訂提示詞的文字只存在獨立檔案，不進 config.toml：舊版 0.2.x 存檔時會洗掉它不認得的欄位。
    #[test]
    fn custom_prompt_text_is_never_written_into_config_toml() {
        let mut cfg: Config = toml::from_str("").unwrap();
        cfg.use_custom_prompt = true;
        cfg.custom_prompt = "秘密提示詞".to_string();
        let s = toml::to_string_pretty(&cfg).unwrap();
        assert!(!s.contains("秘密提示詞"));
        assert!(s.contains("use_custom_prompt = true"));
    }

    #[test]
    fn custom_prompt_file_round_trips_and_missing_file_reads_as_empty() {
        let dir = unique_temp_dir("prompt");
        assert_eq!(read_custom_prompt(&dir), "");
        write_custom_prompt(&dir, "第一行\n第二行").unwrap();
        assert_eq!(read_custom_prompt(&dir), "第一行\n第二行");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 設定檔寫著「自訂」但自訂文字讀不到（只備份了 config.toml、檔案被刪或壞掉）：啟動時要在記憶體中把
    /// 開關關掉，否則每一頁的存檔都會被「自訂提示詞還是空的」擋下，使用者還找不到原因。
    #[test]
    fn normalize_custom_prompt_turns_the_flag_off_when_the_text_is_missing() {
        let mut cfg: Config = toml::from_str("").unwrap();
        for (flag, text, flag_after, changed) in [
            (true, "", false, true),
            (true, "  \n", false, true),
            (true, "我的提示詞", true, false),
            (false, "", false, false),
        ] {
            cfg.use_custom_prompt = flag;
            cfg.custom_prompt = text.to_string();
            assert_eq!(cfg.normalize_custom_prompt(), changed, "flag={flag} text={text:?}");
            assert_eq!(cfg.use_custom_prompt, flag_after, "flag={flag} text={text:?}");
        }
    }

    /// 檔案存在卻讀不到（這裡用「同名資料夾」模擬）不能 panic，當作沒有文字。
    #[test]
    fn unreadable_custom_prompt_file_reads_as_empty() {
        let dir = unique_temp_dir("unreadable");
        std::fs::create_dir_all(dir.join("custom_prompt.txt")).unwrap();
        assert_eq!(read_custom_prompt(&dir), "");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 選了自訂但文字不見了或是空的，執行時必須退回內建風格，不能把空的 system prompt 送出去。
    #[test]
    fn active_custom_prompt_requires_flag_and_text() {
        let mut cfg: Config = toml::from_str("").unwrap();
        for (flag, text, expected) in [
            (false, "x", None),
            (true, "", None),
            (true, "  \n", None),
            (true, "x", Some("x")),
        ] {
            cfg.use_custom_prompt = flag;
            cfg.custom_prompt = text.to_string();
            assert_eq!(cfg.active_custom_prompt(), expected, "flag={flag} text={text:?}");
        }
    }
}
