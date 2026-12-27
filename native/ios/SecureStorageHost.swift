import Foundation
import LocalAuthentication
import Security
import UIKit
#if canImport(NativeShell)
import NativeShell
#endif

public struct SecureStorageHostError: Error, LocalizedError {
    public let code: String
    public let detail: String

    public var errorDescription: String? { "\(code): \(detail)" }
}

public enum SecureStorageHost {
    public static let names = [
        "secureStorage.read", "secureStorage.write", "secureStorage.delete",
        "secureStorage.containsKey", "secureStorage.readAll", "secureStorage.deleteAll",
        "secureStorage.protectedDataAvailable",
    ]

    public static func handle(_ name: String, data: Any?) throws -> Any? {
        let call = data as? [String: Any] ?? [:]
        let store = try Store(options: call["options"] as? [String: Any] ?? [:])
        switch name {
        case "secureStorage.read":
            let key = try keyOf(call)
            return ["value": try store.read(key) as Any? ?? NSNull()]
        case "secureStorage.write":
            try store.write(try keyOf(call), value: try valueOf(call))
            return nil
        case "secureStorage.delete":
            try store.delete(try keyOf(call))
            return nil
        case "secureStorage.containsKey":
            return ["present": try store.contains(try keyOf(call))]
        case "secureStorage.readAll":
            return ["entries": try store.readAll().map { ["key": $0.key, "value": $0.value] }]
        case "secureStorage.deleteAll":
            try store.deleteAll()
            return nil
        case "secureStorage.protectedDataAvailable":
            return ["available": protectedDataAvailable()]
        default:
            throw SecureStorageHostError(code: "ERR_SECURE_STORAGE_NOT_AVAILABLE", detail: "unknown handler")
        }
    }

    private static func protectedDataAvailable() -> Bool {
        let ask = { MainActor.assumeIsolated { UIApplication.shared.isProtectedDataAvailable } }
        return Thread.isMainThread ? ask() : DispatchQueue.main.sync(execute: ask)
    }

    private static func keyOf(_ call: [String: Any]) throws -> String {
        guard let key = call["key"] as? String, !key.isEmpty, !key.contains("\u{0}") else {
            throw SecureStorageHostError(code: "ERR_SECURE_STORAGE_INVALID_KEY", detail: "the key is empty or has a NUL")
        }
        return key
    }

    private static func valueOf(_ call: [String: Any]) throws -> String {
        guard let value = call["value"] as? String else {
            throw SecureStorageHostError(code: "ERR_SECURE_STORAGE_BACKEND", detail: "the value is not a string")
        }
        return value
    }
}

private struct Store {
    let service: String
    let group: String?
    let accessible: CFString
    let synchronizable: Bool
    let flags: SecAccessControlCreateFlags
    let authenticationUI: String?
    let prompt: String?

    init(options: [String: Any]) throws {
        let ios = options["ios"] as? [String: Any] ?? [:]
        let refused = [
            ("useSecureEnclave", ios["useSecureEnclave"] as? Bool == true),
            ("shouldReturnPersistentReference", ios["shouldReturnPersistentReference"] as? Bool == true),
            ("previousAccountName", ios["previousAccountName"] is String),
            ("previousGroupId", ios["previousGroupId"] is String),
        ]
        if let option = refused.first(where: { $0.1 })?.0 {
            throw SecureStorageHostError(
                code: "ERR_SECURE_STORAGE_NOT_AVAILABLE", detail: "this host has no \(option); remove that option")
        }
        service = ios["accountName"] as? String ?? options["storeName"] as? String ?? "nsh_secure_storage"
        group = ios["groupId"] as? String
        synchronizable = ios["synchronizable"] as? Bool ?? false
        authenticationUI = ios["authenticationUI"] as? String
        prompt = ios["operationPrompt"] as? String
        flags = try Store.flags(ios["accessControlFlags"] as? [String] ?? [])
        switch ios["accessibility"] as? String ?? "unlockedThisDevice" {
        case "passcode": accessible = kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly
        case "unlocked": accessible = kSecAttrAccessibleWhenUnlocked
        case "firstUnlock": accessible = kSecAttrAccessibleAfterFirstUnlock
        case "firstUnlockThisDevice": accessible = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        default: accessible = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        }
    }

    private static func flags(_ names: [String]) throws -> SecAccessControlCreateFlags {
        let known: [String: SecAccessControlCreateFlags] = [
            "devicePasscode": .devicePasscode, "biometryAny": .biometryAny,
            "biometryCurrentSet": .biometryCurrentSet, "userPresence": .userPresence,
            "or": .or, "and": .and, "applicationPassword": .applicationPassword,
            "privateKeyUsage": .privateKeyUsage,
        ]
        return try names.reduce(into: []) { flags, name in
            guard let flag = known[name] else {
                throw SecureStorageHostError(
                    code: "ERR_SECURE_STORAGE_NOT_AVAILABLE", detail: "this host has no access control flag \(name)")
            }
            flags.insert(flag)
        }
    }

