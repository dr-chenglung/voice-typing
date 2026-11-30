// 「語音辨識 API」「AI 整理 API」兩頁共用：上方是連線清單（點圓點切換使用中），下方編輯表單
//（含測試連線）。寫法依多頁面規劃書 §6.2：所有資料放在 state，每次變動就從 state 重畫整塊 HTML。
// 驗證規則（名稱不可重複、不能刪除使用中…）都在 Rust 端，這裡只顯示它回傳的錯誤訊息。

import * as api from "./api.js";
import { escapeHtml as esc } from "./lib/html.js";
import { endpointHost } from "./lib/settings.js";
import { TEMPLATES, blankProfile, fromTemplate, formatTestResult, isFormDirty } from "./lib/profiles.js";
import { card, hint, keyInput, textInput, bindReveal } from "./form-page.js";

const TEST_NOTE = "會實際呼叫一次 API，雲端服務會用掉一次請求額度。";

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
    results: new Map(), // profile id → 最近一次測試結果（只在記憶體）
    formResult: null, // 表單上顯示的測試結果
    testing: false,
    status: { text: "", error: false },
  };

  async function load(sec, context) {
    section = sec;
    ctx = context;
    state.list = await api.listProfiles(kind);
    state.status = { text: "", error: false };
    edit(state.list.profiles.find((p) => p.id === state.list.active) ?? state.list.profiles[0] ?? null);
  }

  /** 切換表單到某一組已存的連線（null＝空白新增）。 */
  function edit(profile) {
    state.saved = profile ? { ...profile } : null;
    state.form = profile ? { ...profile } : blankProfile();
    state.formResult = profile ? state.results.get(profile.id) ?? null : null;
    render();
  }

  function startNew(profile) {
    state.saved = null;
    state.form = profile;
    state.formResult = null;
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
    const r = state.results.get(p.id);
    const result = r ? formatTestResult(r) : null;
    return `<div class="profile-row${editing ? " editing" : ""}" data-id="${esc(p.id)}">
      <button type="button" class="profile-dot${active ? " on" : ""}" data-activate="${esc(p.id)}"
        title="${active ? "使用中" : "設為使用中"}" aria-label="${active ? "使用中" : "設為使用中"}" aria-pressed="${active}"></button>
      <span class="profile-name">${esc(p.name)}${active ? '<span class="badge">使用中</span>' : ""}</span>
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
    const formResult = state.formResult ? formatTestResult(state.formResult) : null;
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
        <h2 class="card-title">${isNew ? "新增連線" : `編輯：${esc(state.saved.name)}`}</h2>
        ${textInput(`${prefix}name`, "名稱", f.name, "例如 Groq、OpenAI")}
        ${keyInput(`${prefix}api_key`, "API Key", f.api_key, "例如 gsk_…；本機 API 隨便填一個字串即可")}
        ${textInput(`${prefix}api_url`, "API URL", f.api_url)}
        ${textInput(`${prefix}model`, "模型", f.model)}
        ${hintText ? hint(hintText) : ""}
        <div class="test-row">
          <button type="button" class="secondary" id="${prefix}test"${state.testing ? " disabled" : ""}>${state.testing ? "測試中…" : "測試連線"}</button>
          <span class="test-result ${formResult ? (formResult.ok ? "ok" : "fail") : ""}" role="status">${esc(formResult?.text ?? "")}</span>
        </div>
        <p class="hint">${esc(TEST_NOTE)}</p>
        <div class="actions">
          <button type="button" class="secondary" id="${prefix}delete">${isNew ? "取消" : "刪除"}</button>
          <button type="submit">儲存</button>
          <span class="status-text${state.status.error ? " error" : ""}" role="status">${esc(state.status.text)}</span>
        </div>
      </form>`;

    bindReveal(section);
    bind(prefix);
  }

  function bind(prefix) {
    const $ = (id) => section.querySelector(`#${prefix}${id}`);
    for (const field of ["name", "api_key", "api_url", "model"]) {
      $(field).addEventListener("input", (ev) => {
        state.form[field] = ev.target.value;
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
    state.list = await api.listProfiles(kind);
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
    state.list = await api.listProfiles(kind);
    const keepResult = state.formResult;
    edit(saved);
    // 新增時先測再存：把表單上的結果掛到新 id 上，清單那列也看得到。
    if (keepResult && !state.results.has(saved.id)) {
      state.results.set(saved.id, keepResult);
      state.formResult = keepResult;
    }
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
    state.list = await api.listProfiles(kind);
    edit(state.list.profiles.find((p) => p.id === state.list.active) ?? null);
    setStatus(`已刪除「${name}」`);
  }

  async function runTest() {
    const testedId = state.saved?.id ?? null;
    const profile = { ...state.form, id: testedId ?? "" };
    state.testing = true;
    state.formResult = null;
    render();
    let result;
    try {
      result = await api.testProfile(kind, profile);
    } catch (err) {
      result = { ok: false, elapsed_ms: 0, message: String(err) };
    }
    state.testing = false;
    // 結果以 id 記在清單上；測試期間若已切到別組，表單上不顯示這次結果。
    if (testedId) state.results.set(testedId, result);
    if ((state.saved?.id ?? null) === testedId) state.formResult = result;
    render();
  }

  return { load, isDirty };
}
