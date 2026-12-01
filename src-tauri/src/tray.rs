//! 系統托盤與三狀態回饋（規格第 3.3、6 節）。
//! 圖示用程式圖示檔 `icons/32x32.png`（與安裝檔、視窗圖示同一套），四種狀態外觀一致，
//! 狀態差異由 tooltip 文字表達（見 `set_state`/`set_error`）。

use tauri::image::Image;
use std::sync::{Arc, Mutex};

use tauri::menu::{CheckMenuItem, CheckMenuItemBuilder, MenuBuilder};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder, Wry};

use crate::config::Config;
use crate::notify;
use crate::state::AppState;
use crate::status::CurrentStatus;

/// 主視窗（側邊欄多頁面）的視窗標籤；主視窗開啟與事件推送都用這個名稱。
pub const MAIN_WINDOW: &str = "app";

const QUIT_ID: &str = "quit";
const OPEN_ID: &str = "open";
const HISTORY_ID: &str = "history";
const TRANSLATE_ID: &str = "translate";

/// 主視窗的頁面 id，順序必須與前端 `ui/app/lib/router.js` 的 `PAGES` 相同（有測試釘住）。
/// 只有在這份清單裡的 id 才會被注入前端，避免把任意字串寫進 `initialization_script`。
const PAGE_IDS: [&str; 8] = [
    "home",
    "general",
    "stt",
    "llm",
    "style",
    "vocabulary",
    "history",
    "about",
];

struct TrayHandle {
    icon: TrayIcon<Wry>,
    /// 選單的「翻譯模式」勾選項目，設定改變時要同步勾選狀態。
    translate_item: CheckMenuItem<Wry>,
}

/// 建立托盤，存進 Tauri managed state 供 set_state/set_error 取用。
/// `translate_mode_active` 是啟動時的翻譯模式，決定「翻譯模式」一開始有沒有打勾。
pub fn build(app: &AppHandle, translate_mode_active: bool) -> tauri::Result<()> {
    // 翻譯是最常切換的設定，放在托盤選單上，不必打開主視窗（2026-12-01 使用者要求）。
    let translate_item = CheckMenuItemBuilder::with_id(TRANSLATE_ID, "翻譯模式")
        .checked(translate_mode_active)
        .build(app)?;
    let menu = MenuBuilder::new(app)
        .text(OPEN_ID, "開啟 VoiceTyping")
        .text(HISTORY_ID, "歷史紀錄")
        .separator()
        .item(&translate_item)
        .separator()
        .text(QUIT_ID, "結束")
        .build()?;

    let tray = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("語音免打字（閒置）")
        .icon(mic_icon())
        .on_menu_event(|app, event| {
            if event.id() == QUIT_ID {
                app.exit(0);
            } else if event.id() == OPEN_ID {
                open_main_window(app, None);
            } else if event.id() == HISTORY_ID {
                open_main_window(app, Some("history"));
            } else if event.id() == TRANSLATE_ID {
                toggle_translate(app);
            }
        })
        .build(app)?;

    app.manage(TrayHandle { icon: tray, translate_item });
    Ok(())
}

/// 托盤選單切換翻譯模式：改設定、存檔、同步托盤，並通知主視窗重新整理。
/// 與設定頁選「翻譯」相同：只動 `translate_mode_active`，關掉後回到原本的整理風格。
/// 選單事件在主執行緒執行；先改完設定、放掉鎖，才呼叫托盤 API（鎖的順序規則見 CLAUDE.md）。
fn toggle_translate(app: &AppHandle) {
    let Some(cfg) = app.try_state::<Arc<Mutex<Config>>>() else {
        return;
    };
    let snapshot = {
        let mut c = cfg.lock().unwrap();
        c.translate_mode_active = !c.translate_mode_active;
        c.clone()
    };
    let snapshot = match snapshot.save(app) {
        Ok(()) => snapshot,
        Err(e) => {
            // 存檔失敗就還原，讓記憶體與設定檔一致，並讓使用者知道沒有切換成功。
            let reverted = {
                let mut c = cfg.lock().unwrap();
                c.translate_mode_active = !c.translate_mode_active;
                c.clone()
            };
            notify::show(app, "切換翻譯模式失敗", &format!("設定檔存檔失敗：{e}"));
            reverted
        }
    };
    refresh_mode(app, snapshot.translate_mode_active, &snapshot.mode_label());
    let _ = app.emit_to(MAIN_WINDOW, "config-changed", ());
}

/// 設定改變後同步托盤：勾選狀態一律更新；提示文字只在閒置時更新，
/// 錄音中／處理中的提示由 controller 負責，回到閒置時會再更新一次。
pub fn refresh_mode(app: &AppHandle, translate_mode_active: bool, mode_label: &str) {
    let idle = app
        .try_state::<CurrentStatus>()
        .is_none_or(|s| s.get() == AppState::Idle);
    if idle {
        set_idle_tooltip(app, translate_mode_active, mode_label);
    } else if let Some(tray) = app.try_state::<TrayHandle>() {
        let _ = tray.translate_item.set_checked(translate_mode_active);
    }
}

