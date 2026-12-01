//! 流程協調（規格第 6 節狀態機）。
//! 在獨立執行緒接收熱鍵事件（按下／放開／組合鍵，見 `hotkey.rs`），管理 cpal 錄音串流，並在停止後跑
//! STT → （校正或翻譯，依設定檔的 translate_mode_active 決定）→ enigo 的管線。
//! 網路請求用內建的 tokio runtime 以 block_on 執行；本執行緒即「背景工作執行緒」，
//! 不會阻塞熱鍵監聽或主執行緒（托盤/overlay）。

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use tauri::{AppHandle, Emitter, Manager};

use crate::audio::{self, Recorder};
use crate::config::Config;
use crate::history;
use crate::hotkey::HotkeyEvent;
use crate::notify;
use crate::sound;
use crate::state::{AppState, OutputMode};
use crate::transcribe;
use crate::vocab::{self, VocabFallback, VocabPlan};
use crate::typer;
use crate::{overlay, status, tray};

/// `process()` 的輸出：最終要打字輸出的文字，以及供歷史紀錄使用的翻譯中繼資訊。
struct Output {
    text: String,
    translated: bool,
    target_language: String,
    source_text: String,
}

impl Output {
    /// 非翻譯輸出（一般模式，或翻譯降級為原文時）的簡便建構式。
    fn direct(text: String) -> Self {
        Self {
            text,
            translated: false,
            target_language: String::new(),
            source_text: String::new(),
        }
    }
}

pub fn run(rx: Receiver<HotkeyEvent>, app: AppHandle, cfg: Arc<Mutex<Config>>, meter: Arc<audio::Meter>) {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[controller] 建立 tokio runtime 失敗: {e}");
            return;
        }
    };
    // 帶逾時的 client：伺服器不回應時 STT 最多等 transcribe::STT_TIMEOUT、LLM 最多等
    // transcribe::LLM_TIMEOUT，之後走既有錯誤/降級流程。
    let client = match transcribe::build_client() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[controller] {e:#}");
            return;
        }
    };

    let mut state = AppState::Idle;
    let mut recorder: Option<Recorder> = None;
    // 本次錄音的輸出模式：在 Idle→Recording 轉換當下讀取設定檔決定，全程不變
    // （即使錄音/處理中途去設定視窗改了開關，這次錄音仍照開始當下的值跑完）。
    let mut session_mode = OutputMode::Direct;

    // 這次錄音是由「還沒放開」的那一下按下開始的：放開時才知道是快速按一下（Toggle，繼續錄）
    // 還是按住說話（放開就停），按住期間按了別的鍵則是組合鍵（取消這次錄音）。
    let mut press_pending = false;

    // 每收到一個熱鍵事件就推進狀態機（2026-12-01 起支援 Toggle 與按住說話，見 hotkey.rs）。
    while let Ok(event) = rx.recv() {
        match (state, event) {
            (AppState::Idle, HotkeyEvent::Down) => {
                let translate_mode_active = cfg.lock().unwrap().translate_mode_active;
                let mode = if translate_mode_active {
                    OutputMode::Translate
                } else {
                    OutputMode::Direct
                };
                match audio::start(meter.clone()) {
                    Ok(r) => {
                        recorder = Some(r);
                        session_mode = mode;
                        press_pending = true;
                        state = AppState::Recording;
                        set_state(&app, state, session_mode, &cfg);
                        sound::play_start();
                    }
                    Err(e) => {
                        flash_error(&app, &format!("錄音啟動失敗: {e}"));
                        state = AppState::Idle;
                        set_state(&app, state, session_mode, &cfg);
                    }
                }
            }
            // Toggle 模式錄音中，再按一下：停止並處理。
            (AppState::Recording, HotkeyEvent::Down) if !press_pending => {
                finish(&rt, &client, &app, &cfg, &rx, &mut recorder, session_mode);
                state = AppState::Idle;
            }
            (AppState::Recording, HotkeyEvent::Up { held }) if press_pending => {
                press_pending = false;
                if held {
                    // 按住說話：放開就停止並處理。
                    finish(&rt, &client, &app, &cfg, &rx, &mut recorder, session_mode);
                    state = AppState::Idle;
                }
                // 快速按一下：維持錄音，等下一次按下再停止（Toggle）。
            }
            (AppState::Recording, HotkeyEvent::Combo) if press_pending => {
                // 使用者是在按組合鍵（例如右 Ctrl＋C），不是要錄音：直接丟掉剛開始的錄音，
                // 不送辨識、不發通知（Recorder 被丟掉時會停止串流並清空音量計）。
                press_pending = false;
                recorder = None;
                println!("[hotkey] 偵測到組合鍵，已取消這次錄音");
                state = AppState::Idle;
                set_state(&app, state, session_mode, &cfg);
            }
            // 其餘情況（閒置時的放開、Processing 期間的任何事件等）都忽略。
            _ => {}
        }
    }
}

