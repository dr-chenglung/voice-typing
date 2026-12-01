// 多組 API 連線的純邏輯（範本、命名、測試結果格式），供語音辨識／語言模型兩頁共用。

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

/**
 * 語音辨識連線的「送個人詞彙」選項（Rust 端 `VocabMode`）。
 * 設計見 docs/superpowers/specs/2026-12-01-stt-vocabulary-mode-design.md。
 */
export const VOCAB_MODES = [
  { id: "auto", label: "自動（建議）" },
  { id: "always", label: "完整送" },
  { id: "never", label: "不送" },
];

export function blankProfile() {
  return { id: "", name: "", api_url: "", api_key: "", model: "", vocab_mode: "auto" };
}

/** Rust 存檔時省略預設值（自動），讀回來補上，表單與「有沒有修改」的比較才一致。 */
export function withDefaults(profile) {
  return { ...profile, vocab_mode: profile.vocab_mode ?? "auto" };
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

const FIELDS = ["name", "api_url", "api_key", "model", "vocab_mode"];

/** 表單和存檔時的內容是否不同；新增中（saved 為 null）時，任何欄位有填就算有修改。 */
export function isFormDirty(form, saved) {
  const a = withDefaults(form);
  const b = withDefaults(saved ?? blankProfile());
  return FIELDS.some((f) => (a[f] ?? "") !== (b[f] ?? ""));
}

const TESTED_FIELDS = ["api_url", "api_key", "model"];

/**
 * 測試結果只代表「當時送出的那組網址／金鑰／模型」。entry 為 { result, snapshot }；
 * profile（清單那列或表單）的這三個值和 snapshot 完全相同才回傳結果，否則回 null。
 * 避免「表單貼新金鑰測過 ✓、沒存就離開，清單那列還掛著 ✓」這種誤導。名稱不影響連線，不比對。
 */
export function resultFor(entry, profile) {
  if (!entry) return null;
  const same = TESTED_FIELDS.every((f) => String(profile[f] ?? "").trim() === String(entry.snapshot[f] ?? "").trim());
  return same ? entry.result : null;
}
