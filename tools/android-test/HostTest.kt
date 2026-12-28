import android.app.Application
import android.content.Context
import android.content.ContextWrapper
import android.os.Looper
import dev.nsh.securestorage.SecureStorageHost
import dev.nsh.securestorage.SecureStorageHostException
import java.io.File
import java.security.KeyStore
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import org.json.JSONObject

private const val ALIAS = "nsh-secure-storage-host"

private fun installApplication() {
    Looper.prepareMainLooper()
    val type = Class.forName("android.app.ActivityThread")
    val thread = type.getMethod("systemMain").invoke(null)
    val context = type.getMethod("getSystemContext").invoke(thread) as Context
    val application = Application()
    ContextWrapper::class.java.getDeclaredMethod("attachBaseContext", Context::class.java)
        .apply { isAccessible = true }
        .invoke(application, context)
    type.getDeclaredField("mInitialApplication").apply { isAccessible = true }.set(thread, application)
}

private fun installKeyStore() {
    // why: before Android 12 AndroidKeyStore asks ActivityThread for an application, which app_process lacks.
    installApplication()
    val names = listOf(
        "android.security.keystore2.AndroidKeyStoreProvider",
        "android.security.keystore.AndroidKeyStoreProvider",
    )
    val provider = names.firstNotNullOf { runCatching { Class.forName(it) }.getOrNull() }
    provider.getMethod("install").invoke(null)
}

private fun SecureStorageHost.call(
    name: String,
    key: String? = null,
    value: String? = null,
    store: String? = null,
): Map<*, *>? {
    val options = mapOf("storeName" to store)
    return handle("secureStorage.$name", mapOf("key" to key, "value" to value, "options" to options)) as Map<*, *>?
}

private fun SecureStorageHost.read(key: String, store: String? = null): String? =
    call("read", key, store = store)!!["value"] as? String

private fun SecureStorageHost.keys(store: String? = null): List<Any?> =
    (call("readAll", store = store)!!["entries"] as List<*>).map { (it as Map<*, *>)["key"] }

private fun expectCode(code: String, work: () -> Unit) {
    val error = runCatching(work).exceptionOrNull() as? SecureStorageHostException
    check(error?.code == code) { "expected $code, got ${error?.code}" }
}

private fun writeTheOldWay(directory: File, key: String, value: String) {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, store.getKey(ALIAS, null) as SecretKey)
    val file = File(directory, "values.json")
    val all = if (file.exists()) JSONObject(file.readText()) else JSONObject()
    all.put(
        key,
        JSONObject()
            .put("iv", Base64.getEncoder().encodeToString(cipher.iv))
            .put("ciphertext", Base64.getEncoder().encodeToString(cipher.doFinal(value.toByteArray()))),
    )
    file.writeText(all.toString())
}

fun main() {
    try {
        run()
    } catch (error: Throwable) {
        error.printStackTrace(System.out)
        throw error
    }
}

private fun run() {
    installKeyStore()
    val directory = File("/data/local/tmp/nsh-secure-storage-host-test")
    directory.deleteRecursively()
    KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(ALIAS)
    val host = SecureStorageHost(directory)

    host.call("write", "token", "first")
    check(host.read("token") == "first")
    writeTheOldWay(directory, "old", "from-before")
    check(host.read("old") == "from-before") { "an item written by the earlier host reads" }
    check(host.read("old", "cache") == "from-before") { "a named store reads what the earlier host filed" }

    host.call("write", "token", "cached", store = "cache")
    check(host.read("token") == "first")
    check(host.read("token", "cache") == "cached")
    host.call("delete", "old", store = "cache")
    check(host.read("old", "cache") == null)
    check(host.read("old") == "from-before") { "deleting in a named store leaves the shared file" }
    host.call("deleteAll", store = "cache")
    check(host.keys("cache").isEmpty())
    check(host.keys() == listOf("old", "token"))

    val file = File(directory, "values.json")
    val all = JSONObject(file.readText())
    all.put("moved", all.getJSONObject("token"))
    file.writeText(all.toString())
    expectCode("ERR_SECURE_STORAGE_CORRUPT") { host.read("moved") }
    check(host.call("containsKey", "moved")!!["present"] == true)

    KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(ALIAS)
    check(host.call("containsKey", "token")!!["present"] == true)
    expectCode("ERR_SECURE_STORAGE_KEY_MISSING") { host.read("token") }
    expectCode("ERR_SECURE_STORAGE_KEY_MISSING") { host.call("write", "new", "value") }
    host.call("deleteAll")
    host.call("write", "new", "value")
    check(host.read("new") == "value")

    host.call("deleteAll")
    directory.deleteRecursively()
    KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry(ALIAS)
    println("host test passed")
}
