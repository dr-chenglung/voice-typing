// 多組 API 連線的純邏輯（範本、命名、測試結果格式），供語音辨識／AI 整理兩頁共用。

/**
 * 「從範本新增」的選項，只先填網址與模型，金鑰由使用者補。
 * 模型名稱查證日期 2026-11-30（Groq、OpenAI 官方文件）：
 * - Groq 語音辨識 whisper-large-v3-turbo：官方建議的多語言、最佳性價比選項。
 * - OpenAI 語音辨識 gpt-4o-mini-transcribe：只支援 response_format=json，正好是本程式送的格式。
 * - Groq 對話 openai/gpt-oss-120b：與程式預設值相同。
 * - OpenAI 對話 gpt-5.4-mini：官方標示為高流量、低延遲用途的現行模型。
 * 供應商會更換模型，使用者可以在表單直接改名稱。
 */
export const TEMPLATES = {
  stt: [
    { id: "groq", name: "Groq", api_url: "https://api.groq.com/openai/v1/audio/transcriptions", model: "whisper-large-v3-turbo" },
    { id: "openai", name: "OpenAI", api_url: "https://api.openai.com/v1/audio/transcriptions", model: "gpt-4o-mini-transcribe" },
  ],
  llm: [
    { id: "groq", name: "Groq", api_url: "https://api.groq.com/openai/v1/chat/completions", model: "openai/gpt-oss-120b" },
    { id: "openai", name: "OpenAI", api_url: "https://api.openai.com/v1/chat/completions", model: "gpt-5.4-mini" },
  ],
};

/** 名稱已被使用就加上數字（「Groq」→「Groq 2」→「Groq 3」），Rust 端不允許同名。 */
export function uniqueName(base, profiles) {
  const taken = new Set(profiles.map((p) => p.name));
  if (!taken.has(base)) return base;
  let n = 2;
  while (taken.has(`${base} ${n}`)) n += 1;
  return `${base} ${n}`;
}

export function blankProfile() {
  return { id: "", name: "", api_url: "", api_key: "", model: "" };
}

/** 依範本產生一組尚未存檔的連線（id 空白＝新增）。 */
export function fromTemplate(kind, templateId, profiles) {
  const t = TEMPLATES[kind].find((x) => x.id === templateId);
  return { ...blankProfile(), name: uniqueName(t.name, profiles), api_url: t.api_url, model: t.model };
}

/** Rust 回傳的 TestResult 轉成畫面上的一行字。 */
export function formatTestResult(r) {
  if (r.ok) return { text: `✓ ${r.message}，${(r.elapsed_ms / 1000).toFixed(1)} 秒`, ok: true };
  return { text: `✗ ${r.message}`, ok: false };
}

/** 使用中那組的名稱；找不到回空字串。 */
export function activeName(list) {
  return list.profiles.find((p) => p.id === list.active)?.name ?? "";
}

const FIELDS = ["name", "api_url", "api_key", "model"];

/** 表單和存檔時的內容是否不同；新增中（saved 為 null）時，任何欄位有填就算有修改。 */
export function isFormDirty(form, saved) {
  const base = saved ?? blankProfile();
  return FIELDS.some((f) => (form[f] ?? "") !== (base[f] ?? ""));
}
