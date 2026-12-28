/** 建档表单（USR-001）：只填显示名；重名允许，后端生成 UUID。 */

import { useState, type FormEvent } from "react";

import type { IpcError } from "../../gateways/ipc";

/** 与 `application::DISPLAY_NAME_MAX_CHARS` 一致（按字符计）。 */
export const DISPLAY_NAME_MAX_CHARS = 32;

interface CreateProfileFormProps {
  onSubmit: (displayName: string) => Promise<void>;
}

export function CreateProfileForm({ onSubmit }: CreateProfileFormProps) {
  const [displayName, setDisplayName] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);

  const trimmed = displayName.trim();
  const tooLong = [...trimmed].length > DISPLAY_NAME_MAX_CHARS;

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!trimmed || tooLong || submitting) {
      return;
    }
    setSubmitting(true);
    setError(null);
    try {
      await onSubmit(trimmed);
    } catch (caught) {
      setError(caught as IpcError);
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <form className="profile-form" onSubmit={(event) => void handleSubmit(event)}>
      <label htmlFor="display-name">你的名字</label>
      <input
        id="display-name"
        type="text"
        value={displayName}
        maxLength={DISPLAY_NAME_MAX_CHARS + 10}
        autoComplete="off"
        autoFocus
        onChange={(event) => setDisplayName(event.target.value)}
        aria-describedby="display-name-hint"
      />
      <div id="display-name-hint" className="muted">
        最多 {DISPLAY_NAME_MAX_CHARS} 个字符；可以重名。
      </div>
      {error ? <div className="error" role="alert">{error.message}</div> : null}
      <button type="submit" disabled={!trimmed || tooLong || submitting}>
        {submitting ? "正在创建…" : "开始使用"}
      </button>
    </form>
  );
}
