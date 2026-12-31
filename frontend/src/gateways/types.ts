/**
 * `judge-core::protocol`、`application` DTO 与桌面 `dto.rs` 的手写 TypeScript 镜像
 * （架构 §8.3、§8.4、§9.1）。
 *
 * 规则（见 CLAUDE.md「桌面骨架契约」）：
 * - 改 `crates/judge-core/src/protocol.rs`、`crates/application/src/**` 的 DTO 或
 *   `apps/desktop/src-tauri/src/dto.rs` 时必须同步改这里。`apps/desktop/src-tauri/tests/dto.rs`
 *   固定了线上 JSON 的形状（camelCase、`type` 判别名、隐藏用例字段省略、`JudgeReport` 顶层字段恒在）。
 * - 任务级 `TaskStatus` 与用例级 `CaseStatus` 是两套枚举，不能混用（SRS 7.6）。
 * - 隐藏用例的 `CaseResult` 不含 input/expected/stdout/stderr/firstDiff（字段缺省，不是 null），
 *   前端对隐藏用例永远不要读取这些字段。
 * - 前端只按 `OperationError.code` 分支，不解析 `message`（§8.5）。
 */

export const PROTOCOL_VERSION = 1 as const;

// ------------------------------------------------------------------ 判题协议（judge-core）

export type TaskStatus =
  | "AC"
  | "PUBLIC_PASSED"
  | "WA"
  | "TLE"
  | "RE"
  | "OLE"
  | "MLE"
  | "CE"
  | "COMPILE_TIMEOUT"
  | "CANCELLED"
  | "SYSTEM_ERROR";

export type CaseStatus = "PASSED" | "WA" | "TLE" | "RE" | "OLE" | "MLE" | "SKIPPED";

export type JudgeMode = "RUN" | "SUBMIT";

export type JudgeStage = "SAVING" | "COMPILING" | "RUNNING";

export type OutputChannel = "stdout" | "stderr";

export type DiagnosticSeverity = "error" | "warning" | "note" | "fatal_error" | "other";

export type SystemErrorCode =
  | "TOOLCHAIN_UNAVAILABLE"
  | "TOOLCHAIN_INTEGRITY_FAILED"
  | "CONTENT_CORRUPT"
  | "CLEANUP_TIMEOUT"
  | "TASK_DEADLINE_EXCEEDED"
  | "DISK_FULL"
  | "INTERNAL_ERROR";

/** SRS 7.9 的 21 个错误码（闭集）。 */
export type OperationErrorCode =
  | "SAVE_FAILED"
  | "SOURCE_TOO_LARGE"
  | "SOURCE_JUDGE_LIMIT"
  | "STALE_REVISION"
  | "STALE_GENERATION"
  | "SESSION_EXPIRED"
  | "TASK_IN_PROGRESS"
  | "USER_SWITCH_BLOCKED"
  | "USER_DELETE_BLOCKED"
  | "CONTENT_NOT_FOUND"
  | "CONTENT_CORRUPT"
  | "TOOLCHAIN_UNAVAILABLE"
  | "TOOLCHAIN_INTEGRITY_FAILED"
  | "QUIZ_CONTENT_INVALID"
  | "QUIZ_ATTEMPT_CONFLICT"
  | "QUIZ_STORAGE_FAILED"
  | "DB_MIGRATION_FAILED"
  | "DB_CORRUPT"
  | "DISK_FULL"
  | "PATH_PERMISSION_DENIED"
  | "INTERNAL_ERROR";

/** Rust `OperationError`；`detail` 仅供诊断，不进 UI（为 null 时字段省略）。 */
export interface OperationError {
  code: OperationErrorCode;
  message: string;
  retryable: boolean;
  detail?: unknown;
}

export interface OutputDiff {
  line: number;
  column: number;
  expectedLine: string | null;
  actualLine: string | null;
}

export interface CompileDiagnostic {
  file: string;
  line: number;
  column: number;
  severity: DiagnosticSeverity;
  message: string;
  raw: string;
  context?: string[];
  explanation?: string;
}

