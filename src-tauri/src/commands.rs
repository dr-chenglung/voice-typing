//! 設定視窗用的 IPC commands（規格新增功能）。
//! API key 會明文回傳前端（2026-10 使用者要求）：設定頁預設以圓點遮住、按眼睛按鈕才顯示。
//! 原本只回報「是否已設定」、欄位永遠空白，使用者看不出已填哪一把而困惑；金鑰本來就以
//! 明文存在 %APPDATA% 的 config.toml，前端遮不遮對安全性影響不大。連線清單（`save_profile`）以欄位
//! 內容為準，留空代表清除金鑰。

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::config::Config;
use crate::history::{self, HistoryEntry};
use crate::profiles::{Kind, Profile, ProfileList};
use crate::transcribe;
use crate::tray;
use crate::vocab::VocabFallback;

#[derive(Serialize)]
pub struct ConfigView {
    pub stt_api_key: String,
    pub stt_api_url: String,
    pub stt_model: String,

    pub llm_api_key: String,
    pub llm_api_url: String,
    pub llm_model: String,

    pub enable_correction: bool,
    pub hotkey: String,

    pub vocabulary: String,
    pub enable_formatting: bool,
    /// 整理風格選「自訂」（文字另存於 custom_prompt.txt，見 `save_custom_prompt`）。
    pub use_custom_prompt: bool,

    pub target_language: String,
    pub translate_mode_active: bool,
}

#[derive(Deserialize)]
pub struct ConfigUpdate {
    pub enable_correction: bool,
    pub hotkey: String,

    pub vocabulary: String,
    pub enable_formatting: bool,
    /// 整理風格選「自訂」（文字另存於 custom_prompt.txt，見 `save_custom_prompt`）。
    pub use_custom_prompt: bool,

    pub target_language: String,
    pub translate_mode_active: bool,
}

#[tauri::command]
pub fn get_config(cfg: State<'_, Arc<Mutex<Config>>>) -> ConfigView {
    let c = cfg.lock().unwrap();
    ConfigView {
        stt_api_key: c.stt_api_key.clone(),
        stt_api_url: c.stt_api_url.clone(),
        stt_model: c.stt_model.clone(),
        llm_api_key: c.llm_api_key.clone(),
        llm_api_url: c.llm_api_url.clone(),
        llm_model: c.llm_model.clone(),
        enable_correction: c.enable_correction,
        hotkey: c.hotkey.clone(),
        vocabulary: c.vocabulary.clone(),
        enable_formatting: c.enable_formatting,
        use_custom_prompt: c.use_custom_prompt,
        target_language: c.target_language.clone(),
        translate_mode_active: c.translate_mode_active,
    }
}

/// 驗證主熱鍵設定：必須能被 `hotkey::parse_key` 解析，否則下次啟動會 panic（見 `main.rs`）。
fn validate_main_hotkey(hotkey: &str) -> Result<(), String> {
    match crate::hotkey::parse_key(hotkey.trim()) {
        Some(_) => Ok(()),
        None => Err(format!("無法辨識的熱鍵設定: {hotkey:?}")),
    }
}

/// 驗證目標語言：不可留空，否則翻譯 system prompt 會組出「翻譯成【】」這種壞掉的提示詞
/// （見 `transcribe::build_translate_system_prompt` 的防呆 fallback，這裡是第一道防線）。
fn validate_target_language(target_language: &str) -> Result<(), String> {
    if target_language.trim().is_empty() {
        Err("目標語言不可留空".to_string())
    } else {
        Ok(())
    }
}

/// 存檔前的全部驗證，依序執行、任何一項失敗就整體拒絕存檔（不修改任何設定狀態）。
fn validate_config_update(update: &ConfigUpdate) -> Result<(), String> {
    validate_main_hotkey(&update.hotkey)?;
    validate_target_language(&update.target_language)?;
    Ok(())
}

#[tauri::command]
pub fn save_config(
    app: AppHandle,
    cfg: State<'_, Arc<Mutex<Config>>>,
    update: ConfigUpdate,
) -> Result<(), String> {
    validate_config_update(&update)?;
    let snapshot = {
        let mut c = cfg.lock().unwrap();
        // 選「自訂」但自訂文字還是空的：整個存檔拒絕、不改任何設定。
        validate_custom_prompt(update.use_custom_prompt, &c.custom_prompt)?;
        apply_update(&mut c, update);
        c.clone()
    };
    snapshot.save(&app).map_err(|e| e.to_string())?;
    // 已放掉 Config 的鎖才呼叫托盤 API（鎖的順序規則見 CLAUDE.md）。
    // 同步托盤選單的「翻譯模式」勾選狀態；閒置時一併更新提示文字。
    tray::refresh_mode(&app, snapshot.translate_mode_active, &snapshot.mode_label());
    Ok(())
}

