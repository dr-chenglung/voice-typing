// AI 潤飾模式頁：用單選決定「不使用 AI 潤飾／基本型／積極型／自訂／翻譯」，點選立即生效。
// （原本的「AI 整理風格」與「翻譯模式」兩頁合併而來；翻譯不再有獨立的勾選框，改成這裡的一個選項。）
// 基本型、積極型的提示詞唯讀顯示（讓使用者知道它怎麼寫的）；自訂型由使用者自己寫整份提示詞，
// 文字存在 Rust 端的 custom_prompt.txt（不進 config.toml）。
// 翻譯卡片裡可設定目標語言（按「儲存」才存）；選著翻譯時另外可切換是否智慧排版（enable_formatting）。
import * as api from "../api.js";
import {
  MODE_CHOICES,
  modeFromConfig,
  configPatchForMode,
  planCustomSelection,
  PRESET_LANGUAGES,
  languageSelection,
  resolveTargetLanguage,
} from "../lib/settings.js";
import { escapeHtml as esc } from "../lib/html.js";

const CUSTOM_WARNING =
  "這份提示詞完全由你負責。刪掉「不回答逐字稿」「不翻譯」這類防護規則，模型可能把逐字稿裡的問題當成要回答的問題。" +
  "個人詞彙表有填的話，會自動附加在提示詞後面。";

const LANGUAGE_LABELS = {
  English: "英文 English",
  Japanese: "日文 Japanese",
  Korean: "韓文 Korean",
  "Simplified Chinese": "簡體中文 Simplified Chinese",
  "Traditional Chinese": "繁體中文 Traditional Chinese",
  Spanish: "西班牙文 Spanish",
  Vietnamese: "越南文 Vietnamese",
};

let section = null;
let ctx = null;
let prompts = { basic: "", active: "", custom: "" };
let savedCustom = ""; // 已經存檔的自訂文字
let customText = ""; // 文字框目前的內容；重畫時要保留，所以不能只放在 DOM 裡
let savedLanguage = ""; // 已經存檔的目標語言
let langSelect = ""; // 目標語言下拉目前的值（同樣要在重畫時保留）
let langCustom = ""; // 自訂目標語言輸入框目前的值
const expanded = new Set(); // 目前展開的卡片

function setStatus(text, isError = false) {
  const el = section.querySelector(".status-text");
  el.textContent = text;
  el.classList.toggle("error", isError);
}

const currentLanguage = () => resolveTargetLanguage(langSelect, langCustom);

function toggleLabel(id, open) {
  const word = id === "custom" ? "編輯提示詞" : id === "translate" ? "翻譯設定" : "檢視提示詞";
  return `${open ? "▾" : "▸"} ${word}`;
}

function translatePanel(cfg, isActive) {
  const options = PRESET_LANGUAGES.map(
    (lang) => `<option value="${lang}"${langSelect === lang ? " selected" : ""}>${LANGUAGE_LABELS[lang]}</option>`,
  ).join("");
  // 排版切換只在選著翻譯時出現：enable_formatting 也決定整理風格是基本型還是積極型，
  // 沒選翻譯時改它會讓上面的選項跟著變，容易混淆。
  const formatting = isActive
    ? `<label class="checkbox"><input type="checkbox" id="translate_formatting"${cfg.enable_formatting ? " checked" : ""} />翻譯時使用積極型排版（長內容分段、條列）</label>`
    : "";
  return `
    <label>目標語言
      <select id="target_language_select">${options}
        <option value="__custom__"${langSelect === "__custom__" ? " selected" : ""}>自訂…</option>
      </select>
    </label>
    <label id="target_language_custom_row"${langSelect === "__custom__" ? "" : " hidden"}>
      自訂目標語言（英文語言名稱，例：French）
      <input type="text" id="target_language_custom" value="${esc(langCustom)}" placeholder="French" />
    </label>
    <div class="actions">
      <button type="button" class="small" data-save-language>儲存目標語言</button>
    </div>
    ${formatting}
    <p class="hint">翻譯使用自己的提示詞，與上面四種整理風格無關，也會用到「語言模型 API」頁使用中的連線。</p>`;
}