export interface CaseResult {
  caseNumber: number;
  isPublic: boolean;
  status: CaseStatus;
  durationMs: number;
  limitEventAtMs?: number;
  exitCode?: number;
  truncated: boolean;
  stdoutOriginalBytes: number;
  stderrOriginalBytes: number;
  /** 以下 I/O 字段只对公开用例存在；隐藏用例一律省略。 */
  input?: string;
  expected?: string;
  stdout?: string;
  stderr?: string;
  firstDiff?: OutputDiff;
  hint?: string;
  limitChannel?: OutputChannel;
}

export interface JudgeReport {
  protocolVersion: number;
  taskId: string;
  userId: string;
  problemId: string;
  contentVersion: string;
  mode: JudgeMode;
  status: TaskStatus;
  failedCaseNumber: number | null;
  limitEventAtMs: number | null;
  compileExitCode: number | null;
  compileDiagnostics: CompileDiagnostic[];
  compileDiagnosticsTruncated: boolean;
  compileDiagnosticsOriginalBytes: number;
  caseResults: CaseResult[];
  persisted: boolean;
  systemErrorCode: SystemErrorCode | null;
  systemErrorMessage: string | null;
  startedAt: string;
  finishedAt: string;
  durationMs: number;
}

export interface JudgeStartedEvent {
  type: "JudgeStarted";
  taskId: string;
  sequence: number;
  mode: JudgeMode;
}

export interface JudgeStageChangedEvent {
  type: "JudgeStageChanged";
  taskId: string;
  sequence: number;
  stage: JudgeStage;
}

export interface CaseFinishedEvent {
  type: "CaseFinished";
  taskId: string;
  sequence: number;
  caseResult: CaseResult;
}

export interface JudgeFinishedEvent {
  type: "JudgeFinished";
  taskId: string;
  sequence: number;
  finalReport: JudgeReport;
}

export interface JudgeFailedEvent {
  type: "JudgeFailed";
  taskId: string;
  sequence: number;
  systemErrorCode: SystemErrorCode;
  message: string;
}

export type JudgeEvent =
  | JudgeStartedEvent
  | JudgeStageChangedEvent
  | CaseFinishedEvent
  | JudgeFinishedEvent
  | JudgeFailedEvent;

// ------------------------------------------------------------------ application 层 DTO

export interface UserContext {
  userId: string;
  sessionId: string;
}

export interface UserSummary {
  userId: string;
  displayName: string;
}

export interface PublicCase {
  number: number;
  input: string;
  expectedStdout: string;
}

export type ProblemType = "LESSON" | "UNIT_COMPREHENSIVE";

export type Difficulty = "INTRO" | "BASIC";

export type CompletionFilter = "COMPLETED" | "NOT_COMPLETED";

/** `list_problems` 的筛选项（平铺为独立命令参数，`null` 等于不筛）。 */
export interface ProblemFilter {
  unitId?: string | null;
  lessonId?: string | null;
  problemType?: ProblemType | null;
  difficulty?: Difficulty | null;
  status?: CompletionFilter | null;
}

/** 练习列表项（PRB-001）：不含题面与用例。 */
export interface ProblemListItem {
  problemId: string;
  title: string;
  unitId: string;
  /** 综合练习不属于任何小单元。 */
  lessonId: string | null;
  problemType: ProblemType;
  difficulty: Difficulty;
  completed: boolean;
  /** 完成时的内容版本与当前不同：只提示，不撤销完成状态（LRN-015）。 */
  contentUpdated: boolean;
  contentVersion: string;
}

/** 题面（PRB-003/005）：没有隐藏用例，也没有参考解答（解答走 `get_solution`，RST-008）。 */
export interface ProblemDetail {
  problemId: string;
  title: string;
  unitId: string;
  lessonId: string | null;
  problemType: ProblemType;
  difficulty: Difficulty;
  /** Markdown 原文，由前端渲染（无 rehype-raw）。 */
  statement: string;
  template: string;
  /** 逐级提示，按数组顺序展开。 */
  hints: string[];
  publicCases: PublicCase[];
  caseTimeoutMs: number;
  memoryLimitMiB: number;
  contentVersion: string;
  completed: boolean;
  contentUpdated: boolean;
  /** 最近一次判题任务（任意模式）；重启后前端据它经 `get_judge_result` 取历史摘要（JDG-011）。 */
  lastTaskId: string | null;
}