    private func scope() -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrSynchronizable as String: kSecAttrSynchronizableAny,
        ]
        if let group { query[kSecAttrAccessGroup as String] = group }
        return query
    }

    private func query(_ key: String) -> [String: Any] {
        var query = scope()
        query[kSecAttrAccount as String] = key
        return query
    }

    private func authenticate(_ query: inout [String: Any], mayPrompt: Bool) {
        let context = LAContext()
        context.interactionNotAllowed = !mayPrompt || authenticationUI == "fail"
        if let prompt { context.localizedReason = prompt }
        query[kSecUseAuthenticationContext as String] = context
        if authenticationUI == "skip" { query[kSecUseAuthenticationUI as String] = kSecUseAuthenticationUISkip }
    }

    func read(_ key: String) throws -> String? {
        var query = query(key)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        authenticate(&query, mayPrompt: true)
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        try check(status, key)
        guard let data = item as? Data, let value = String(data: data, encoding: .utf8) else {
            throw SecureStorageHostError(code: "ERR_SECURE_STORAGE_CORRUPT", detail: "the item is not UTF-8")
        }
        return value
    }

    func contains(_ key: String) throws -> Bool {
        var query = query(key)
        query[kSecReturnAttributes as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        authenticate(&query, mayPrompt: false)
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        if status == errSecItemNotFound { return false }
        if status == errSecInteractionNotAllowed { return true }
        try check(status, key)
        return true
    }

    private func protection() throws -> [String: Any] {
        if flags.isEmpty { return [kSecAttrAccessible as String: accessible] }
        guard !synchronizable,
            let control = SecAccessControlCreateWithFlags(kCFAllocatorDefault, accessible, flags, nil)
        else {
            throw SecureStorageHostError(
                code: "ERR_SECURE_STORAGE_NOT_AVAILABLE", detail: "these access control flags cannot be applied")
        }
        return [kSecAttrAccessControl as String: control]
    }

    func write(_ key: String, value: String) throws {
        var changes = try protection()
        changes[kSecValueData as String] = Data(value.utf8)
        changes[kSecAttrSynchronizable as String] = synchronizable
        var existing = query(key)
        authenticate(&existing, mayPrompt: true)
        let updated = SecItemUpdate(existing as CFDictionary, changes as CFDictionary)
        if updated == errSecSuccess { return }
        if updated != errSecItemNotFound { try check(updated, key) }
        var add = query(key)
        add.merge(changes) { _, new in new }
        try check(SecItemAdd(add as CFDictionary, nil), key)
    }

    func delete(_ key: String) throws {
        let status = SecItemDelete(query(key) as CFDictionary)
        if status != errSecItemNotFound { try check(status, key) }
    }

    func readAll() throws -> [(key: String, value: String)] {
        var query = scope()
        query[kSecReturnAttributes as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitAll
        authenticate(&query, mayPrompt: false)
        var items: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &items)
        if status == errSecItemNotFound { return [] }
        try check(status, "")
        let keys = (items as? [[String: Any]] ?? []).compactMap { $0[kSecAttrAccount as String] as? String }
        return try keys.sorted().compactMap { key in
            guard let value = try read(key) else { return nil }
            return (key, value)
        }
    }

    func deleteAll() throws {
        let status = SecItemDelete(scope() as CFDictionary)
        if status != errSecItemNotFound { try check(status, "") }
    }

    private func check(_ status: OSStatus, _ key: String) throws {
        guard status != errSecSuccess else { return }
        let code: String
        switch status {
        case errSecInteractionNotAllowed: code = "ERR_SECURE_STORAGE_LOCKED"
        case errSecAuthFailed: code = "ERR_SECURE_STORAGE_AUTH_FAILED"
        case errSecUserCanceled: code = "ERR_SECURE_STORAGE_AUTH_CANCELLED"
        case errSecMissingEntitlement: code = "ERR_SECURE_STORAGE_MISSING_ENTITLEMENT"
        default: code = "ERR_SECURE_STORAGE_BACKEND"
        }
        let named = key.isEmpty ? "" : " (key \"\(key)\")"
        throw SecureStorageHostError(code: code, detail: "Security status \(status)\(named)")
    }
}

#if !SECURE_STORAGE_HOST_TEST
extension SecureStorageHost {
    @MainActor
    public static func register(on app: NshAppView) {
        let worker = DispatchQueue(label: "nsh.secure-storage.host")
        for name in names {
            app.handle(name) { (data: Any?, reply: NshHostReply) in
                nonisolated(unsafe) let data = data
                worker.async {
                    do {
                        let value = try handle(name, data: data)
                        reply.resolve(value)
                    } catch {
                        reply.reject(error.localizedDescription)
                    }
                }
            }
        }
        let changes = [
            (UIApplication.protectedDataDidBecomeAvailableNotification, true),
            (UIApplication.protectedDataWillBecomeUnavailableNotification, false),
        ]
        for (change, available) in changes {
            NotificationCenter.default.addObserver(forName: change, object: nil, queue: .main) { [weak app] _ in
                MainActor.assumeIsolated {
                    app?.send("secureStorage.protectedDataChanged", ["available": available])
                }
            }
        }
    }
}
#endif
