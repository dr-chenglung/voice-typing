// 一般設定頁：熱鍵（選了就存，重新啟動後生效），以及設定檔位置（顯示路徑、開啟資料夾方便備份）。
// 原本用 makePage 的「儲存」按鈕，但按鈕排在「設定檔位置」下面，看起來像在儲存設定檔位置，
// 而且其他頁（AI 潤飾模式）都是點了就生效，所以改成選了就存（2026-12-01 使用者同意）。
import { card, hint } from "../form-page.js";
import { escapeHtml as esc } from "../lib/html.js";
import * as api from "../api.js";

const HOTKEYS = [
  { id: "right_alt", label: "右 Alt（預設）" },
  { id: "right_ctrl", label: "右 Ctrl" },
  { id: "right_shift", label: "右 Shift" },
];

let section = null;

function setStatus(text, isError = false) {
  const el = section.querySelector("#hotkey_status");
  el.textContent = text;
  el.classList.toggle("error", isError);
}

export async function load(sec) {
  section = sec;
  const cfg = await api.getConfig();
  const options = HOTKEYS.map(
    (h) => `<option value="${h.id}"${cfg.hotkey === h.id ? " selected" : ""}>${esc(h.label)}</option>`,
  ).join("");
  section.innerHTML = `
    <h1 class="page-title">一般設定</h1>
    <p class="page-desc">熱鍵與設定檔位置。</p>
    ${card(
      "熱鍵設定",
      `<label>熱鍵<select id="hotkey">${options}</select></label>` +
        hint("兩種用法都可以：快速按一下開始錄音、再按一下停止；或按住熱鍵說話、放開就停止。") +
        hint("選了就會儲存；變更熱鍵後需要重新啟動程式才會生效。") +
        `<span class="status-text" id="hotkey_status" role="status"></span>`,
    )}
    ${card(
      "設定檔位置",
      `<p class="hint" id="config_path">讀取中…</p>
       <button type="button" class="secondary" id="open_config_folder">開啟資料夾</button>
       <span class="status-text" id="folder_status" role="status"></span>`,
    )}`;

  const select = section.querySelector("#hotkey");
  let saved = cfg.hotkey;
  select.addEventListener("change", async () => {
    const wanted = select.value;
    try {
      await api.saveFields({ hotkey: wanted });
    } catch (err) {
      select.value = saved; // 存檔失敗就還原，畫面與實際設定一致
      setStatus(`儲存失敗：${err}`, true);
      return;
    }
    saved = wanted;
    setStatus("已儲存（重新啟動程式後生效）");
  });

  const pathEl = section.querySelector("#config_path");
  api
    .invoke("get_config_path")
    .then((p) => (pathEl.textContent = p))
    .catch((err) => (pathEl.textContent = `無法取得路徑：${err}`));
  section.querySelector("#open_config_folder").addEventListener("click", () => {
    api.invoke("open_config_folder").catch((err) => {
      const el = section.querySelector("#folder_status");
      el.textContent = `無法開啟資料夾：${err}`;
      el.classList.add("error");
    });
  });
}

/** 選了就存，沒有「未儲存的修改」。 */
export function isDirty() {
  return false;
}
