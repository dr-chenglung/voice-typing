// 語音辨識頁：多組 STT 連線，點圓點切換使用中的那組（頁面邏輯見 profiles-page.js）。
import { makeProfilesPage } from "../profiles-page.js";

export const { load, isDirty } = makeProfilesPage({
  kind: "stt",
  title: "語音辨識 API",
  description: "可以存多組語音轉文字的連線。某一組出問題或額度用完時，點左邊的圓點切換到另一組。",
});