/// 停止錄音並跑完整管線（辨識 → 整理或翻譯 → 打字），結束時回到 Idle。
fn finish(
    rt: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    app: &AppHandle,
    cfg: &Arc<Mutex<Config>>,
    rx: &Receiver<HotkeyEvent>,
    recorder: &mut Option<Recorder>,
    session_mode: OutputMode,
) {
    sound::play_stop();
    set_state(app, AppState::Processing, session_mode, cfg);

    let rec = recorder.take().expect("Recording 狀態必有 recorder");
    let snapshot = cfg.lock().unwrap().clone();
    match process(rt, client, &snapshot, rec, session_mode, app) {
        // 整段沒偵測到說話：不打字、不寫歷史，也刻意不發系統通知
        //（使用者自己知道剛剛沒講話，跳通知只是噪音），只留 log 後回 Idle。
        Ok(None) => println!("[controller] 本次錄音未偵測到說話，已略過辨識"),
        Ok(Some(out)) => {
            if let Err(e) = typer::type_text(&out.text) {
                flash_error(app, &format!("輸入失敗: {e}"));
            } else {
                history::append(
                    app,
                    &out.text,
                    out.translated,
                    &out.target_language,
                    &out.source_text,
                );
                let _ = app.emit_to(tray::MAIN_WINDOW, "history-updated", ());
            }
        }
        Err(e) => flash_error(app, &e.to_string()),
    }

    // process() 是同步阻塞的，處理期間的熱鍵事件會堆在 channel 裡；不清掉的話，回 Idle 後
    // 會被逐一補處理、突然開始一段使用者沒預期的錄音。規格要求「處理中不重複觸發」，故全部丟棄。
    // （處理期間按下、處理完才放開的那一下，放開事件會在 Idle 收到並被忽略。）
    let dropped = rx
        .try_iter()
        .filter(|e| *e == HotkeyEvent::Down)
        .count();
    if dropped > 0 {
        println!("[controller] 已忽略處理期間按下的 {dropped} 次熱鍵");
    }

    set_state(app, AppState::Idle, session_mode, cfg);
}

/// 依狀態更新托盤圖示／tooltip，並同步 overlay 視窗：錄音中顯示麥克風、處理中顯示
/// 旋轉光圈（等待 STT／LLM 回傳時的「運作中」提示），回 Idle 才隱藏。
/// `Idle` 時的 tooltip 要顯示「當下設定檔的即時模式」（不是 `session_mode`，因為使用者
/// 可能在錄音/處理中途去設定視窗切換了開關），所以另外讀 `cfg`；`Recording` 時 overlay
/// 配色用 `session_mode`（這次錄音鎖定的模式，不受之後設定變更影響）。
fn set_state(app: &AppHandle, state: AppState, session_mode: OutputMode, cfg: &Arc<Mutex<Config>>) {
    match state {
        AppState::Idle => {
            // 複製出需要的值再放掉鎖：tray API 會阻塞等主執行緒，若持鎖呼叫，
            // 跟主執行緒上 save_config/get_config 的鎖會互相卡死。
            let (translate_mode_active, mode_label) = {
                let c = cfg.lock().unwrap();
                (c.translate_mode_active, c.mode_label())
            };
            tray::set_idle_tooltip(app, translate_mode_active, &mode_label);
            overlay::hide(app);
            status::publish(app, state);
        }
        AppState::Recording => {
            tray::set_state(app, state);
            overlay::show(app, session_mode == OutputMode::Translate);
            status::publish(app, state);
        }
        AppState::Processing => {
            tray::set_state(app, state);
            overlay::processing(app);
            status::publish(app, state);
        }
    }
}