export interface Solution {
  problemId: string;
  solution: string;
  explanation: string;
  contentVersion: string;
}

/** `load_code` 只返回代码三元组，题面另走 `get_problem`（架构 §7.4）。 */
export interface CodeSnapshot {
  problemId: string;
  source: string;
  generation: number;
  revision: number;
}

export interface ResetCodeResult {
  /** 重置后的行：generation 已推进、revision 回到 1，前端据此重新绑定。 */
  row: CodeRow;
  template: string;
}

export interface SaveCodeRequest {
  problemId: string;
  source: string;
  /** 前端看到的版本（If-Match 语义）：与后端当前值不一致即 `STALE_GENERATION` / `STALE_REVISION`；一致时后端写入 `revision + 1` 并在 `CodeRow` 返回。 */
  generation: number;
  revision: number;
}

export interface CodeRow {
  problemId: string;
  generation: number;
  revision: number;
  codePath: string;
  contentVersion: string;
  updatedAt: string;
}

export type TaskPhase = "compiling" | "running" | "cancelling";

export interface ActiveTask {
  taskId: string;
  problemId: string;
  mode: JudgeMode;
  startedAt: string;
  phase: TaskPhase;
}

export interface CurrentJudge {
  task: ActiveTask | null;
  lastReport: JudgeReport | null;
}

export interface StartJudgeRequest {
  problemId: string;
  mode: JudgeMode;
  /** 本次请求的编辑器文本；后端不读磁盘上的旧文件（ADR-017）。 */
  source: string;
  /** 与 `SaveCodeRequest` 同义：前端看到的版本，判题前保存据此校验并推进 revision。 */
  generation: number;
  revision: number;
}

export interface StartJudgeResult {
  taskId: string;
  mode: JudgeMode;
  /** 判题前保存后的版本，前端据此推进本地 revision。 */
  code: CodeRow;
}

/** 任务级摘要（SRS 12.2）：绝不含用例输入 / 期望 / 实际输出。 */
export interface SubmissionSummary {
  taskId: string;
  problemId: string;
  contentVersion: string;
  mode: JudgeMode;
  status: TaskStatus;
  failedCaseNumber: number | null;
  limitEventAtMs: number | null;
  durationMs: number;
  createdAt: string;
}

/** `get_judge_result` 的返回：最近任务带完整报告，较早任务只剩摘要。 */
export interface JudgeResult {
  taskId: string;
  problemId: string;
  report: JudgeReport | null;
  summary: SubmissionSummary | null;
}

export type CancelOutcome = "cancelled" | "notRunning";

/** INS-003 四态：`corrupt` = 清单 / 关键文件 / 全量哈希任一不符（`detail` 带明细）。 */
export type ToolchainState = "checking" | "ready" | "missing" | "corrupt";

/** (b) 级全量校验进度（字节）。 */
export interface ToolchainProgress {
  done: number;
  total: number;
}

/** 最近一次通过 (b) 级校验的记录（缓存键：应用版本 + lock 哈希 + 清单指纹）。 */
export interface IntegrityRecord {
  fingerprint: string;
  lockSha256: string;
  appVersion: string;
  verifiedAt: string;
  fileCount: number;
  totalBytes: number;
}

export interface FileSizeMismatch {
  path: string;
  expectedBytes: number;
  actualBytes: number;
}

/**
 * 自检失败明细；`stage`：`manifest`（清单缺失 / 损坏 / 根目录不符，`reason` 细分）、`manifest-changed`
 * （判题前置检查发现清单变了）、`key-files`（(a) 级关键文件）、`full`（(b) 级全量哈希）、`internal`。
 * 各列表最多 50 条，`truncated` 表示还有更多。与 `TOOLCHAIN_INTEGRITY_FAILED` 的 `detail` 同形。
 */
export interface ToolchainIntegrityDetail {
  stage: "manifest" | "manifest-changed" | "key-files" | "full" | "internal";
  reason: "missing" | "invalid" | "root-mismatch" | null;
  missing: string[];
  unreadable: string[];
  sizeMismatch: FileSizeMismatch[];
  hashMismatch: string[];
  truncated: boolean;
}