/// 回傳要注入前端的腳本，讓主視窗一開啟就停在指定頁面。
/// 只接受 `PAGE_IDS` 內的 id，其他一律回 `None`。
fn initial_page_script(page: &str) -> Option<String> {
    PAGE_IDS
        .contains(&page)
        .then(|| format!(r#"window.__INITIAL_PAGE__ = "{page}";"#))
}

/// 開啟主視窗；若已開著則只是把它帶到前景，不會開出第二個。
/// 有指定 `page` 時：視窗已存在就送 `navigate` 事件讓前端切頁（前端有未存修改時會先確認），
/// 視窗還不存在就用 `initialization_script` 讓它一開啟就停在那一頁。
pub fn open_main_window(app: &AppHandle, page: Option<&str>) {
    if let Some(w) = app.get_webview_window(MAIN_WINDOW) {
        if w.is_minimized().unwrap_or(false) {
            let _ = w.unminimize();
        }
        let _ = w.show();
        let _ = w.set_focus();
        if let Some(page) = page {
            let _ = app.emit_to(MAIN_WINDOW, "navigate", page);
        }
        return;
    }
    // additional_browser_args 必須與其他視窗（尤其 overlay）一致，否則 WebView2 環境建立失敗、
    // 視窗開不出來（見 main.rs 的 WEBVIEW_ARGS 說明）。build 錯誤要印出來，不可靜默吞掉。
    let mut builder = WebviewWindowBuilder::new(
        app,
        MAIN_WINDOW,
        WebviewUrl::App("app/index.html".into()),
    )
    .title("VoiceTyping")
    .inner_size(960.0, 640.0)
    .min_inner_size(820.0, 560.0)
    .resizable(true)
    .additional_browser_args(crate::WEBVIEW_ARGS);
    if let Some(script) = page.and_then(initial_page_script) {
        builder = builder.initialization_script(script);
    }
    if let Err(e) = builder.build() {
        eprintln!("[tray] 開啟主視窗失敗: {e}");
    }
}

/// 更新閒置狀態的 tooltip，附加目前的 AI 潤飾模式（`Config::mode_label`，與設定頁用語相同），
/// 並同步選單「翻譯模式」的勾選。由呼叫端（main.rs 啟動時、controller.rs 回到 Idle 時、
/// `refresh_mode`）保證只在真的處於 Idle 時呼叫。
pub fn set_idle_tooltip(app: &AppHandle, translate_mode_active: bool, mode_label: &str) {
    let tip = format!("語音免打字（閒置｜{mode_label}）");
    if let Some(tray) = app.try_state::<TrayHandle>() {
        let _ = tray.icon.set_icon(Some(mic_icon()));
        let _ = tray.icon.set_tooltip(Some(tip));
        let _ = tray.translate_item.set_checked(translate_mode_active);
    }
}

/// 依狀態切換 tooltip；圖示外觀四種狀態一致（白底黑色麥克風），不再隨狀態變色。
pub fn set_state(app: &AppHandle, state: AppState) {
    let tip = match state {
        AppState::Idle => "語音免打字（閒置）",
        AppState::Recording => "🔴 錄音中…再按熱鍵停止",
        AppState::Processing => "⏳ 處理中…",
    };
    if let Some(tray) = app.try_state::<TrayHandle>() {
        let _ = tray.icon.set_icon(Some(mic_icon()));
        let _ = tray.icon.set_tooltip(Some(tip));
    }
}

/// 短暫顯示錯誤狀態（圖示不變，僅 tooltip 顯示訊息）。
pub fn set_error(app: &AppHandle, msg: &str) {
    if let Some(tray) = app.try_state::<TrayHandle>() {
        let _ = tray.icon.set_icon(Some(mic_icon()));
        let _ = tray.icon.set_tooltip(Some(format!("⚠ {msg}")));
    }
}

/// 托盤圖示直接用程式圖示檔 `icons/32x32.png`（2026-12-01 使用者要求：原本托盤圖示是
/// 程式畫的藍色方塊，換了程式圖示檔後托盤沒有跟著變）。編譯時嵌進執行檔，執行時不讀磁碟；
/// 以後換圖示只要重新產生 `icons/` 底下的檔案。四種狀態外觀一致，狀態差異由 tooltip 文字表達。
const TRAY_ICON_PNG: &[u8] = include_bytes!("../icons/32x32.png");

fn mic_icon() -> Image<'static> {
    // 嵌入的檔案在編譯時就固定，解碼失敗代表圖示檔本身壞掉，測試 `tray_icon_decodes` 會先抓到。
    Image::from_bytes(TRAY_ICON_PNG).expect("icons/32x32.png 無法解碼")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_page_script_accepts_known_page() {
        assert_eq!(
            initial_page_script("history").as_deref(),
            Some(r#"window.__INITIAL_PAGE__ = "history";"#)
        );
    }

    #[test]
    fn initial_page_script_rejects_unknown_or_injected_page() {
        assert_eq!(initial_page_script("nope"), None);
        assert_eq!(initial_page_script(r#"x"; alert(1); ""#), None);
    }

    #[test]
    fn tray_icon_decodes() {
        let icon = mic_icon();
        assert_eq!((icon.width(), icon.height()), (32, 32));
    }

    #[test]
    fn page_ids_match_frontend_order() {
        assert_eq!(
            PAGE_IDS,
            ["home", "general", "stt", "llm", "style", "vocabulary", "history", "about"]
        );
    }
}
