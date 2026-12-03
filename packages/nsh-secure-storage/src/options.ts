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

export interface IOSOptions {
  accountName?: string;
  groupId?: string;
  accessibility?: Accessibility;
  synchronizable?: boolean;
  accessControlFlags?: AccessControlFlag[];
  authenticationUI?: "allow" | "fail" | "skip";
  operationPrompt?: string;
}

export interface MacOSOptions extends IOSOptions {
  usesDataProtectionKeychain?: boolean;
  keychainPath?: string;
}

export interface AndroidOptions {
  resetOnError?: boolean;
}

export interface LinuxOptions {}

export interface WindowsOptions {}

export interface WebOptions {}

export interface SecureStorageOptions {
  iOptions?: IOSOptions;
  mOptions?: MacOSOptions;
  aOptions?: AndroidOptions;
  lOptions?: LinuxOptions;
  wOptions?: WindowsOptions;
  webOptions?: WebOptions;
}