export interface ToolchainStatus {
  state: ToolchainState;
  summary: string;
  dir: string | null;
  /** 仅校验进行中有值。 */
  progress: ToolchainProgress | null;
  /** 仅 `ready` 且经真实校验时有值。 */
  verified: IntegrityRecord | null;
  /** 仅 `corrupt` 有值。 */
  detail: ToolchainIntegrityDetail | null;
}

export interface BootContext {
  sessionId: string;
  user: UserSummary | null;
  needsProfile: boolean;
  dataDir: string;
  appVersion: string;
  contentVersion: string;
  toolchain: ToolchainStatus;
  lastShutdownClean: boolean | null;
  startupWarnings: string[];
}

// ------------------------------------------------------------------ 学习路径（LRN-001～014）

/** 小单元：`COMPLETED` = 教程已读 ∧ 全部 LESSON 练习完成（LRN-012）。 */
export type LessonStatus = "NOT_STARTED" | "IN_PROGRESS" | "COMPLETED";

/** 大单元：`COMPLETED` = 全部小单元完成 ∧ 至少一道综合练习完成 ∧ 测验通过（LRN-013）。 */
export type UnitStatus = "NOT_STARTED" | "IN_PROGRESS" | "COMPLETED";

export type QuizStatus = "NOT_PASSED" | "PASSED";

/** 路径上的测验节点（LRN-003）：只有标题与成绩摘要，不含题目。 */
export interface QuizNode {
  quizId: string;
  title: string;
  status: QuizStatus;
  lastScore: number | null;
  bestScore: number | null;
  totalScore: number;
  passingScore: number;
}

export interface TutorialRef {
  tutorialId: string;
  title: string;
  readingMinutes: number;
  read: boolean;
  lastAnchor: string | null;
}

export interface LessonNode {
  lessonId: string;
  title: string;
  status: LessonStatus;
  tutorial: TutorialRef;
  /** 该小单元的 LESSON 练习，按内容包顺序（LRN-006）。 */
  problems: ProblemListItem[];
}

export interface UnitNode {
  unitId: string;
  title: string;
  summary: string;
  status: UnitStatus;
  lessons: LessonNode[];
  comprehensiveProblems: ProblemListItem[];
  quiz: QuizNode;
}

/** 推荐项（LRN-014，按单元推进）：`type` 判别名，字段 camelCase。 */
export type RecommendedItem =
  | { type: "LESSON"; lessonId: string }
  | { type: "COMPREHENSIVE_PROBLEM"; problemId: string }
  | { type: "QUIZ"; quizId: string };

export interface LearningPath {
  /** manifest 顺序（LRN-001）。 */
  units: UnitNode[];
  recommendedItem: RecommendedItem | null;
  /** 全部大单元完成；此时 `recommendedItem` 为 null。 */
  allCompleted: boolean;
}

// ------------------------------------------------------------------ 教程阅读进度（LRN-004/010/011）

/** 标题锚点（架构 §13.3）：`anchor` 即正文 `<hN id>`，目录与阅读位置都指向它。 */
export interface HeadingDto {
  level: number;
  text: string;
  anchor: string;
}

export interface TutorialDetail {
  tutorialId: string;
  lessonId: string;
  unitId: string;
  title: string;
  readingMinutes: number;
  /** Markdown 原文，由前端渲染（无 rehype-raw）。 */
  markdown: string;
  headings: HeadingDto[];
  read: boolean;
  lastAnchor: string | null;
  /** 该小单元的 LESSON 练习入口（LRN-007）。 */
  problems: ProblemListItem[];
  contentVersion: string;
}

/** `update_tutorial_progress` 的请求：已读只升不降；`anchorId` 为 null 表示不动阅读位置。 */
export interface TutorialProgressUpdate {
  readState: boolean;
  anchorId: string | null;
}

export interface TutorialProgressResult {
  tutorialId: string;
  read: boolean;
  lastAnchor: string | null;
}

// ------------------------------------------------------------------ 每用户设置（EDT-003）

export interface UserSettings {
  fontSize: number;
}

/** `set_settings` 的 patch：省略的键不改。 */
export interface SettingsPatch {
  fontSize?: number;
}

// ------------------------------------------------------------------ 测验（QUIZ-001～011；阶段 1c）