function cardHtml(choice, isActive, cfg) {
  const id = esc(choice.id);
  const open = expanded.has(choice.id);
  let panelBody = "";
  if (choice.id === "basic" || choice.id === "active") {
    panelBody = `<textarea class="prompt-text" data-prompt="${id}" readonly rows="12">${esc(prompts[choice.id])}</textarea>`;
  } else if (choice.id === "custom") {
    panelBody = `
      <p class="hint warning-text">${esc(CUSTOM_WARNING)}</p>
      <textarea class="prompt-text" data-prompt="custom" rows="12" spellcheck="false" placeholder="在這裡寫你自己的整份提示詞；也可以先按下面的按鈕複製內建提示詞再修改。">${esc(customText)}</textarea>
      <div class="actions">
        <button type="button" class="secondary small" data-copy="basic">從基本型複製</button>
        <button type="button" class="secondary small" data-copy="active">從積極型複製</button>
        <button type="button" class="small" data-save-custom>儲存</button>
      </div>`;
  } else if (choice.id === "translate") {
    panelBody = translatePanel(cfg, isActive);
  }
  const toggle = panelBody
    ? `<button type="button" class="link" data-view="${id}">${toggleLabel(choice.id, open)}</button>
       <div class="prompt-panel" data-panel="${id}"${open ? "" : " hidden"}>${panelBody}</div>`
    : "";
  const desc = choice.id === "translate" ? `${choice.description}目前目標語言：${savedLanguage}` : choice.description;
  return `<div class="style-card${isActive ? " active" : ""}">
    <label class="style-head">
      <input type="radio" name="style_choice" value="${id}"${isActive ? " checked" : ""} />
      <span class="style-text"><span class="style-name">${esc(choice.name)}</span><span class="style-desc">${esc(desc)}</span></span>
    </label>
    ${toggle}
  </div>`;
}

async function draw(note = "", isError = false) {
  const [cfg, loaded] = await Promise.all([api.getConfig(), api.getStylePrompts()]);
  prompts = loaded;
  savedLanguage = cfg.target_language;
  const current = modeFromConfig(cfg);
  section.innerHTML = `
    <h1 class="page-title">AI 潤飾模式</h1>
    <p class="page-desc">決定辨識出的文字要怎麼處理：交給語言模型整理（三種風格），或直接翻譯成其他語言。選項點一下就生效，下一次錄音就會套用。</p>
    <div class="style-list">${MODE_CHOICES.map((c) => cardHtml(c, c.id === current, cfg)).join("")}</div>
    <p class="hint">這裡的模式都要用到語言模型（「不使用 AI 潤飾」除外），請先在「語言模型 API」頁填好連線。</p>
    <span class="status-text" role="status"></span>`;
  bind();
  if (note) setStatus(note, isError);
}

function bind() {
  for (const input of section.querySelectorAll("input[name=style_choice]")) {
    input.addEventListener("change", () => choose(input.value));
  }
  for (const btn of section.querySelectorAll("button[data-view]")) {
    btn.addEventListener("click", () => toggleView(btn));
  }
  const textarea = section.querySelector("textarea[data-prompt=custom]");
  textarea.addEventListener("input", () => {
    customText = textarea.value;
  });
  for (const btn of section.querySelectorAll("button[data-copy]")) {
    btn.addEventListener("click", async () => {
      // 文字框裡有還沒存的內容時，複製會把它蓋掉：先確認，免得誤按就弄丟一長段文字。
      if (customText.trim() && customText !== savedCustom) {
        if (!(await ctx.confirm("文字框裡有還沒儲存的內容，複製會覆蓋它，確定要覆蓋嗎？"))) return;
      }
      customText = prompts[btn.dataset.copy];
      textarea.value = customText;
    });
  }
  section.querySelector("button[data-save-custom]").addEventListener("click", saveCustom);

  const select = section.querySelector("#target_language_select");
  const customRow = section.querySelector("#target_language_custom_row");
  const customInput = section.querySelector("#target_language_custom");
  select.addEventListener("change", () => {
    langSelect = select.value;
    customRow.hidden = langSelect !== "__custom__";
  });
  customInput.addEventListener("input", () => {
    langCustom = customInput.value;
  });
  section.querySelector("button[data-save-language]").addEventListener("click", saveLanguage);

  const formatting = section.querySelector("#translate_formatting");
  formatting?.addEventListener("change", async () => {
    const wanted = formatting.checked;
    try {
      await api.saveFields({ enable_formatting: wanted });
      setStatus(wanted ? "翻譯時使用積極型排版" : "翻譯時不排版");
      ctx.refreshStatus(); // 狀態列會顯示「翻譯 → X（積極型）」
    } catch (err) {
      formatting.checked = !wanted;
      setStatus(`切換失敗：${err}`, true);
    }
  });
}

