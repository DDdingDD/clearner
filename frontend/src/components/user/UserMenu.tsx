/**
 * 头部用户菜单（USR-005；架构 §8.1 `list_users` / `switch_user`）：切换档案 / 新建档案 / 清空进度入口。
 *
 * - 触发按钮 `button[data-user-name]`，其中 `.display-name` 只含名字（冒烟钩子）；
 * - 切换对话框 `[data-switch-user]`：`li.user-item[data-user-id][data-current]` + 建档表单（创建后即切换）；
 * - 切换前先 `flushAll`（去抖中的修改、阅读位置、测验草稿按旧会话写回），失败则不切换；
 *   成功后 `bootStore.switchUser` 已整体替换上下文（新 sessionId），`Root` 据此清空用户范围的 store，
 *   这里只负责回到学习路径页；`USER_SWITCH_BLOCKED`（判题进行中）保持原上下文并提示；
 * - 判题进行中禁用「切换 / 新建」：`create_user` 会把新档案设为当前用户但不轮换会话，若紧接着的
 *   `switch_user` 被阻止，下次启动会落到新档案——干脆不让走到这一步，后端的阻止仍是兜底。
 */

import { Dropdown, Modal, type MenuProps } from "antd";
import { useCallback, useEffect, useState } from "react";
import { useNavigate } from "react-router";

import { gateways, toIpcError, type IpcError } from "../../gateways";
import type { UserSummary } from "../../gateways/types";
import { ROUTES } from "../../lib/routes";
import { notifySessionExpired } from "../../lib/session";
import { currentUserContext, useBootStore } from "../../stores/bootStore";
import { isJudgeRunning, useJudgeStore } from "../../stores/judgeStore";
import { useSaveStore } from "../../stores/saveStore";
import { CreateProfileForm } from "./CreateProfileForm";

function switchErrorText(error: IpcError): string {
  if (error.code === "USER_SWITCH_BLOCKED") {
    return "有判题任务正在进行，取消后再切换用户。";
  }
  return error.message;
}

export function UserMenu({ displayName }: { displayName: string }) {
  const navigate = useNavigate();
  const [open, setOpen] = useState(false);
  const [users, setUsers] = useState<UserSummary[] | null>(null);
  const [switching, setSwitching] = useState<string | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const currentUserId = useBootStore((state) => state.context?.user?.userId ?? null);
  const taskId = useJudgeStore((state) => state.taskId);
  const phase = useJudgeStore((state) => state.phase);
  const judgeBusy = isJudgeRunning({ taskId, phase });

  const refreshList = useCallback(async () => {
    const ctx = currentUserContext();
    if (!ctx) {
      return;
    }
    try {
      setUsers(await gateways.user.list(ctx));
    } catch (caught) {
      notifySessionExpired(caught);
      setError(toIpcError(caught));
    }
  }, []);

  useEffect(() => {
    if (open) {
      setError(null);
      void refreshList();
    }
  }, [open, refreshList]);

  // 切换成功后上下文已是新用户；回学习路径页，页面随 sessionId 重载。
  const switchTo = useCallback(
    async (userId: string) => {
      setSwitching(userId);
      setError(null);
      try {
        // 先按旧会话把去抖中的修改、阅读位置与测验草稿写回（架构 §9.3 固定顺序）；
        // 会话一旦轮换，这些写入只会得到 SESSION_EXPIRED，所以刷盘失败就不切换。
        await useSaveStore.getState().flushAll();
        await useBootStore.getState().switchUser(userId);
        setOpen(false);
        navigate(ROUTES.home);
      } catch (caught) {
        notifySessionExpired(caught);
        setError(toIpcError(caught));
        void refreshList();
      } finally {
        setSwitching(null);
      }
    },
    [navigate, refreshList],
  );

  // 新建档案后立刻切换：create_user 已把它设为当前用户，switch_user 负责轮换会话并返回完整上下文。
  const createAndSwitch = useCallback(
    async (name: string) => {
      const created = await gateways.user.create(name);
      await switchTo(created.userId);
    },
    [switchTo],
  );

  const onMenuClick: MenuProps["onClick"] = ({ key }) => {
    if (key === "switch" || key === "create") {
      setOpen(true);
    } else if (key === "clear") {
      // 清空进度的双重确认在设置页（DAT-004），这里只做入口。
      navigate(ROUTES.settings);
    }
  };

  const items: MenuProps["items"] = [
    {
      key: "switch",
      label: "切换用户…",
      disabled: judgeBusy,
      ...(judgeBusy ? { title: "判题进行中不能切换用户" } : {}),
    },
    { key: "create", label: "新建档案…", disabled: judgeBusy },
    { type: "divider" },
    { key: "clear", label: "清空学习进度…" },
  ];

  return (
    <>
      <Dropdown trigger={["click"]} classNames={{ root: "user-menu" }} menu={{ items, onClick: onMenuClick }}>
        <button type="button" className="user-menu-trigger" data-user-name aria-label="用户菜单" title="用户菜单">
          <span className="display-name">{displayName}</span>
          <span className="muted user-menu-caret" aria-hidden="true">▾</span>
        </button>
      </Dropdown>
      <Modal open={open} title="切换用户" width={520} footer={null} destroyOnHidden onCancel={() => setOpen(false)}>
        <div data-switch-user>
          <ul className="user-list">
            {users === null ? (
              <li className="muted">正在载入档案…</li>
            ) : (
              users.map((user) => {
                const current = user.userId === currentUserId;
                return (
                  <li key={user.userId} className="user-item" data-user-id={user.userId} data-current={current ? "true" : "false"}>
                    <span className="user-name">{user.displayName}</span>
                    {current ? (
                      <span className="tag tag-info">当前</span>
                    ) : (
                      <button
                        type="button"
                        data-switch-to={user.userId}
                        disabled={switching !== null}
                        onClick={() => void switchTo(user.userId)}
                      >
                        {switching === user.userId ? "正在切换…" : "切换"}
                      </button>
                    )}
                  </li>
                );
              })
            )}
          </ul>
          {error ? (
            <div className="error" role="alert" data-switch-error={error.code}>
              {switchErrorText(error)}
            </div>
          ) : null}
          <h3 className="user-create-title">新建档案</h3>
          <CreateProfileForm onSubmit={createAndSwitch} />
        </div>
      </Modal>
    </>
  );
}
