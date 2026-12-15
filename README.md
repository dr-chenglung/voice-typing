# 語音免打字工具

**繁體中文** | [English](./README.en.md)

按熱鍵錄音 → Groq Whisper 轉文字 → Groq LLM 輕度校正 → 模擬鍵盤打進當前焦點視窗。
設定視窗可另外開啟**翻譯模式**，開啟後下一次按熱鍵錄音就會把輸出翻譯成設定的目標語言，而非只做輕度校正。
常駐 Windows 系統列（工作列右下角通知區域）。完整需求見 [`voicetyping-spec.md`](./voicetyping-spec.md)。

![錄音膠囊的四種狀態：一般模式錄音中（青綠）、翻譯模式錄音中（藍紫）、聲音太小警告、處理中](docs/screenshots/overlay.png)

*錄音時螢幕底部會出現錄音膠囊。左上：一般模式錄音中；右上：翻譯模式錄音中；左下：聲音太小的提示；右下：停止錄音後處理中。*

![主視窗的主頁：目前使用的設定與最近一筆輸出](docs/screenshots/main-home.png)

## 下載安裝

到 [Releases](https://github.com/dr-chenglung/voice-typing/releases) 下載最新的 `VoiceType_<版本>_x64-setup.exe`，執行後依指示安裝即可。也可以自行從原始碼建置（見下方 [建置與執行](#建置與執行)）。

> **關於 Windows SmartScreen 警告**：安裝檔**未經程式碼簽章**（憑證需年費申購），因此首次執行時 Windows 會跳出藍色的「已保護您的電腦」警告。這是「這個發行者尚未購買憑證」的提示，不是偵測到惡意程式。若要繼續安裝，點警告視窗裡的**「其他資訊」**再點**「仍要執行」**。不放心的話，請改用下方的原始碼自行建置。

## 環境需求

- Windows 10/11（需 WebView2 Runtime；Win10/11 多數已預裝，缺少時可自行安裝 [Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/)）
- Rust（穩定版，MSVC toolchain）
- Tauri CLI：`cargo install tauri-cli`（一次性安裝；不需要 Node.js／npm）
- 一支 Groq API key（<https://console.groq.com>）

## 設定

API key 一律透過**設定視窗**填入：常駐系統列圖示按右鍵 → 「開啟 VoiceType」，在左側選單的「語音辨識 API」「AI 整理 API」等頁面填入 API key 與其他選項後存檔，立即生效（熱鍵變更需重啟才生效）。不支援環境變數。

![語音辨識 API 設定頁：API Key 預設以圓點遮住，可按眼睛按鈕顯示](docs/screenshots/main-stt.png)

**權威存放位置是 `%APPDATA%\com.clhuang.voicetyping\config.toml`**，由設定視窗存檔時自動建立與寫入，不需要使用者自行準備範本檔；若該處沒有檔案，程式會向後相容讀取執行檔旁或目前工作目錄下的 `config.toml`。

STT（語音轉文字）與 LLM（校正）**各自獨立設定**，預設皆為 Groq，可改成其他 OpenAI 相容供應商：

| 欄位 | 說明 | 預設 |
|------|------|------|
| `stt_api_key` | STT 用的 API key | （空，需自行填入） |
| `stt_api_url` | STT 端點 URL | `https://api.groq.com/openai/v1/audio/transcriptions` |
| `stt_model` | 語音轉文字模型 | `whisper-large-v3-turbo` |
| `llm_api_key` | 校正用的 API key | （空，需自行填入） |
| `llm_api_url` | 校正端點 URL | `https://api.groq.com/openai/v1/chat/completions` |
| `llm_model` | 校正用模型 | `llama-3.1-8b-instant` |
| `enable_correction` | 是否做 LLM 校正 | `true` |
| `hotkey` | 觸發鍵，可改 `right_ctrl` 等 | `right_alt` |
| `target_language` | 翻譯輸出的目標語言（英文語言名稱），只在翻譯模式開啟時生效 | `English` |
| `translate_mode_active` | 是否啟用翻譯模式；開啟後下一次用熱鍵開始的錄音會被翻譯，開始錄音當下讀取、不需重啟 | `false` |

## 建置與執行

```powershell
cargo install tauri-cli   # 一次性安裝
cd src-tauri
cargo tauri dev            # 開發模式
cargo tauri build          # 產出 release 安裝包（NSIS）與獨立 exe
```

## 使用方式

1. 啟動後常駐系統列（藍底白色麥克風圖示）。
2. 把游標點進任一輸入框（記事本、瀏覽器…）。
3. 按 **右 Alt**（會聽到一聲短促的開始提示音）→ 螢幕底部中央浮現**錄音膠囊**，裡面有隨音量跳動的波形條與錄音秒數 → 說一句話 → 再按 **右 Alt** 停止。
4. 膠囊改顯示「處理中…」，數秒後校正完的文字自動打進游標處。整段錄音都沒有說話時，程式會直接略過、不送去辨識。
5. 系統列圖示按右鍵可開啟：
   - **開啟 VoiceType**：開啟主視窗，左側選單分頁切換——主頁（設定提醒、目前使用的設定、翻譯模式開關、最近一筆）、語音辨識 API、AI 整理 API、AI 整理風格（不使用 AI 整理／基本型／積極型／自訂，內建提示詞可展開檢視，自訂型可自己寫整份提示詞）、翻譯模式、個人詞彙、歷史紀錄，以及一般設定（熱鍵、設定檔位置）與關於（語音語言一律自動偵測，無需設定）。
   - **歷史紀錄**：直接開啟主視窗並停在歷史紀錄頁：瀏覽過去轉錄出的文字（持久化存於磁碟），可搜尋、逐筆複製，翻譯過的項目會標示目標語言並可對照原文，可一鍵清除。
   - **結束**：離開程式。

「AI 整理風格」頁可以選擇要不要交給語言模型整理、以及整理的程度；內建提示詞可以展開檢視，也可以自己寫整份提示詞：

![AI 整理風格頁：不使用 AI 整理、基本型、積極型、自訂四選一](docs/screenshots/main-style.png)

「歷史紀錄」頁可以搜尋、複製過去的輸出，翻譯過的項目會標示目標語言，並可展開原文對照：

![歷史紀錄頁](docs/screenshots/main-history.png)

> 錄音膠囊不奪取輸入焦點、可點擊穿透，不會影響你正在輸入的視窗。錄音時若一段時間收不到說話聲，膠囊上方會出現「聲音太小」或「收不到聲音」的提示。

### 翻譯輸出（設定視窗開關）

在「設定」視窗勾選**啟用翻譯模式**後，下一次按熱鍵錄音就會翻譯：熱鍵仍是同一支，錄音→輸出的操作方式完全不變，差別只在停止錄音後，這次輸出會改成翻譯成「設定」視窗裡指定的**目標語言**（預設英文），而非只做輕度校正。開關存檔立即生效、**不需重啟程式**；勾選/取消勾選只影響「下一次」開始的錄音，正在錄音或處理中的這一次不受影響。錄音膠囊會用顏色區分目前是哪一種模式：**青綠＝一般模式、藍紫＝翻譯模式**；系統列圖示閒置時滑鼠移過去也會顯示目前是「轉錄模式」還是「翻譯模式 → {目標語言}」。

![翻譯模式頁：啟用開關與目標語言下拉選單](docs/screenshots/main-translate.png)

系統列圖示（藍底白色麥克風）外觀固定不變，目前狀態請把滑鼠移到圖示上看提示文字（閒置／錄音中／處理中）。發生錯誤時，除了提示文字之外，也會跳出 Windows 系統通知說明原因。

## 模組結構

後端（`src-tauri/src/`）：

| 檔案 | 職責 |
|------|------|
| `main.rs` | 進入點、執行緒接線、Tauri 事件迴圈 |
| `config.rs` | 設定檔讀取／儲存（`app_config_dir()` 為權威位置，向後相容舊位置） |
| `commands.rs` | 主視窗用的 IPC commands（設定、歷史紀錄、設定檔路徑） |
| `status.rs` | 記錄目前狀態（閒置／錄音中／處理中）並推送給主視窗 |
| `hotkey.rs` | rdev 單熱鍵 toggle 監聽（翻譯與否改由設定檔 `translate_mode_active` 決定，與熱鍵無關） |
| `audio.rs` | cpal 錄音 + 降取樣 + hound 封裝 WAV |
| `state.rs` | AppState 狀態定義；OutputMode（一般／翻譯，開始錄音當下讀取設定檔決定） |
| `transcribe.rs` | Groq STT 與 LLM 校正／翻譯 |
| `controller.rs` | 狀態機協調、管線（一般校正／翻譯二選一）、容錯降級 |
| `typer.rs` | 剪貼簿貼上輸出（Ctrl+V，繞過中文輸入法組字；失敗時退回 enigo 打字） |
| `tray.rs` | 系統列圖示、狀態顯示、選單（開啟 VoiceType／歷史紀錄／結束）、開啟主視窗；閒置 tooltip 附加目前模式 |
| `overlay.rs` | 錄音膠囊疊加視窗的生命週期管理（顯示／隱藏／定位／NOACTIVATE／一般或翻譯配色），並定時送出即時音量 |
| `history.rs` | 轉錄文字歷史紀錄讀寫（`app_data_dir()/history.json`，含翻譯關聯欄位） |
| `notify.rs` | 背景執行緒失敗時發 Windows 系統通知 |
| `sound.rs` | 錄音開始／結束提示音（內嵌音檔） |

前端（純靜態 HTML/CSS/JS，無建置步驟，`ui/`）：

| 目錄 | 用途 |
|------|------|
| `ui/overlay/` | 錄音膠囊視窗：麥克風圖示、隨音量跳動的波形條、錄音秒數與音量警告（純邏輯在 `lib/`，有 `node --test` 測試） |
| `ui/app/` | 主視窗：左側邊欄切換頁面，每頁一個模組（`pages/`），純邏輯放 `lib/`（有 `node --test` 測試） |

## 已知限制（MVP）

- 僅 Windows。
- 校正失敗時會降級為輸出原始辨識文字（不中止）。
- 單次錄音上限約 12 分鐘（25MB），超過會報錯。
- 右 Alt 在部分歐語系鍵盤等同 AltGr；受影響者請改用 `hotkey = "right_ctrl"`。
- 輸出採剪貼簿貼上：輸出當下會短暫佔用剪貼簿（事後自動還原文字內容）；若原本剪貼簿是圖片等非文字內容，還原會略過。
- 熱鍵變更存檔後需重啟程式才會生效（`rdev::listen` 沒有乾淨的取消機制）；**翻譯模式開關則不需重啟**，存檔立即生效，於下一次開始錄音時生效。
- 熱鍵可選項目前僅 **右 Alt／右 Ctrl** 兩種。
- 歷史紀錄只保存**轉錄出的文字**（上限 500 筆，超過時 FIFO 淘汰最舊），錄音音訊本身仍是用完即丟、只存在記憶體，不落地。

## 授權

本專案以 MIT 授權釋出，詳見 [LICENSE](LICENSE)。
