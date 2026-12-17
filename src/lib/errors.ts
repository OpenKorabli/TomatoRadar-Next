import { t, type Locale, type MessageKey } from './i18n';

/**
 * Stable, language-independent error categories.
 *
 * Native commands still return detailed Chinese diagnostics. The UI never
 * stores a translated string. It stores the raw failure and picks a category,
 * then renders the message in the active locale, so switching language also
 * updates a visible error.
 */
export type ErrorCategory =
  | 'generic'
  | 'replayIncomplete'
  | 'settlementEmpty'
  | 'replayUnsupported'
  | 'invalidReplay'
  | 'fileMissing'
  | 'noExtension'
  | 'unsupportedFileType'
  | 'readFailed'
  | 'monitorDirectory'
  | 'pickerFile'
  | 'pickerDirectory'
  | 'saveSettings'
  | 'loadSettings'
  | 'catalogRead'
  | 'catalogNetwork'
  | 'catalogHttp'
  | 'catalogDigest'
  | 'catalogArchive'
  | 'catalogInvalid'
  | 'catalogCache'
  | 'networkDisabled'
  | 'network'
  | 'timeout'
  | 'service'
  | 'decode'
  | 'playerNotFound'
  | 'invalidAccountId'
  | 'invalidShipId'
  | 'profileOpen';

const CATEGORY_KEYS: Record<ErrorCategory, MessageKey> = {
  generic: 'error.generic',
  replayIncomplete: 'error.replayIncomplete',
  settlementEmpty: 'error.settlementEmpty',
  replayUnsupported: 'error.replayUnsupported',
  invalidReplay: 'error.invalidReplay',
  fileMissing: 'error.fileMissing',
  noExtension: 'error.noExtension',
  unsupportedFileType: 'error.unsupportedFileType',
  readFailed: 'error.readFailed',
  monitorDirectory: 'error.monitorDirectory',
  pickerFile: 'error.pickerFile',
  pickerDirectory: 'error.pickerDirectory',
  saveSettings: 'error.saveSettings',
  loadSettings: 'error.loadSettings',
  catalogRead: 'error.catalogRead',
  catalogNetwork: 'error.catalogNetwork',
  catalogHttp: 'error.catalogHttp',
  catalogDigest: 'error.catalogDigest',
  catalogArchive: 'error.catalogArchive',
  catalogInvalid: 'error.catalogInvalid',
  catalogCache: 'error.catalogCache',
  networkDisabled: 'error.networkDisabled',
  network: 'error.network',
  timeout: 'error.timeout',
  service: 'error.service',
  decode: 'error.decode',
  playerNotFound: 'error.playerNotFound',
  invalidAccountId: 'error.invalidAccountId',
  invalidShipId: 'error.invalidShipId',
  profileOpen: 'profile.openFailed',
};

const RULES: ReadonlyArray<readonly [RegExp, ErrorCategory]> = [
  [/结算名单仍为空/, 'settlementEmpty'],
  [/仍在写入|数据不完整/, 'replayIncomplete'],
  [/不支持的文件类型/, 'unsupportedFileType'],
  [/没有扩展名/, 'noExtension'],
  [/暂不支持/, 'replayUnsupported'],
  [/回放数据无效/, 'invalidReplay'],
  [/找不到回放文件/, 'fileMissing'],
  [/无法读取回放文件|读取回放失败/, 'readFailed'],
  [/无法写入舰艇(?:目录|名称列表)缓存/, 'catalogCache'],
  [/舰艇(?:目录|名称列表).*SHA-256 校验失败/, 'catalogDigest'],
  [/无法连接舰艇(?:目录|名称列表)服务器/, 'catalogNetwork'],
  [/舰艇(?:目录|名称列表)服务器返回/, 'catalogHttp'],
  [/舰艇(?:目录|名称列表)数据无效/, 'catalogInvalid'],
  [
    /舰艇(?:目录|名称列表).*(清单|压缩包|下载地址|客户端不匹配|缺少|超过允许大小)/,
    'catalogArchive',
  ],
  [/超过允许大小/, 'catalogArchive'],
  [/无法读取舰艇名称(?:表|列表)/, 'catalogRead'],
  [/监控目录不存在|监控读取失败/, 'monitorDirectory'],
  [/无法打开文件选择器/, 'pickerFile'],
  [/无法打开目录选择器/, 'pickerDirectory'],
  [/联网战绩查询未开启|联网战绩未开启/, 'networkDisabled'],
  [/未找到昵称|未找到该玩家/, 'playerNotFound'],
  [/账号 ID 必须是数字/, 'invalidAccountId'],
  [/舰艇 ID 必须是数字/, 'invalidShipId'],
  [/战绩服务请求超时/, 'timeout'],
  [/无法连接战绩服务/, 'network'],
  [/战绩服务返回错误/, 'service'],
  [/无法解析战绩数据/, 'decode'],
  [/无法打开默认浏览器|当前系统不支持打开外部浏览器/, 'profileOpen'],
  [/无法保存设置|保存设置失败|无法创建配置目录|无法序列化设置/, 'saveSettings'],
  [/无法读取设置/, 'loadSettings'],
];

/** Extracts a raw diagnostic without translating it. */
export function rawErrorMessage(error: unknown): string {
  if (typeof error === 'string') {
    return error;
  }
  if (error instanceof Error) {
    return error.message;
  }
  return '';
}

/** Returns a stable category, or null when the diagnostic is unknown. */
export function classifyError(error: unknown): ErrorCategory | null {
  const raw = rawErrorMessage(error);
  if (!raw) {
    return null;
  }
  for (const [pattern, category] of RULES) {
    if (pattern.test(raw)) {
      return category;
    }
  }
  return null;
}

/**
 * Renders an error in the active locale.
 *
 * Simplified Chinese keeps the native detail text, which is already Chinese
 * and often includes a file path. Every other locale gets the localized,
 * actionable category message. Unknown failures fall back to `fallback` and
 * never leak a raw Chinese diagnostic into a foreign UI.
 */
export function localizeError(
  locale: Locale,
  error: unknown,
  fallback: ErrorCategory = 'generic',
): string {
  const raw = rawErrorMessage(error);
  if (locale === 'zh-CN' && raw.trim()) {
    return raw;
  }
  const category = classifyError(raw) ?? fallback;
  return t(locale, CATEGORY_KEYS[category]);
}

export function errorMessageKey(category: ErrorCategory): MessageKey {
  return CATEGORY_KEYS[category];
}

/**
 * Whether a failed player statistics lookup is worth retrying automatically.
 *
 * Permanent input/configuration failures (disabled networking, invalid IDs,
 * or exact nickname not found) do not benefit from immediate retries, whereas
 * timeouts, transport failures, HTTP/service errors, and transient decode
 * failures can recover automatically.
 */
export function isRetryableStatsError(error: unknown): boolean {
  const category = classifyError(error);
  return (
    category !== 'networkDisabled' &&
    category !== 'invalidAccountId' &&
    category !== 'invalidShipId' &&
    category !== 'playerNotFound'
  );
}