// 展開／收合只動這一張卡片，不重畫整頁，才不會弄丟還沒存的內容。
function toggleView(btn) {
  const id = btn.dataset.view;
  const panel = section.querySelector(`div[data-panel=${id}]`);
  const open = panel.hidden; // 目前收合 → 要展開
  panel.hidden = !open;
  if (open) expanded.add(id);
  else expanded.delete(id);
  btn.textContent = toggleLabel(id, open);
}

async function choose(id) {
  setStatus("");
  let saveFirst = false;
  if (id === "custom") {
    const plan = planCustomSelection(customText, savedCustom);
    if (plan.error) {
      // 文字框空白：直接顯示錯誤並展開編輯區，不存任何東西（避免蓋掉已存的提示詞）。
      expanded.add("custom");
      await draw(plan.error, true);
      return;
    }
    saveFirst = plan.saveFirst;
  }
  try {
    // 選自訂時，文字框裡還沒存的內容要先存起來，否則選了卻讀不到。
    if (saveFirst) {
      await api.saveCustomPrompt(customText);
      savedCustom = customText;
    }
    await api.saveFields(configPatchForMode(id));
  } catch (err) {
    // 失敗（例如自訂文字還是空的）：展開編輯區讓使用者看到，並重畫以還原單選。
    if (id === "custom") expanded.add("custom");
    await draw(String(err), true);
    return;
  }
  if (id === "custom" || id === "translate") expanded.add(id);
  // 寫清楚切換成什麼、何時生效；只寫「已切換」會看不出切換了什麼（2026-12-01 使用者回饋）。
  const name = MODE_CHOICES.find((c) => c.id === id)?.name ?? id;
  await draw(`已改用「${name}」，下一次錄音開始套用`);
  ctx.refreshStatus();
}

async function saveCustom() {
  try {
    await api.saveCustomPrompt(customText);
    savedCustom = customText;
    setStatus("已儲存");
  } catch (err) {
    setStatus(`儲存失敗：${err}`, true);
  }
}

async function saveLanguage() {
  const lang = currentLanguage();
  if (!lang) {
    setStatus("請輸入自訂目標語言", true);
    return;
  }
  try {
    await api.saveFields({ target_language: lang });
  } catch (err) {
    setStatus(`儲存失敗：${err}`, true);
    return;
  }
  await draw("目標語言已儲存");
  ctx.refreshStatus();
}

export async function load(sec, context) {
  section = sec;
  ctx = context;
  const [cfg, loaded] = await Promise.all([api.getConfig(), api.getStylePrompts()]);
  savedCustom = loaded.custom;
  customText = loaded.custom;
  const sel = languageSelection(cfg.target_language);
  langSelect = sel.select;
  langCustom = sel.custom;
  expanded.clear();
  const mode = modeFromConfig(cfg);
  if (mode === "custom" || mode === "translate") expanded.add(mode);
  await draw();
}

/** 自訂提示詞或目標語言有還沒存的內容時，離開頁面前要先確認。 */
export function isDirty() {
  return customText !== savedCustom || currentLanguage() !== savedLanguage;
}
