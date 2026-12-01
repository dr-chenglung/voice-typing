// 個人詞彙頁：同時用於語音辨識引導與 AI 潤飾／翻譯時修正誤辨的專有名詞。
// 每組語音辨識連線可以選擇要不要送（「語音辨識 API」頁），說明見 2026-12-01-stt-vocabulary-mode-design.md。
import { makePage, card, hint, textValue } from "../form-page.js";
import { escapeHtml } from "../lib/html.js";

export const { load, isDirty } = makePage({
  title: "個人詞彙",
  description: "放常被辨識錯的專有名詞，幫助辨識與整理時寫對。",
  render: (cfg) =>
    card(
      "詞彙會用在哪裡",
      `<ol class="plain-list">
        <li><strong>語音辨識</strong>：提示模型這些詞怎麼拼。每組語音辨識連線可以選擇要不要送（在「語音辨識 API」頁）。</li>
        <li><strong>AI 潤飾與翻譯</strong>：辨識錯的專有名詞，會依這份清單修正回來。</li>
      </ol>` +
        hint("建議只放常被辨識錯的詞，大約 15 個以內效果最好。選「不使用 AI 潤飾」時，詞彙只會用在語音辨識。"),
    ) +
    card(
      "個人詞彙表",
      `<label>詞彙（逗號或換行分隔）
        <textarea id="vocabulary" rows="8" placeholder="常用專有名詞，逗號或換行分隔，例：Tauri, Rust, cpal, 系統列">${escapeHtml(cfg.vocabulary)}</textarea>
      </label>`,
    ),
  read: (s) => ({ vocabulary: textValue(s, "vocabulary") }),
});
