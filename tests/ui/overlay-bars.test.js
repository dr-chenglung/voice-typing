import { test } from "node:test";
import assert from "node:assert/strict";
import { BAR_COUNT, createBarState, updateBars, formatElapsed } from "../../ui/overlay/lib/bars.js";

const feed = (s, raw, times) => {
  let h;
  for (let i = 0; i < times; i++) h = updateBars(s, raw);
  return h;
};
const uniform = (v) => Array(BAR_COUNT).fill(v);
// 不加隨機變化（倍率固定 1），檢查形狀與平滑的測試才不會每次結果不同。
const steady = () => createBarState({ jitter: () => 1 });

test("輸出長度固定且落在 0~1", () => {
  const s = steady();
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
    const s = steady();
    for (let i = 0; i < 30; i++) updateBars(s, uniform(base));
    const h = feed(s, uniform(base * 8), 3);
    assert.ok(Math.max(...h) > 0.5, `base=${base}`);
  }
});

test("上升比下降快，但停止說話後一幀內就明顯掉下來（彈跳感）", () => {
  const s = steady();
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const up = updateBars(s, uniform(0.03));
  assert.ok(Math.max(...up) >= 0.6, `up=${Math.max(...up)}`);
  const peak = Math.max(...feed(s, uniform(0.03), 3));
  const down = Math.max(...updateBars(s, uniform(0.003)));
  assert.ok(down < peak * 0.7, "一幀內至少掉三成");
  assert.ok(down > peak * 0.4, "但不會瞬間歸零，下降仍比上升慢");
});

test("相同輸入時中間的條不低於兩端", () => {
  const s = steady();
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const h = feed(s, uniform(0.03), 5);
  const mid = Math.floor(BAR_COUNT / 2); // 奇數根時就是正中間那一根
  assert.ok(h[mid] >= h[0] && h[mid] >= h[BAR_COUNT - 1]);
});

test("9 根條：中間 1 根、左右各 4 根", () => assert.equal(BAR_COUNT, 9));

test("相同輸入時呈山形：從中間往兩旁遞減、左右對稱，兩端約為中間的四成", () => {
  const s = steady();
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

test("預設的隨機倍率落在 0.5~1.15", () => {
  const s = createBarState();
  for (let i = 0; i < 1000; i++) {
    const k = s.jitter();
    assert.ok(k >= 0.5 && k < 1.15, `k=${k}`);
  }
});

test("每根條各自乘上隨機倍率：相同輸入時高低錯落", () => {
  const ks = [1, 0.5, 1, 0.5, 1, 0.5, 1, 0.5, 1];
  let n = 0;
  const s = createBarState({ jitter: () => ks[n++ % ks.length] });
  for (let i = 0; i < 30; i++) updateBars(s, uniform(0.003));
  const h = feed(s, uniform(0.03), 1);
  // 第 4 根（中間，倍率 1）與第 3 根（倍率 0.5、包絡線 0.85）差距應明顯大於只有包絡線時的 85%
  assert.ok(h[3] / h[4] < 0.6, `ratio=${h[3] / h[4]}`);
});

test("formatElapsed 為 m:ss", () => {
  assert.equal(formatElapsed(0), "0:00");
  assert.equal(formatElapsed(7_400), "0:07");
  assert.equal(formatElapsed(83_000), "1:23");
  assert.equal(formatElapsed(3_600_000), "60:00");
  assert.equal(formatElapsed(-50), "0:00");
});