/** 题型（SRS 8.6）：单选 / 多选 / 判断；判断题选项固定 `T` / `F`。 */
export type QuestionKind = "SINGLE_CHOICE" | "MULTIPLE_CHOICE" | "TRUE_FALSE";

/** 作答（`quiz-core::Answers`）：题号 → 已选选项 ID；多选可多个，顺序无关。 */
export type QuizAnswers = Record<string, string[]>;

export interface QuizOption {
  id: string;
  text: string;
}

/** `get_quiz` 的题：没有 `correct` / `explanation`（QUIZ-003），二者只在提交后的结果里出现。 */
export interface QuizQuestion {
  questionId: string;
  kind: QuestionKind;
  /** Markdown 原文。 */
  text: string;
  options: QuizOption[];
  points: number;
}

export interface QuizDraft {
  answers: QuizAnswers;
  contentVersion: string;
}

export interface QuizView {
  quizId: string;
  unitId: string;
  title: string;
  /** Markdown 原文（答题说明）。 */
  instructions: string;
  contentVersion: string;
  totalScore: number;
  passingScore: number;
  questions: QuizQuestion[];
  /** 草稿只在内容版本与当前一致时非 null（QUIZ-011）。 */
  draft: QuizDraft | null;
}

/** 成绩历史项（QUIZ-008）：跨内容版本、最新在前。 */
export interface QuizAttemptSummary {
  attemptId: string;
  quizId: string;
  contentVersion: string;
  score: number;
  totalScore: number;
  passed: boolean;
  submittedAt: string;
}

/** 提交后的逐题结果（QUIZ-006）：含正确答案与解析。 */
export interface QuizQuestionOutcome {
  questionId: string;
  kind: QuestionKind;
  points: number;
  earned: number;
  selected: string[];
  correct: string[];
  /** Markdown 原文。 */
  explanation: string;
}

export interface QuizAttemptDetail {
  attemptId: string;
  quizId: string;
  contentVersion: string;
  score: number;
  totalScore: number;
  passingScore: number;
  passed: boolean;
  submittedAt: string;
  questions: QuizQuestionOutcome[];
}

// ------------------------------------------------------------------ 第三方许可（INS-006）

/**
 * 结构化许可清单的一条（`packaging/third-party-notices.json` 由 gen-notices 生成、编译期内嵌）。
 * `license` 为 null 表示元数据缺许可证且未在 license-overrides.json 补上（`gen-notices --check` 会拦）。
 * `source` 是给人看的来源页（crates.io / npmjs.com / MSYS2 包页），只展示不可点。
 */
export interface NoticeEntry {
  name: string;
  version: string;
  license: string | null;
  source: string | null;
  licenseFile: string | null;
  repository: string | null;
}

/** 四个分组键，与 `application::notices::NoticeGroup` / gen_notices::Group 同名（小写）。 */
export type NoticeGroup = "toolchain" | "rust" | "npm" | "webview2";

export interface ThirdPartyNotices {
  /**
   * `false` 表示内置编译器的许可全文（licenses.txt）未随本次构建提供（工具链缺失 / 文件不可读），此时 `text` 为 null；
   * 四组结构化清单编译期内嵌，不受影响。
   */
  available: boolean;
  text: string | null;
  appVersion: string;
  contentVersion: string;
  toolchain: NoticeEntry[];
  rust: NoticeEntry[];
  npm: NoticeEntry[];
  webview2: NoticeEntry[];
}

/**
 * `get_license_text` 按需返回的一份许可全文（阶段 2(b) / TBD-23；`packaging/license-texts.json` 编译期内嵌）。
 * `textId` 按内容哈希生成，同文本的多个包共用；没有收录全文的包返回 null（不是错误）。
 */
export interface LicenseText {
  textId: string;
  fileName: string;
  text: string;
}

// ------------------------------------------------------------------ 桌面层 DTO（apps/desktop/src-tauri/src/dto.rs）

export interface CloseRequestedPayload {
  attemptId: string;
}

export interface StartupMetrics {
  phase: string;
  /** 自页面 `performance.timeOrigin` 起的毫秒数。 */
  elapsedMs: number;
  detail?: string;
}
