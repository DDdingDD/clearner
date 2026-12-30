/**
 * 当前用户范围内的 store 一次性回到初始状态（USR-005、DAT-003；架构 §9.3）。
 * 单独成模块：`Root` 在 `sessionId` 变化时调用，`bootStore` 不需要认识其它 store，避免循环 import。
 * 判题 store 的 `reset` 只清前端状态；后端在切换 / 清空前已确认没有运行中的判题（`USER_SWITCH_BLOCKED`）。
 */

import { useJudgeStore } from "./judgeStore";
import { useLearningStore } from "./learningStore";
import { useProblemStore } from "./problemStore";
import { useQuizStore } from "./quizStore";
import { useSaveStore } from "./saveStore";
import { useSettingsStore } from "./settingsStore";
import { useTutorialStore } from "./tutorialStore";

export function resetUserScopedStores(): void {
  useJudgeStore.getState().reset();
  useSaveStore.getState().reset();
  useProblemStore.getState().reset();
  useLearningStore.getState().reset();
  useTutorialStore.getState().reset();
  useQuizStore.getState().reset();
  useSettingsStore.getState().reset();
}