/// 把設定頁的一般欄位套用到 `Config`。API 連線（`stt_*`／`llm_*`）不在這裡：它們只能經由
/// 連線清單的指令修改，否則其他頁用舊畫面存檔時會把剛切換的使用中連線蓋回舊值。
fn apply_update(c: &mut Config, update: ConfigUpdate) {
    c.enable_correction = update.enable_correction;
    c.hotkey = update.hotkey;
    c.vocabulary = update.vocabulary;
    c.enable_formatting = update.enable_formatting;
    c.use_custom_prompt = update.use_custom_prompt;
    c.target_language = update.target_language;
    c.translate_mode_active = update.translate_mode_active;
}

/// 修改某種類的連線清單；成功後把使用中那組同步進單組欄位（`Config::sync_active`）。
/// 失敗時 `f` 不會改動清單（`ProfileList` 的方法都是先檢查再修改），設定維持原樣。
fn apply_profile_change<R>(
    c: &mut Config,
    kind: Kind,
    f: impl FnOnce(&mut ProfileList) -> Result<R, String>,
) -> Result<R, String> {
    let r = f(c.profiles.get_mut(kind))?;
    c.sync_active(kind);
    Ok(r)
}

/// 共用流程：鎖內修改並複製快照、放鎖後再存檔（鎖的順序規則見 CLAUDE.md）。
fn change_profiles<R>(
    app: &AppHandle,
    cfg: &State<'_, Arc<Mutex<Config>>>,
    kind: Kind,
    f: impl FnOnce(&mut ProfileList) -> Result<R, String>,
) -> Result<R, String> {
    let (r, snapshot) = {
        let mut c = cfg.lock().unwrap();
        let r = apply_profile_change(&mut c, kind, f)?;
        (r, c.clone())
    };
    snapshot.save(app).map_err(|e| e.to_string())?;
    Ok(r)
}

#[tauri::command]
pub fn list_profiles(cfg: State<'_, Arc<Mutex<Config>>>, kind: Kind) -> ProfileList {
    cfg.lock().unwrap().profiles.get(kind).clone()
}

#[tauri::command]
pub fn save_profile(
    app: AppHandle,
    cfg: State<'_, Arc<Mutex<Config>>>,
    fallback: State<'_, VocabFallback>,
    kind: Kind,
    profile: Profile,
) -> Result<Profile, String> {
    let saved = change_profiles(&app, &cfg, kind, |l| l.upsert(kind, profile))?;
    // 使用者明確指定送或不送，「自動」記住的結果就不再適用；之後改回自動會重新試一次。
    if !saved.vocab_mode.is_auto() {
        fallback.forget(&saved.id);
    }
    Ok(saved)
}

/// 本次執行中被「自動」判定為帶詞彙會辨識出亂碼的 STT 連線 id（設定頁顯示提示用）。
#[tauri::command]
pub fn vocab_fallbacks(cfg: State<'_, Arc<Mutex<Config>>>, fallback: State<'_, VocabFallback>) -> Vec<String> {
    let profiles = cfg.lock().unwrap().profiles.stt.profiles.clone();
    fallback.remembered_ids(&profiles)
}

#[tauri::command]
pub fn delete_profile(
    app: AppHandle,
    cfg: State<'_, Arc<Mutex<Config>>>,
    kind: Kind,
    id: String,
) -> Result<(), String> {
    change_profiles(&app, &cfg, kind, |l| l.delete(&id))
}

#[tauri::command]
pub fn set_active_profile(
    app: AppHandle,
    cfg: State<'_, Arc<Mutex<Config>>>,
    kind: Kind,
    id: String,
) -> Result<(), String> {
    change_profiles(&app, &cfg, kind, |l| l.set_active(&id))
}

/// 測試連線的結果，只顯示在設定頁、不發系統通知。
#[derive(Serialize)]
pub struct TestResult {
    pub ok: bool,
    pub elapsed_ms: u64,
    pub message: String,
}

impl TestResult {
    fn fail(elapsed_ms: u64, message: String) -> Self {
        TestResult { ok: false, elapsed_ms, message }
    }
}

