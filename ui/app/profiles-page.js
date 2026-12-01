// 「語音辨識 API」「語言模型 API」兩頁共用：上方是連線清單（點圓點切換使用中），下方編輯表單
//（含測試連線）。寫法依多頁面規劃書 §6.2：所有資料放在 state，每次變動就從 state 重畫整塊 HTML。
// 驗證規則（名稱不可重複、不能刪除使用中…）都在 Rust 端，這裡只顯示它回傳的錯誤訊息。

import * as api from "./api.js";
import { escapeHtml as esc } from "./lib/html.js";
import { endpointHost } from "./lib/settings.js";
import { TEMPLATES, VOCAB_MODES, blankProfile, fromTemplate, formatTestResult, isFormDirty, resultFor, withDefaults } from "./lib/profiles.js";
import { card, hint, keyInput, textInput, bindReveal } from "./form-page.js";

const TEST_NOTE = "會實際呼叫一次 API，雲端服務會用掉一次請求額度。";
const VOCAB_NOTE =
  "個人詞彙可以幫助辨識專有名詞。少數服務帶了詞彙反而會辨識出亂碼；選「自動」時，程式發現亂碼會自動改成不送，一般不需要更改。";
const VOCAB_FALLBACK_NOTICE =
  "偵測到這組連線帶個人詞彙時辨識結果異常，本次執行期間已自動改成不送。如果每次都這樣，可以直接改成「不送」。";

/**
 * @param {{ kind: "stt"|"llm", title: string, description: string, hintText?: string }} opts
 * @returns {{ load(section, ctx): Promise<void>, isDirty(): boolean }}
 */
