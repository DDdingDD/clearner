/** 建档表单（USR-001）：只填显示名；重名允许，后端生成 UUID。名称输入与重命名共用 `DisplayNameField`。 */

import { useState, type FormEvent } from "react";

import type { IpcError } from "../../gateways/ipc";
import { DisplayNameField, displayNameState } from "./DisplayNameField";

interface CreateProfileFormProps {
  onSubmit: (displayName: string) => Promise<void>;
}

export function CreateProfileForm({ onSubmit }: CreateProfileFormProps) {
  const [displayName, setDisplayName] = useState("");
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<IpcError | null>(null);

  const { trimmed, valid } = displayNameState(displayName);

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!valid || submitting) {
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
      <DisplayNameField id="display-name" value={displayName} onChange={setDisplayName} autoFocus />
      {error ? <div className="error" role="alert">{error.message}</div> : null}
      <button type="submit" disabled={!valid || submitting}>
        {submitting ? "正在创建…" : "开始使用"}
      </button>
    </form>
  );
}
