export type Accessibility =
  | "passcode"
  | "unlocked"
  | "unlockedThisDevice"
  | "firstUnlock"
  | "firstUnlockThisDevice";

export type AccessControlFlag =
  | "devicePasscode"
  | "biometryAny"
  | "biometryCurrentSet"
  | "userPresence"
  | "watch"
  | "or"
  | "and"
  | "applicationPassword"
  | "privateKeyUsage";

export interface AppleOptions {
  accountName?: string;
  groupId?: string;
  accessibility?: Accessibility;
  synchronizable?: boolean;
  accessControlFlags?: AccessControlFlag[];
  authenticationUI?: "allow" | "fail" | "skip";
  operationPrompt?: string;
  label?: string;
  description?: string;
  comment?: string;
  isInvisible?: boolean;
  isNegative?: boolean;
  resultLimit?: number;
  creationDate?: Date;
  lastModifiedDate?: Date;
  shouldReturnPersistentReference?: boolean;
  useSecureEnclave?: boolean;
  previousAccountName?: string;
  previousGroupId?: string;
}

export interface IOSOptions extends AppleOptions {}

export interface MacOSOptions extends AppleOptions {
  usesDataProtectionKeychain?: boolean;
  keychainPath?: string;
  appId?: string;
  loginKeychainFallback?: boolean;
}

export interface AndroidOptions {
  resetOnError?: boolean;
  enforceBiometrics?: boolean;
  requireBiometricsPerOperation?: boolean;
  requireStrongBox?: boolean;
  biometricType?: "strongBiometricOnly" | "biometricOrDeviceCredential";
  requireBiometricConfirmation?: boolean;
  storageNamespace?: string;
  biometricPromptTitle?: string;
  biometricPromptSubtitle?: string;
  biometricPromptNegativeButton?: string;
}

export interface LinuxOptions {
  accountName?: string;
  appId?: string;
  readSharedItems?: boolean;
  promptTimeoutMs?: number;
}

export interface WindowsOptions {
  accountName?: string;
  appId?: string;
  resetOnError?: boolean;
}

export interface WebOptions {
  dbName?: string;
  useSessionStorage?: boolean;
}

export interface SecureStorageOptions {
  storeName?: string;
  iOptions?: IOSOptions;
  mOptions?: MacOSOptions;
  aOptions?: AndroidOptions;
  lOptions?: LinuxOptions;
  wOptions?: WindowsOptions;
  webOptions?: WebOptions;
}
