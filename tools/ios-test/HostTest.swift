import Foundation
import Security

func call(_ name: String, _ key: String? = nil, _ value: String? = nil, ios: [String: Any] = [:], store: String? = nil)
    -> [String: Any]
{
    var data: [String: Any] = ["options": ["ios": ios, "storeName": store as Any? ?? NSNull()]]
    if let key { data["key"] = key }
    if let value { data["value"] = value }
    do {
        return try SecureStorageHost.handle("secureStorage.\(name)", data: data) as? [String: Any] ?? [:]
    } catch {
        fatalError("\(name): \(error.localizedDescription)")
    }
}

func refusal(ios: [String: Any], store: String) -> String? {
    do {
        _ = try SecureStorageHost.handle(
            "secureStorage.write",
            data: ["key": "refused", "value": "x", "options": ["ios": ios, "storeName": store]])
        return nil
    } catch {
        return (error as? SecureStorageHostError)?.code
    }
}

func expect(_ holds: Bool, _ what: String) {
    if !holds { fatalError(what) }
}

func synchronizable(_ service: String, _ key: String) -> Bool {
    let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: service,
        kSecAttrAccount as String: key,
        kSecAttrSynchronizable as String: kSecAttrSynchronizableAny,
        kSecReturnAttributes as String: true,
    ]
    var item: CFTypeRef?
    expect(SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, "the item is there")
    return (item as? [String: Any])?[kSecAttrSynchronizable as String] as? Bool ?? false
}

@main
struct HostTest {
    static func main() {
        let service = "nsh-secure-storage-host-test"
        _ = call("deleteAll", store: service)
        _ = call("write", "token", "first", store: service)
        expect(call("read", "token", store: service)["value"] as? String == "first", "the value reads")
        expect(!synchronizable(service, "token"), "not synchronizable at first")
        _ = call("write", "token", "second", ios: ["synchronizable": true, "accessibility": "unlocked"], store: service)
        expect(synchronizable(service, "token"), "a later write makes it synchronizable")
        expect(call("read", "token", store: service)["value"] as? String == "second", "the new value reads")
        expect(call("containsKey", "token", store: service)["present"] as? Bool == true, "present")
        expect(call("containsKey", "token", store: "nsh-secure-storage-other")["present"] as? Bool == false, "separate")
        _ = call("write", "other", "x", store: service)
        expect((call("readAll", store: service)["entries"] as? [Any])?.count == 2, "both listed")
        _ = call("deleteAll", store: service)
        expect((call("readAll", store: service)["entries"] as? [Any])?.isEmpty == true, "all gone")
        let unsupported: [[String: Any]] = [
            ["useSecureEnclave": true], ["shouldReturnPersistentReference": true],
            ["previousAccountName": "old"], ["previousGroupId": "old"],
        ]
        for ios in unsupported {
            expect(
                refusal(ios: ios, store: service) == "ERR_SECURE_STORAGE_NOT_AVAILABLE",
                "refused: \(ios.keys.joined())")
        }
        expect(call("containsKey", "refused", store: service)["present"] as? Bool == false, "nothing was written")
        let off: [String: Any] = [
            "useSecureEnclave": false, "shouldReturnPersistentReference": false,
            "previousAccountName": NSNull(), "previousGroupId": NSNull(),
        ]
        _ = call("write", "plain", "x", ios: off, store: service)
        _ = call("deleteAll", store: service)
        print("host test passed")
    }
}
