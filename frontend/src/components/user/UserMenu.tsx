/**
 * 头部用户菜单（USR-005/006；架构 §8.1 `list_users` / `switch_user` / `rename_user` / `delete_user`）：
 * 切换档案 / 新建档案 / 重命名 / 删除 / 清空进度入口。
 *
 * - 触发按钮 `button[data-user-name]`，其中 `.display-name` 只含名字（冒烟钩子）；
 * - 切换对话框 `[data-switch-user]`：`li.user-item[data-user-id][data-current]` + 建档表单（创建后即切换）；
 * - 切换前先 `flushAll`（去抖中的修改、阅读位置、测验草稿按旧会话写回），失败则不切换；
 *   成功后 `bootStore.switchUser` 已整体替换上下文（新 sessionId），`Root` 据此清空用户范围的 store，
 *   这里只负责回到学习路径页；`USER_SWITCH_BLOCKED`（判题进行中）保持原上下文并提示；
 * - 判题进行中禁用「切换 / 新建 / 删除」：`create_user` 会把新档案设为当前用户但不轮换会话，若紧接着的
 *   `switch_user` 被阻止，下次启动会落到新档案——干脆不让走到这一步，后端的阻止仍是兜底；
 * - 重命名（USR-006）：行内表单，不轮换会话；改名的是当前用户时 `bootStore.renameUser` 只替换
 *   `context.user`，头部名字随之更新；
 * - 删除（USR-006）：与清空进度相同的两步 `modal.confirm`，只能删非当前档案；不轮换会话、不需要刷盘
 *   （被删档案的代码随目录一起删除）。错误只按 `code` 分支：`USER_SWITCH_BLOCKED` 可重试，
 *   `USER_DELETE_BLOCKED{reason}` 不可重试。
 */

import { App as AntdApp, Dropdown, Modal, type MenuProps } from "antd";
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
import { DISPLAY_NAME_MAX_CHARS, DisplayNameField, displayNameState } from "./DisplayNameField";

/** `OperationError.detail.reason`（可选字段），用于区分同一错误码下的原因；其它 `detail` 形状一律 `null`。 */
function detailReason(error: IpcError): string | null {
  if (typeof error.detail !== "object" || error.detail === null) {
    return null;
  }
  const reason = (error.detail as Record<string, unknown>)["reason"];
  return typeof reason === "string" ? reason : null;
}

function switchErrorText(error: IpcError): string {
  if (error.code === "USER_SWITCH_BLOCKED") {
    return "有判题任务正在进行，取消后再切换用户。";
  }
  return error.message;
}

function renameErrorText(error: IpcError): string {
  if (error.code === "INTERNAL_ERROR" && detailReason(error) === "invalid-display-name") {
    return `名字需为 1–${DISPLAY_NAME_MAX_CHARS} 个字符。`;
  }
  return error.message;
}

function deleteErrorText(error: IpcError): string {
  if (error.code === "USER_SWITCH_BLOCKED") {
    return "有判题任务正在进行，取消后再删除。";
  }
  if (error.code === "USER_DELETE_BLOCKED") {
    return detailReason(error) === "current-user"
      ? "不能删除当前使用的档案，请先切换到其它档案。"
      : "至少要保留一个档案。";
  }
  return error.message;
}

/** 删除按钮的禁用原因（`data-delete-disabled-reason`）；可删时为 null。 */
function deleteDisabledReason(judgeBusy: boolean, userCount: number): "judge-active" | "last-profile" | null {
  if (judgeBusy) {
    return "judge-active";
  }
  if (userCount <= 1) {
    return "last-profile";
  }
  return null;
}

