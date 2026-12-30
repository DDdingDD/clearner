/**
 * 每用户设置（EDT-003；架构 §9.1）：目前只有编辑器字号，设置页与 `Mod-=/-` 共用同一入口。
 *
 * - 范围 12–28 与后端 `settings.rs` 一致；越界由前端 clamp，后端仍会再校验一次；
 * - `setFontSize` 乐观更新，失败回滚到请求前的值并记 `IpcError`；相同值不发请求；
 * - 字号随当前用户走：`Root` 在 `user` 变化时 `load`。
 */

import { create } from "zustand";

import { toIpcError, type IpcError } from "../gateways/ipc";
import type { SettingsPatch, UserContext, UserSettings } from "../gateways/types";
import { notifySessionExpired } from "../lib/session";
import type { LoadStatus } from "./problemStore";

export const FONT_MIN = 12;
export const FONT_MAX = 28;
export const FONT_DEFAULT = 15;

/** 非有限值回到默认；其余四舍五入后夹到 [FONT_MIN, FONT_MAX]。 */
export function clampFontSize(size: number): number {
  if (!Number.isFinite(size)) {
    return FONT_DEFAULT;
  }
  return Math.min(FONT_MAX, Math.max(FONT_MIN, Math.round(size)));
}

export interface SettingsDeps {
  getSettings(userContext: UserContext): Promise<UserSettings>;
  updateSettings(userContext: UserContext, patch: SettingsPatch): Promise<UserSettings>;
}

interface SettingsStoreState {
  deps: SettingsDeps;
  status: LoadStatus;
  /** 当前生效的字号；`load` 到达前为默认值。 */
  fontSize: number;
  error: IpcError | null;
  configure(deps: SettingsDeps): void;
  load(userContext: UserContext): Promise<void>;
  /** 乐观更新；返回后端是否接受。与当前值相同（且已加载）时直接返回 true 不发请求。 */
  setFontSize(userContext: UserContext, size: number): Promise<boolean>;
  /** 回到初始状态（切换用户 / 测试）。 */
  reset(): void;
}

function unconfigured(): never {
  throw new Error("settingsStore 未配置网关");
}

const INITIAL: Pick<SettingsStoreState, "status" | "fontSize" | "error"> = {
  status: "idle",
  fontSize: FONT_DEFAULT,
  error: null,
};

export const useSettingsStore = create<SettingsStoreState>()((set, get) => {
  let loadSeq = 0;
  let setSeq = 0;

  return {
    deps: {
      getSettings: async () => unconfigured(),
      updateSettings: async () => unconfigured(),
    },
    ...INITIAL,

    configure: (deps) => set({ deps }),

    load: async (userContext) => {
      const seq = ++loadSeq;
      set({ status: "loading", error: null });
      try {
        const settings = await get().deps.getSettings(userContext);
        if (seq === loadSeq) {
          set({ fontSize: clampFontSize(settings.fontSize), status: "ready" });
        }
      } catch (error) {
        if (seq === loadSeq) {
          set({ status: "failed", error: toIpcError(error) });
        }
      }
    },

    setFontSize: async (userContext, size) => {
      const target = clampFontSize(size);
      const previous = get().fontSize;
      // 未加载前本地可能还是默认值：即使相同也要写，免得覆盖不了已存的设置。
      if (target === previous && get().status === "ready") {
        return true;
      }
      const seq = ++setSeq;
      set({ fontSize: target, error: null });
      try {
        const settings = await get().deps.updateSettings(userContext, { fontSize: target });
        if (seq === setSeq) {
          set({ fontSize: clampFontSize(settings.fontSize), status: "ready" });
        }
        return true;
      } catch (error) {
        // 期间又有新的字号请求时不回滚，以新请求的结果为准。
        if (seq === setSeq) {
          notifySessionExpired(error);
          set({ fontSize: previous, error: toIpcError(error) });
        }
        return false;
      }
    },

    reset: () => {
      loadSeq += 1;
      setSeq += 1;
      set({ ...INITIAL });
    },
  };
});
