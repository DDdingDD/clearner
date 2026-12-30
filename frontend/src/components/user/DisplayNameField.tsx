/**
 * 显示名称输入（USR-001 建档 / USR-006 重命名共用）：去首尾空白后非空且 ≤ 32 字符（按字符计，
 * 与 `application::DISPLAY_NAME_MAX_CHARS` 一致）。这里只做即时提示，最终校验在后端。
 */

/** 与 `application::DISPLAY_NAME_MAX_CHARS` 一致（按字符计）。 */
export const DISPLAY_NAME_MAX_CHARS = 32;

export interface DisplayNameState {
  /** 去首尾空白后的名称（提交用这个）。 */
  trimmed: string;
  tooLong: boolean;
  valid: boolean;
}

export function displayNameState(value: string): DisplayNameState {
  const trimmed = value.trim();
  const tooLong = [...trimmed].length > DISPLAY_NAME_MAX_CHARS;
  return { trimmed, tooLong, valid: trimmed.length > 0 && !tooLong };
}

interface DisplayNameFieldProps {
  /** 每个表单实例唯一（建档页只有一个；重命名表单按 userId 区分）。 */
  id: string;
  value: string;
  onChange: (value: string) => void;
  autoFocus?: boolean;
}

export function DisplayNameField({ id, value, onChange, autoFocus = false }: DisplayNameFieldProps) {
  const { tooLong } = displayNameState(value);
  return (
    <>
      <label htmlFor={id}>你的名字</label>
      <input
        id={id}
        type="text"
        value={value}
        maxLength={DISPLAY_NAME_MAX_CHARS + 10}
        autoComplete="off"
        autoFocus={autoFocus}
        onChange={(event) => onChange(event.target.value)}
        aria-describedby={`${id}-hint`}
      />
      <div id={`${id}-hint`} className="muted">
        最多 {DISPLAY_NAME_MAX_CHARS} 个字符；可以重名。
        {tooLong ? <span className="error-text"> 超出 {DISPLAY_NAME_MAX_CHARS} 个字符。</span> : null}
      </div>
    </>
  );
}
