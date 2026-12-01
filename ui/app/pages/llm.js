// 語言模型 API 頁：多組語言模型連線（整理文字與翻譯共用使用中的那組，頁面邏輯見 profiles-page.js）。
// 「是否使用 AI 潤飾、怎麼潤飾」在「AI 潤飾模式」頁選擇，這頁不再有啟用勾選框。
import { makeProfilesPage } from "../profiles-page.js";

export const { load, isDirty } = makeProfilesPage({
  kind: "llm",
  title: "語言模型 API",
  description:
    "可以存多組語言模型連線，點左邊的圓點切換使用中的那組。是否使用 AI 潤飾、怎麼潤飾，請到「AI 潤飾模式」頁選擇。",
  hintText: "使用中的這組連線也會用在翻譯模式。",
});
