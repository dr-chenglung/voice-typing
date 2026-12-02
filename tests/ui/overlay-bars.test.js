import { test } from "node:test";
import assert from "node:assert/strict";
import { BAR_COUNT, createBarState, updateBars, spreadLevels, formatElapsed } from "../../ui/overlay/lib/bars.js";

const feed = (s, raw, times) => {
  let h;
  for (let i = 0; i < times; i++) h = updateBars(s, raw);
  return h;
};
const uniform = (v) => Array(BAR_COUNT).fill(v);

test("輸出長度固定且落在 0~1", () => {
  const s = createBarState();
  for (const v of [0, 0.0001, 0.01, 0.5, 2]) {
    const h = updateBars(s, uniform(v));
    assert.equal(h.length, BAR_COUNT);
    assert.ok(h.every((x) => x >= 0 && x <= 1), `v=${v}`);
  }
});

test("全零輸入維持全平", () => assert.ok(feed(createBarState(), uniform(0), 30).every((x) => x === 0)));

test("穩定的背景音量會被校準成幾乎平的", () =>
  assert.ok(feed(createBarState(), uniform(0.003), 60).every((x) => x < 0.05)));

test("大小聲交替時講話的那一下明顯升高，小聲音量與大聲音量都適用", () => {
  for (const base of [0.002, 0.05]) {
    const s = createBarState();
    for (let i = 0; i < 30; i++) updateBars(s, uniform(base));
    const h = feed(s, uniform(base * 8), 3);
    assert.ok(Math.max(...h) > 0.5, `base=${base}`);
  }
});

test("上升快、下降慢", () => {
  const s = createBarState();
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const up = updateBars(s, uniform(0.03));
  assert.ok(Math.max(...up) >= 0.4);
  const peak = Math.max(...feed(s, uniform(0.03), 3));
  const down = Math.max(...updateBars(s, uniform(0.003)));
  assert.ok(down > peak * 0.6);
});

test("相同輸入時中間的條不低於兩端", () => {
  const s = createBarState();
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const h = feed(s, uniform(0.03), 5);
  const mid = Math.floor(BAR_COUNT / 2); // 奇數根時就是正中間那一根
  assert.ok(h[mid] >= h[0] && h[mid] >= h[BAR_COUNT - 1]);
});

test("9 根條：中間 1 根、左右各 4 根", () => assert.equal(BAR_COUNT, 9));

test("相同輸入時呈山形：從中間往兩旁遞減、左右對稱，兩端約為中間的四成", () => {
  const s = createBarState();
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const h = feed(s, uniform(0.03), 8);
  const mid = (BAR_COUNT - 1) / 2;
  for (let d = 1; d <= mid; d++) {
    assert.ok(h[mid - d] < h[mid - d + 1], `左側第 ${d} 格應比內側矮`);
    assert.ok(Math.abs(h[mid - d] - h[mid + d]) < 1e-9, `第 ${d} 格應左右對稱`);
  }
  const ratio = h[0] / h[mid];
  assert.ok(ratio > 0.3 && ratio < 0.5, `ratio=${ratio}`);
});

test("spreadLevels 把各條與平均值的差距放大兩倍", () => {
  const out = spreadLevels([0.5, 0.6, 0.7]);
  [0.4, 0.6, 0.8].forEach((v, i) => assert.ok(Math.abs(out[i] - v) < 1e-9, `i=${i} out=${out[i]}`));
});

test("spreadLevels 結果限制在 0~1，原本為 0 的條維持 0（安靜時不會被拉高）", () => {
  const out = spreadLevels([0, 0.1, 0.9, 1]);
  assert.equal(out[0], 0);
  assert.ok(out.every((x) => x >= 0 && x <= 1));
  assert.equal(out[3], 1);
});

test("各條音量略有不同時，輸出的高低差比輸入更明顯", () => {
  const s = createBarState();
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const raw = uniform(0.03);
  raw[3] = 0.024; // 中間左邊那根小聲一點
  raw[5] = 0.024; // 中間右邊那根也是
  const h = feed(s, raw, 8);
  // 包絡線讓第 3、5 根本來就是中間的 85%；放大差距後應明顯低於 85%
  assert.ok(h[3] / h[4] < 0.75, `ratio=${h[3] / h[4]}`);
});

test("formatElapsed 為 m:ss", () => {
  assert.equal(formatElapsed(0), "0:00");
  assert.equal(formatElapsed(7_400), "0:07");
  assert.equal(formatElapsed(83_000), "1:23");
  assert.equal(formatElapsed(3_600_000), "60:00");
  assert.equal(formatElapsed(-50), "0:00");
});