/// 完整管線：停止錄音 → STT → 依模式分派到一般校正或翻譯。
///
/// 回傳 `Ok(None)` 代表「這次錄音整段都沒人說話」，屬正常情況而非錯誤：
/// 直接跳過 STT 呼叫，呼叫端什麼都不做就回 Idle。
fn process(
    rt: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    cfg: &Config,
    rec: Recorder,
    mode: OutputMode,
    app: &AppHandle,
) -> Result<Option<Output>> {
    let stt_key = cfg.resolve_stt_api_key()?;
    let Some(wav) = rec.stop_to_wav()? else {
        return Ok(None);
    };
    // 要不要送個人詞彙，看使用中那組 STT 連線的選項（設計：2026-12-01-stt-vocabulary-mode-design.md）。
    // 這個選項只存在連線清單、不進 config.toml，所以這裡刻意讀 cfg.profiles（清單本來就在記憶體）。
    let active = cfg.profiles.stt.active_profile();
    let fallback = app.state::<VocabFallback>();
    let plan = vocab::plan(
        transcribe::has_stt_vocabulary(&cfg.vocabulary),
        active.map(|p| p.vocab_mode).unwrap_or_default(),
        active.is_some_and(|p| fallback.contains(p)),
    );
    let stt = |vocabulary: &str, wav: Vec<u8>| {
        rt.block_on(transcribe::transcribe(
            client,
            &stt_key,
            &cfg.stt_api_url,
            &cfg.stt_model,
            vocabulary,
            wav,
        ))
        .map_err(|e| anyhow!(with_switch_hint(&e.to_string())))
    };
    let vocabulary = if plan == VocabPlan::Skip { "" } else { cfg.vocabulary.as_str() };
    // 只有「自動」可能要重送，才需要留一份 WAV。
    let retry_wav = (plan == VocabPlan::SendWithFallback).then(|| wav.clone());
    let mut raw = stt(vocabulary, wav)?;
    if let Some(wav) = retry_wav {
        if vocab::looks_degenerate(&raw) {
            // 帶詞彙辨識出亂碼：不帶詞彙重送一次，並在本次執行期間記住這組連線。
            // 最後打出去的是正常文字、不算失敗，所以只記 log、不發通知（同「校正無產出不通知」）。
            let head: String = raw.chars().take(60).collect();
            println!("[asr] 帶詞彙的結果異常，改為不帶詞彙重送：{head}");
            if let Some(p) = active {
                fallback.remember(p);
            }
            raw = stt("", wav)?;
        }
    }
    if raw.is_empty() {
        bail!("語音辨識結果為空：本次錄音可能沒有收到聲音、時間太短，或內容無法辨識，請確認麥克風音量後再試一次");
    }
    // 語音辨識（ASR）的原始文字（未經校正/翻譯），印出供比對評估；模型不一定是 Whisper。
    println!("[asr] {raw}");

    match mode {
        OutputMode::Direct => process_direct(rt, client, cfg, raw, app).map(Some),
        OutputMode::Translate => process_translate(rt, client, cfg, raw, app).map(Some),
    }
}