export function UserMenu({ displayName }: { displayName: string }) {
  const navigate = useNavigate();
  const { modal } = AntdApp.useApp();
  const [open, setOpen] = useState(false);
  const [users, setUsers] = useState<UserSummary[] | null>(null);
  const [switching, setSwitching] = useState<string | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  // 重命名：同一时间只展开一个行内表单。
  const [renaming, setRenaming] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [renameError, setRenameError] = useState<IpcError | null>(null);
  const [saving, setSaving] = useState(false);
  // 删除：两步确认后置 busy；错误显示在列表下方。
  const [deleting, setDeleting] = useState(false);
  const [deleteError, setDeleteError] = useState<IpcError | null>(null);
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
      setDeleteError(null);
      setRenaming(null);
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

  const startRename = (user: UserSummary) => {
    setRenaming(user.userId);
    setDraft(user.displayName);
    setRenameError(null);
  };

  const submitRename = async (userId: string) => {
    const { trimmed, valid } = displayNameState(draft);
    if (!valid || saving) {
      return;
    }
    setSaving(true);
    setRenameError(null);
    try {
      const updated = await useBootStore.getState().renameUser(userId, trimmed);
      setUsers((prev) => prev?.map((user) => (user.userId === updated.userId ? updated : user)) ?? prev);
      setRenaming(null);
    } catch (caught) {
      notifySessionExpired(caught);
      setRenameError(toIpcError(caught));
    } finally {
      setSaving(false);
    }
  };

  const confirmDelete = (user: UserSummary) => {
    modal.confirm({
      title: "再次确认：永久删除档案",
      className: "confirm-delete-user-step-2",
      content: (
        <>
          确定要删除 <strong>{user.displayName}</strong> 吗？代码文件与全部学习记录都无法找回。
        </>
      ),
      okText: "删除档案",
      okButtonProps: { danger: true },
      cancelText: "取消",
      onOk: async () => {
        setDeleting(true);
        setDeleteError(null);
        try {
          setUsers(await useBootStore.getState().deleteUser(user.userId));
          setRenaming(null);
        } catch (caught) {
          notifySessionExpired(caught);
          setDeleteError(toIpcError(caught));
          void refreshList();
        } finally {
          setDeleting(false);
        }
      },
    });
  };

  const startDelete = (user: UserSummary) => {
    modal.confirm({
      title: `删除档案「${user.displayName}」？`,
      className: "confirm-delete-user-step-1",
      content: (
        <>
          将永久删除 <strong>{user.displayName}</strong> 的全部代码文件、练习进度、提交记录、测验成绩与草稿、
          教程阅读进度和字号设置。此操作不可撤销。
        </>
      ),
      okText: "继续",
      cancelText: "取消",
      onOk: () => confirmDelete(user),
    });
  };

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
                const isRenaming = renaming === user.userId;
                const disabledReason = deleteDisabledReason(judgeBusy, users.length);
                return (
                  <li key={user.userId} className="user-item" data-user-id={user.userId} data-current={current ? "true" : "false"}>
                    <span className="user-name">{user.displayName}</span>
                    {current ? <span className="tag tag-info">当前</span> : null}
                    <button
                      type="button"
                      data-rename-user={user.userId}
                      disabled={switching !== null || deleting || (renaming !== null && !isRenaming)}
                      aria-expanded={isRenaming}
                      onClick={() => (isRenaming ? setRenaming(null) : startRename(user))}
                    >
                      {isRenaming ? "收起" : "重命名"}
                    </button>
                    {current ? null : (
                      <button
                        type="button"
                        className="danger"
                        data-delete-user={user.userId}
                        disabled={disabledReason !== null || switching !== null || deleting}
                        {...(disabledReason ? { "data-delete-disabled-reason": disabledReason } : {})}
                        {...(disabledReason === "judge-active"
                          ? { title: "判题进行中不能删除档案" }
                          : disabledReason === "last-profile"
                            ? { title: "至少保留一个档案" }
                            : {})}
                        onClick={() => startDelete(user)}
                      >
                        删除
                      </button>
                    )}
                    {current ? null : (
                      <button
                        type="button"
                        data-switch-to={user.userId}
                        disabled={switching !== null || deleting}
                        onClick={() => void switchTo(user.userId)}
                      >
                        {switching === user.userId ? "正在切换…" : "切换"}
                      </button>
                    )}
                    {isRenaming ? (
                      <form
                        className="profile-form rename-form"
                        data-rename-form={user.userId}
                        onSubmit={(event) => {
                          event.preventDefault();
                          void submitRename(user.userId);
                        }}
                      >
                        <DisplayNameField
                          id={`rename-${user.userId}`}
                          value={draft}
                          onChange={setDraft}
                          autoFocus
                        />
                        {renameError ? (
                          <div className="error" role="alert" data-rename-error={renameError.code}>
                            {renameErrorText(renameError)}
                          </div>
                        ) : null}
                        <div className="settings-row">
                          <button type="submit" data-rename-submit disabled={!displayNameState(draft).valid || saving}>
                            {saving ? "正在保存…" : "保存"}
                          </button>
                          <button type="button" data-rename-cancel disabled={saving} onClick={() => setRenaming(null)}>
                            取消
                          </button>
                        </div>
                      </form>
                    ) : null}
                  </li>
                );
              })
            )}
          </ul>
          {deleteError ? (
            <div className="error" role="alert" data-delete-error={deleteError.code}>
              {deleteErrorText(deleteError)}
            </div>
          ) : null}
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
