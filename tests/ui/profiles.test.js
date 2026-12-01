import { test } from "node:test";
import assert from "node:assert/strict";
import {
  TEMPLATES,
  uniqueName,
  fromTemplate,
  blankProfile,
  formatTestResult,
  activeName,
  isFormDirty,
  VOCAB_MODES,
  withDefaults,
  resultFor,
} from "../../ui/app/lib/profiles.js";

test("uniqueName adds a number when taken", () => {
  assert.equal(uniqueName("Groq", [{ name: "Groq" }, { name: "Groq 2" }]), "Groq 3");
  assert.equal(uniqueName("OpenAI", [{ name: "Groq" }]), "OpenAI");
});

test("fromTemplate fills url and model, leaves key blank", () => {
  const p = fromTemplate("stt", "groq", []);
  assert.equal(p.api_url, "https://api.groq.com/openai/v1/audio/transcriptions");
  assert.equal(p.api_key, "");
  assert.equal(p.id, "");
  assert.equal(p.name, "Groq");
  assert.ok(p.model);
});

test("fromTemplate avoids duplicate names", () => {
  assert.equal(fromTemplate("llm", "openai", [{ name: "OpenAI" }]).name, "OpenAI 2");
});

test("every template has name, url and model", () => {
  for (const kind of ["stt", "llm"]) {
    assert.equal(TEMPLATES[kind].length, 2);
    for (const t of TEMPLATES[kind]) {
      assert.ok(t.id && t.name && t.model);
      assert.ok(t.api_url.startsWith("https://"));
    }
  }
});

test("blankProfile：五個欄位空白，送個人詞彙預設為自動", () => {
  assert.deepEqual(blankProfile(), { id: "", name: "", api_url: "", api_key: "", model: "", vocab_mode: "auto" });
});

test("formatTestResult", () => {
  assert.deepEqual(formatTestResult({ ok: true, elapsed_ms: 1234, message: "連線成功" }), {
    text: "✓ 連線成功，1.2 秒",
    ok: true,
  });
  const fail = formatTestResult({ ok: false, elapsed_ms: 800, message: "STT 失敗（429 Too Many Requests）: limit" });
  assert.equal(fail.ok, false);
  assert.ok(fail.text.startsWith("✗ "));
  assert.ok(fail.text.includes("429"));
});

test("activeName returns the active profile name", () => {
  const list = { active: "llm-2", profiles: [{ id: "llm-1", name: "A" }, { id: "llm-2", name: "B" }] };
  assert.equal(activeName(list), "B");
  assert.equal(activeName({ ...list, active: "llm-9" }), "");
});

test("isFormDirty", () => {
  const saved = { id: "stt-1", name: "A", api_url: "u", api_key: "k", model: "m" };
  assert.equal(isFormDirty({ ...saved }, saved), false);
  assert.equal(isFormDirty({ ...saved, api_key: "k2" }, saved), true);
  assert.equal(isFormDirty(blankProfile(), null), false);
  assert.equal(isFormDirty({ ...blankProfile(), name: "x" }, null), true);
});

test("resultFor shows a result only for the exact values that were tested", () => {
  const tested = { id: "stt-2", name: "OpenAI", api_url: "u", api_key: "new-key", model: "m" };
  const entry = { result: { ok: true, elapsed_ms: 900, message: "連線成功" }, snapshot: { ...tested } };
  assert.deepEqual(resultFor(entry, tested), entry.result);
  // 測的是表單上未存的新金鑰，清單那列存的仍是舊金鑰：不可顯示 ✓
  assert.equal(resultFor(entry, { ...tested, api_key: "old-key" }), null);
  // 測過之後又改了模型：結果不再代表目前的內容
  assert.equal(resultFor(entry, { ...tested, model: "m2" }), null);
  assert.equal(resultFor(undefined, tested), null);
});

test("VOCAB_MODES：自動、完整送、不送", () => {
  assert.deepEqual(VOCAB_MODES.map((m) => m.id), ["auto", "always", "never"]);
  assert.equal(VOCAB_MODES[0].label, "自動（建議）");
});

test("withDefaults：Rust 省略的 vocab_mode 補成 auto，有值的保留", () => {
  const fromRust = { id: "stt-1", name: "a", api_url: "u", api_key: "k", model: "m" };
  assert.equal(withDefaults(fromRust).vocab_mode, "auto");
  assert.equal(withDefaults({ ...fromRust, vocab_mode: "never" }).vocab_mode, "never");
});

test("isFormDirty：改了送個人詞彙的選項也算修改", () => {
  const saved = withDefaults({ id: "stt-1", name: "a", api_url: "u", api_key: "k", model: "m" });
  assert.equal(isFormDirty({ ...saved }, saved), false);
  assert.equal(isFormDirty({ ...saved, vocab_mode: "never" }, saved), true);
});

test("fromTemplate：範本預設為自動", () => {
  assert.equal(fromTemplate("stt", "groq", []).vocab_mode, "auto");
});