/// 一般模式：可選校正，失敗（含 LLM key 未設定）降級為原始辨識文字（規格 6.2）。
fn process_direct(
    rt: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    cfg: &Config,
    raw: String,
    app: &AppHandle,
) -> Result<Output> {
    if !cfg.enable_correction {
        return Ok(Output::direct(raw));
    }
    let llm_key = match cfg.resolve_llm_api_key() {
        Ok(k) => k,
        Err(e) => {
            let msg = format!("{e}，已輸出原始辨識文字");
            eprintln!("[correct] {msg}");
            notify::show(app, "校正已略過", &msg);
            return Ok(Output::direct(raw));
        }
    };
    match rt.block_on(transcribe::correct(
        client,
        &llm_key,
        &cfg.llm_api_url,
        &cfg.llm_model,
        &raw,
        &cfg.vocabulary,
        cfg.enable_formatting,
        cfg.active_custom_prompt(),
    )) {
        Ok(c) if !c.is_empty() => {
            println!("[corrected] {c}"); // 校正後文字，與上方 [asr] 對照
            Ok(Output::direct(c))
        }
        Ok(_) => {
            // 校正無產出：常見於本來就沒什麼內容的輸入，屬正常降級、非失敗，只記 log、不發通知。
            eprintln!("[correct] 校正無產出，已輸出原始辨識文字");
            Ok(Output::direct(raw))
        }
        Err(e) => {
            let msg = with_switch_hint(&format!("校正失敗，已輸出原始辨識文字：{e}"));
            eprintln!("[correct] {msg}");
            notify::show(app, "校正失敗", &msg);
            Ok(Output::direct(raw))
        }
    }
}

/// 翻譯模式：不受 `enable_correction` 影響，降級規則比照校正（LLM key 未設定/呼叫失敗→通知，
/// 回應空字串→只記 log）。
fn process_translate(
    rt: &tokio::runtime::Runtime,
    client: &reqwest::Client,
    cfg: &Config,
    raw: String,
    app: &AppHandle,
) -> Result<Output> {
    let llm_key = match cfg.resolve_llm_api_key() {
        Ok(k) => k,
        Err(e) => {
            let msg = format!("{e}，已輸出原始辨識文字");
            eprintln!("[translate] {msg}");
            notify::show(app, "翻譯已略過", &msg);
            return Ok(Output::direct(raw));
        }
    };
    match rt.block_on(transcribe::translate(
        client,
        &llm_key,
        &cfg.llm_api_url,
        &cfg.llm_model,
        &raw,
        &cfg.vocabulary,
        &cfg.target_language,
        cfg.enable_formatting,
    )) {
        Ok(t) if !t.is_empty() => {
            println!("[translated] {t}"); // 翻譯後文字，與上方 [asr] 對照
            Ok(Output {
                text: t,
                translated: true,
                target_language: cfg.target_language.clone(),
                source_text: raw,
            })
        }
        Ok(_) => {
            eprintln!("[translate] 翻譯無產出，已輸出原始辨識文字");
            Ok(Output::direct(raw))
        }
        Err(e) => {
            let msg = with_switch_hint(&format!("翻譯失敗，已輸出原始辨識文字：{e}"));
            eprintln!("[translate] {msg}");
            notify::show(app, "翻譯失敗", &msg);
            Ok(Output::direct(raw))
        }
    }
}

/// 呼叫 API 失敗時附在通知後面的提示：多組連線的用意就是「這組出問題就換一組」。
/// 只用在真正呼叫 API 失敗的地方，金鑰未設定、辨識結果為空等情況不加。
const SWITCH_HINT: &str = "（可到設定切換其他連線）";

fn with_switch_hint(msg: &str) -> String {
    format!("{msg}{SWITCH_HINT}")
}

/// 托盤短暫顯示錯誤（停留約 1.2 秒）並發系統通知，兩者都給，避免使用者沒看到 tooltip 就錯過。
fn flash_error(app: &AppHandle, msg: &str) {
    eprintln!("[error] {msg}");
    tray::set_error(app, msg);
    notify::show(app, "語音免打字發生錯誤", msg);
    overlay::hide(app);
    std::thread::sleep(Duration::from_millis(1200));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_hint_is_appended() {
        assert_eq!(
            with_switch_hint("STT 失敗（429）"),
            "STT 失敗（429）（可到設定切換其他連線）"
        );
    }
}