/// 用表單上目前的值實際呼叫一次 API（不必先存檔）。STT 送 1 秒靜音、LLM 送一句短句；
/// 只看請求是否成功，不看回傳內容（靜音可能回空字串或幻覺文字，都不代表失敗）。
#[tauri::command]
pub async fn test_profile(kind: Kind, profile: Profile) -> TestResult {
    if let Some(msg) = crate::profiles::precheck(&profile) {
        return TestResult::fail(0, msg);
    }
    let client = match transcribe::build_client() {
        Ok(c) => c,
        Err(e) => return TestResult::fail(0, e.to_string()),
    };
    let key = profile.api_key.trim();
    let started = std::time::Instant::now();
    let result = match kind {
        Kind::Stt => match crate::audio::silent_wav(1000) {
            Ok(wav) => transcribe::transcribe(&client, key, &profile.api_url, &profile.model, "", wav)
                .await
                .map(|_| ()),
            Err(e) => Err(e),
        },
        Kind::Llm => transcribe::test_chat(&client, key, &profile.api_url, &profile.model).await,
    };
    let elapsed_ms = started.elapsed().as_millis() as u64;
    match result {
        Ok(()) => TestResult { ok: true, elapsed_ms, message: "連線成功".to_string() },
        Err(e) => TestResult::fail(elapsed_ms, e.to_string()),
    }
}

/// 選「自訂」時，自訂提示詞不可是空的（空白也算空），否則存檔會讓整理步驟送出空的 system prompt。
pub fn validate_custom_prompt(use_custom: bool, custom_prompt: &str) -> Result<(), String> {
    if use_custom && custom_prompt.trim().is_empty() {
        Err("自訂提示詞還是空的，請先寫內容，或按「從基本型複製」".to_string())
    } else {
        Ok(())
    }
}

/// 設定頁「AI 整理風格」要顯示的提示詞：內建兩種為實際送出的文字（不含個人詞彙表段），
/// 另附目前存的自訂提示詞。
#[derive(Serialize)]
pub struct StylePrompts {
    pub basic: String,
    pub active: String,
    pub custom: String,
}

#[tauri::command]
pub fn get_style_prompts(cfg: State<'_, Arc<Mutex<Config>>>) -> StylePrompts {
    let custom = cfg.lock().unwrap().custom_prompt.clone();
    StylePrompts {
        basic: transcribe::builtin_prompt(false),
        active: transcribe::builtin_prompt(true),
        custom,
    }
}

/// 存自訂提示詞（獨立檔案，不寫進 config.toml）。目前正選著「自訂」時不可存成空白。
#[tauri::command]
pub fn save_custom_prompt(
    app: AppHandle,
    cfg: State<'_, Arc<Mutex<Config>>>,
    text: String,
) -> Result<(), String> {
    let use_custom = cfg.lock().unwrap().use_custom_prompt;
    validate_custom_prompt(use_custom, &text)?;
    let dir = crate::config::config_dir(&app).map_err(|e| e.to_string())?;
    crate::config::write_custom_prompt(&dir, &text).map_err(|e| e.to_string())?;
    cfg.lock().unwrap().custom_prompt = text;
    Ok(())
}

#[tauri::command]
pub fn get_history(app: AppHandle) -> Vec<HistoryEntry> {
    history::load(&app)
}

#[tauri::command]
pub fn clear_history(app: AppHandle) -> Result<(), String> {
    history::clear(&app).map_err(|e| e.to_string())?;
    let _ = app.emit_to(crate::tray::MAIN_WINDOW, "history-cleared", ());
    Ok(())
}

/// 設定檔的完整路徑，一般設定頁顯示用。
#[tauri::command]
pub fn get_config_path(app: AppHandle) -> Result<String, String> {
    crate::config::config_path(&app)
        .map(|p| p.display().to_string())
        .map_err(|e| e.to_string())
}