export function makeProfilesPage({ kind, title, description, hintText = "" }) {
  let section = null;
  let ctx = null;
  const state = {
    list: { active: "", profiles: [] },
    form: blankProfile(), // 表單目前內容
    saved: null, // 表單對應的已存內容；null＝新增中、尚未存檔
    // 測試結果一律存成 { result, snapshot }，snapshot 是測試當時送出的內容；顯示前用 resultFor
    // 比對，內容不同（例如測的是沒存的新金鑰）就不顯示，避免清單上出現不代表實際內容的 ✓。
    results: new Map(), // profile id → 最近一次測試（只在記憶體）
    formEntry: null, // 表單最近一次測試
    testing: false,
    status: { text: "", error: false },
    // 只有語音辨識頁用得到：本次執行中「自動」判定帶詞彙會出亂碼的連線 id。
    fallbacks: new Set(),
  };

  /** 讀連線清單（補上 Rust 省略的預設值），語音辨識頁同時更新「詞彙已停用」的連線。 */
  async function refreshList() {
    const list = await api.listProfiles(kind);
    state.list = { ...list, profiles: list.profiles.map(withDefaults) };
    if (kind === "stt") {
      try {
        state.fallbacks = new Set(await api.vocabFallbacks());
      } catch {
        state.fallbacks = new Set(); // 只是提示，取不到不影響使用
      }
    }
  }

  async function load(sec, context) {
    section = sec;
    ctx = context;
    await refreshList();
    state.status = { text: "", error: false };
    edit(state.list.profiles.find((p) => p.id === state.list.active) ?? state.list.profiles[0] ?? null);
  }

  /** 切換表單到某一組已存的連線（null＝空白新增）。 */
  function edit(profile) {
    state.saved = profile ? { ...profile } : null;
    state.form = profile ? { ...profile } : blankProfile();
    state.formEntry = profile ? state.results.get(profile.id) ?? null : null;
    render();
  }

  function startNew(profile) {
    state.saved = null;
    state.form = profile;
    state.formEntry = null;
    state.status = { text: "", error: false };
    render();
  }

  function isDirty() {
    return section !== null && isFormDirty(state.form, state.saved);
  }

  /** 有未存修改時先問；回傳是否可以繼續。 */
  async function confirmDiscard() {
    if (!isDirty()) return true;
    return ctx.confirm("目前的修改還沒儲存，要放棄嗎？");
  }

  function setStatus(text, error = false) {
    state.status = { text, error };
    render();
  }

  function rowHtml(p) {
    const active = p.id === state.list.active;
    const editing = p.id === state.saved?.id;
    const r = resultFor(state.results.get(p.id), p);
    const result = r ? formatTestResult(r) : null;
    return `<div class="profile-row${editing ? " editing" : ""}" data-id="${esc(p.id)}">
      <button type="button" class="profile-dot${active ? " on" : ""}" data-activate="${esc(p.id)}"
        title="${active ? "使用中" : "設為使用中"}" aria-label="${active ? "使用中" : "設為使用中"}" aria-pressed="${active}"></button>
      <span class="profile-name">${esc(p.name)}${active ? '<span class="badge">使用中</span>' : ""}${state.fallbacks.has(p.id) ? '<span class="badge muted" title="${esc(VOCAB_FALLBACK_NOTICE)}">詞彙已停用</span>' : ""}</span>
      <span class="profile-model">${esc(p.model)}</span>
      <span class="profile-host">${esc(endpointHost(p.api_url))}</span>
      <span class="profile-test ${result ? (result.ok ? "ok" : "fail") : ""}" title="${esc(result?.text ?? "")}">${esc(result?.text ?? "")}</span>
    </div>`;
  }

  function render() {
    const f = state.form;
    const isNew = state.saved === null;
    const templateOptions = TEMPLATES[kind]
      .map((t) => `<option value="${esc(t.id)}">${esc(t.name)}</option>`)
      .join("");
    const formResult = formResultView();
    const prefix = `${kind}_`;

    section.innerHTML = `
      <h1 class="page-title">${esc(title)}</h1>
      <p class="page-desc">${esc(description)}</p>
      <div class="card">
        <div class="card-head">
          <h2 class="card-title">連線清單</h2>
          <div class="card-tools">
            <button type="button" class="secondary small" id="${prefix}new">＋新增</button>
            <select id="${prefix}template" aria-label="從範本新增">
              <option value="">從範本新增…</option>${templateOptions}
            </select>
          </div>
        </div>
        <div class="profile-list">${state.list.profiles.map(rowHtml).join("")}</div>
        ${hint("點左邊的圓點切換使用中的連線，點一列可在下方編輯。")}
      </div>
      <form class="card" novalidate>
        <div class="card-head">
          <h2 class="card-title">${isNew ? "新增連線" : `編輯：${esc(state.saved.name)}`}</h2>
          <div class="card-tools">
            <button type="button" class="${isNew ? "secondary" : "danger"} small" id="${prefix}delete">${isNew ? "取消新增" : "刪除這組連線"}</button>
          </div>
        </div>
        ${!isNew && state.fallbacks.has(state.saved.id) ? `<p class="hint warning-text" id="${prefix}vocab_notice">${esc(VOCAB_FALLBACK_NOTICE)}</p>` : ""}
        ${textInput(`${prefix}name`, "名稱", f.name, "例如 Groq、OpenAI")}
        ${keyInput(`${prefix}api_key`, "API Key", f.api_key, "例如 gsk_…；本機 API 隨便填一個字串即可")}
        ${textInput(`${prefix}api_url`, "API URL", f.api_url)}
        ${textInput(`${prefix}model`, "模型", f.model)}
        ${kind === "stt" ? vocabSelect(prefix, f.vocab_mode) : ""}
        ${hintText ? hint(hintText) : ""}
        <div class="test-row">
          <button type="button" class="secondary" id="${prefix}test"${state.testing ? " disabled" : ""}>${state.testing ? "測試中…" : "測試連線"}</button>
          <span class="test-result ${formResult ? (formResult.ok ? "ok" : "fail") : ""}" role="status">${esc(formResult?.text ?? "")}</span>
        </div>
        <p class="hint">${esc(TEST_NOTE)}</p>
        <div class="actions">
          <button type="submit">儲存</button>
          <span class="status-text${state.status.error ? " error" : ""}" role="status">${esc(state.status.text)}</span>
        </div>
      </form>`;

    bindReveal(section);
    bind(prefix);
  }

  function vocabSelect(prefix, value) {
    const options = VOCAB_MODES.map(
      (m) => `<option value="${m.id}"${m.id === (value ?? "auto") ? " selected" : ""}>${esc(m.label)}</option>`,
    ).join("");
    return `<label>送個人詞彙給語音辨識<select id="${prefix}vocab_mode">${options}</select></label>${hint(VOCAB_NOTE)}`;
  }

  /** 表單上要顯示的測試結果：只有表單內容仍和測試時相同才顯示。 */
  function formResultView() {
    const r = resultFor(state.formEntry, state.form);
    return r ? formatTestResult(r) : null;
  }

  function bind(prefix) {
    const $ = (id) => section.querySelector(`#${prefix}${id}`);
    for (const field of ["name", "api_key", "api_url", "model"]) {
      $(field).addEventListener("input", (ev) => {
        state.form[field] = ev.target.value;
        // 不整頁重畫（會讓輸入框失去焦點），只更新測試結果那一行：改了內容，舊結果就不再適用。
        const view = formResultView();
        const el = section.querySelector(".test-result");
        el.textContent = view?.text ?? "";
        el.className = `test-result ${view ? (view.ok ? "ok" : "fail") : ""}`;
      });
    }

    for (const row of section.querySelectorAll(".profile-row")) {
      row.addEventListener("click", async (ev) => {
        if (ev.target.closest("[data-activate]")) return;
        const id = row.dataset.id;
        if (id === state.saved?.id) return;
        if (!(await confirmDiscard())) return;
        state.status = { text: "", error: false };
        edit(state.list.profiles.find((p) => p.id === id));
      });
    }

    for (const dot of section.querySelectorAll("[data-activate]")) {
      dot.addEventListener("click", () => activate(dot.dataset.activate));
    }

    $("new").addEventListener("click", async () => {
      if (await confirmDiscard()) startNew(blankProfile());
    });

    $("template").addEventListener("change", async (ev) => {
      const templateId = ev.target.value;
      ev.target.value = "";
      if (!templateId || !(await confirmDiscard())) return;
      startNew(fromTemplate(kind, templateId, state.list.profiles));
    });

    $("vocab_mode")?.addEventListener("change", (ev) => {
      state.form.vocab_mode = ev.target.value;
    });

    $("test").addEventListener("click", runTest);
    $("delete").addEventListener("click", remove);
    section.querySelector("form").addEventListener("submit", save);
  }

  async function activate(id) {
    if (id === state.list.active) return;
    try {
      await api.setActiveProfile(kind, id);
    } catch (err) {
      setStatus(`切換失敗：${err}`, true);
      return;
    }
    await refreshList();
    const name = state.list.profiles.find((p) => p.id === id)?.name ?? "";
    setStatus(`已切換為「${name}」`);
    ctx.refreshStatus();
  }

  async function save(ev) {
    ev.preventDefault();
    let saved;
    try {
      saved = await api.saveProfile(kind, { ...state.form, id: state.saved?.id ?? "" });
    } catch (err) {
      // 失敗時表單內容保留（仍算未存修改），只顯示原因。
      setStatus(`儲存失敗：${err}`, true);
      return;
    }
    await refreshList();
    const formEntry = state.formEntry;
    // 先測再存：表單上的測試結果改記到這組 id 上（顯示時仍會比對內容，存的值不同就不會出現）。
    if (formEntry && resultFor(formEntry, saved)) state.results.set(saved.id, formEntry);
    edit(withDefaults(saved));
    setStatus("已儲存");
    ctx.refreshStatus();
  }

  async function remove() {
    if (state.saved === null) {
      // 新增中按「取消」：回到使用中那組。
      edit(state.list.profiles.find((p) => p.id === state.list.active) ?? null);
      return;
    }
    const { id, name } = state.saved;
    if (!(await ctx.confirm(`確定要刪除「${name}」嗎？`))) return;
    try {
      await api.deleteProfile(kind, id);
    } catch (err) {
      setStatus(`刪除失敗：${err}`, true);
      return;
    }
    state.results.delete(id);
    await refreshList();
    edit(state.list.profiles.find((p) => p.id === state.list.active) ?? null);
    setStatus(`已刪除「${name}」`);
  }

  async function runTest() {
    const testedId = state.saved?.id ?? null;
    const profile = { ...state.form, id: testedId ?? "" };
    state.testing = true;
    state.formEntry = null;
    render();
    let result;
    try {
      result = await api.testProfile(kind, profile);
    } catch (err) {
      result = { ok: false, elapsed_ms: 0, message: String(err) };
    }
    state.testing = false;
    const entry = { result, snapshot: profile };
    // 記在測試對象的 id 上；清單那列只有在存的內容和測試時相同才會顯示（見 resultFor）。
    // 測試期間被刪掉的連線不再記錄，避免同一個 id 之後配給新連線時撿到舊結果。
    if (testedId && state.list.profiles.some((p) => p.id === testedId)) state.results.set(testedId, entry);
    if ((state.saved?.id ?? null) === testedId) state.formEntry = entry;
    render();
  }

  return { load, isDirty };
}