/// 用檔案總管開啟設定檔所在的資料夾，方便備份。資料夾還不存在時先建立。
#[tauri::command]
pub fn open_config_folder(app: AppHandle) -> Result<(), String> {
    let path = crate::config::config_path(&app).map_err(|e| e.to_string())?;
    let dir = path.parent().ok_or("無法取得設定資料夾")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer")
        .arg(dir)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_main_hotkey_accepts_known_key() {
        assert!(validate_main_hotkey("right_ctrl").is_ok());
    }

    #[test]
    fn validate_main_hotkey_rejects_unparseable() {
        assert!(validate_main_hotkey("caps_lock").is_err());
    }

    #[test]
    fn validate_target_language_rejects_empty() {
        assert!(validate_target_language("").is_err());
    }

    #[test]
    fn validate_target_language_rejects_whitespace_only() {
        assert!(validate_target_language("   ").is_err());
    }

    #[test]
    fn validate_target_language_accepts_non_empty() {
        assert!(validate_target_language("English").is_ok());
    }

    fn sample_update(hotkey: &str, target_language: &str, translate_mode_active: bool) -> ConfigUpdate {
        ConfigUpdate {
            enable_correction: true,
            hotkey: hotkey.to_string(),
            vocabulary: String::new(),
            enable_formatting: false,
            use_custom_prompt: false,
            target_language: target_language.to_string(),
            translate_mode_active,
        }
    }

    #[test]
    fn validate_custom_prompt_accepts_off_with_empty_text() {
        assert!(validate_custom_prompt(false, "").is_ok());
    }

    #[test]
    fn validate_custom_prompt_rejects_on_with_empty_text() {
        assert!(validate_custom_prompt(true, "").is_err());
    }

    #[test]
    fn validate_custom_prompt_rejects_on_with_whitespace_only() {
        assert!(validate_custom_prompt(true, "  \n\t ").is_err());
    }

    #[test]
    fn validate_custom_prompt_accepts_on_with_text() {
        assert!(validate_custom_prompt(true, "我的提示詞").is_ok());
    }

    #[test]
    fn validate_config_update_rejects_unparseable_main_hotkey() {
        let update = sample_update("caps_lock", "English", false);
        assert!(validate_config_update(&update).is_err());
    }

    #[test]
    fn validate_config_update_rejects_empty_target_language() {
        let update = sample_update("right_alt", "   ", false);
        assert!(validate_config_update(&update).is_err());
    }

    #[test]
    fn validate_config_update_accepts_valid_update() {
        let update = sample_update("right_alt", "English", true);
        assert!(validate_config_update(&update).is_ok());
    }


    fn prof(id: &str, url: &str, key: &str, model: &str) -> Profile {
        Profile { id: id.into(), name: id.into(), api_url: url.into(), api_key: key.into(), model: model.into(), vocab_mode: Default::default() }
    }

    fn cfg_with_two(kind: Kind) -> Config {
        let mut c: Config = toml::from_str("").unwrap();
        let p = kind.prefix();
        *c.profiles.get_mut(kind) = ProfileList {
            active: format!("{p}-1"),
            profiles: vec![prof(&format!("{p}-1"), "u1", "k1", "m1"), prof(&format!("{p}-2"), "u2", "k2", "m2")],
        };
        c.sync_active(kind);
        c
    }

    #[test]
    fn saving_active_profile_updates_flat_fields() {
        let mut c = cfg_with_two(Kind::Stt);
        apply_profile_change(&mut c, Kind::Stt, |l| l.upsert(Kind::Stt, prof("stt-1", "u1", "k1", "new-model"))).unwrap();
        assert_eq!(c.stt_model, "new-model");
    }

    #[test]
    fn saving_inactive_profile_leaves_flat_fields() {
        let mut c = cfg_with_two(Kind::Stt);
        apply_profile_change(&mut c, Kind::Stt, |l| l.upsert(Kind::Stt, prof("stt-2", "x", "y", "z"))).unwrap();
        assert_eq!((c.stt_api_url.as_str(), c.stt_api_key.as_str(), c.stt_model.as_str()), ("u1", "k1", "m1"));
    }

    #[test]
    fn set_active_updates_flat_fields() {
        let mut c = cfg_with_two(Kind::Llm);
        apply_profile_change(&mut c, Kind::Llm, |l| l.set_active("llm-2")).unwrap();
        assert_eq!((c.llm_api_url.as_str(), c.llm_api_key.as_str(), c.llm_model.as_str()), ("u2", "k2", "m2"));
    }

    #[test]
    fn failed_change_leaves_config_untouched() {
        let mut c = cfg_with_two(Kind::Llm);
        let before = c.profiles.clone();
        let flat_before = c.endpoint(Kind::Llm);
        assert!(apply_profile_change(&mut c, Kind::Llm, |l| l.delete("llm-1")).is_err());
        assert_eq!(c.profiles, before);
        assert_eq!(c.endpoint(Kind::Llm), flat_before);
    }

    #[test]
    fn save_config_does_not_touch_api_fields() {
        let mut c = cfg_with_two(Kind::Stt);
        let stt = c.endpoint(Kind::Stt);
        let llm = c.endpoint(Kind::Llm);
        apply_update(&mut c, sample_update("right_ctrl", "Japanese", true));
        assert_eq!(c.endpoint(Kind::Stt), stt);
        assert_eq!(c.endpoint(Kind::Llm), llm);
        assert_eq!(c.hotkey, "right_ctrl");
        assert_eq!(c.target_language, "Japanese");
    }

    #[test]
    fn test_profile_rejects_blank_key_without_request() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let r = rt.block_on(test_profile(Kind::Stt, prof("stt-1", "https://example.invalid", "  ", "m")));
        assert!(!r.ok);
        assert_eq!(r.message, "尚未填 API Key");
        assert_eq!(r.elapsed_ms, 0);
    }
}
