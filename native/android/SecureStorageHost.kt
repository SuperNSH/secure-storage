package dev.nsh.securestorage

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import com.longbridge.nsh.NshView
import java.io.File
import java.io.FileOutputStream
import java.security.KeyStore
import java.security.MessageDigest
import java.util.Base64
import java.util.concurrent.Executors
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import org.json.JSONArray
import org.json.JSONObject

class SecureStorageHostException(val code: String, val detail: String) : Exception("$code: $detail")

class SecureStorageHost(private val directory: File) {
    constructor(context: Context) : this(File(context.noBackupFilesDir, "nsh-secure-storage"))

    private val keyAlias = "nsh-secure-storage-host"

    fun register(view: NshView) {
        val worker = Executors.newSingleThreadExecutor()
        for (name in NAMES) {
            view.handle(name) { data, reply ->
                worker.execute {
                    try {
                        reply.resolve(handle(name, data))
                    } catch (error: SecureStorageHostException) {
                        reply.reject(error.message)
                    } catch (error: Exception) {
                        reply.reject("ERR_SECURE_STORAGE_BACKEND: ${error.javaClass.simpleName}")
                    }
                }
            }
        }
    }

    @Synchronized
    fun handle(name: String, data: Any?): Any? {
        val call = data as? Map<*, *> ?: emptyMap<String, Any>()
        val options = call["options"] as? Map<*, *>
        val android = options?.get("android") as? Map<*, *>
        for (option in UNSUPPORTED) {
            if (android?.get(option) == true) {
                throw SecureStorageHostException("ERR_SECURE_STORAGE_NOT_AVAILABLE", "this host has no $option; remove that option")
            }
        }
        val reset = android?.get("resetOnError") == true
        val store = Store((android?.get("storageNamespace") as? String) ?: (options?.get("storeName") as? String))
        return when (name) {
            "secureStorage.read" -> mapOf("value" to (store.read(keyOf(call), reset) ?: JSONObject.NULL))
            "secureStorage.write" -> { store.write(keyOf(call), valueOf(call), reset); null }
            "secureStorage.delete" -> { store.delete(keyOf(call)); null }
            "secureStorage.containsKey" -> mapOf("present" to (store.entry(keyOf(call)) != null))
            "secureStorage.readAll" -> mapOf("entries" to store.keys().mapNotNull { key ->
                store.read(key, reset)?.let { mapOf("key" to key, "value" to it) }
            })
            "secureStorage.deleteAll" -> { store.deleteAll(); null }
            "secureStorage.protectedDataAvailable" -> mapOf("available" to true)
            else -> throw SecureStorageHostException("ERR_SECURE_STORAGE_NOT_AVAILABLE", "unknown handler")
        }
    }

    private fun keyOf(call: Map<*, *>): String {
        val key = call["key"] as? String
        if (key.isNullOrEmpty() || key.contains('\u0000')) {
            throw SecureStorageHostException("ERR_SECURE_STORAGE_INVALID_KEY", "the key is empty or has a NUL")
        }
        return key
    }

    private fun valueOf(call: Map<*, *>): String =
        call["value"] as? String ?: throw SecureStorageHostException("ERR_SECURE_STORAGE_BACKEND", "the value is not a string")

    private inner class Store(private val namespace: String?) {
        private val named = namespace != null && namespace != DEFAULT_NAME
        private val file = File(directory, if (named) "values-${hex(namespace!!)}.json" else FILE)

        // why: earlier versions of this host ignored the store name and filed everything in values.json.
        private val legacy = if (named) File(directory, FILE) else null

        fun entry(key: String): JSONObject? {
            val own = load(file)
            own.optJSONObject(key)?.let { return it }
            if (legacy == null || own.optBoolean(CLEARED) || key in deleted(own)) return null
            return load(legacy).optJSONObject(key)
        }

        fun keys(): List<String> {
            val all = load(file).keys().asSequence().toMutableSet()
            legacy?.let { all.addAll(load(it).keys().asSequence()) }
            return all.filter { !it.startsWith('\u0000') && entry(it) != null }.sorted()
        }

        fun read(key: String, reset: Boolean): String? {
            val entry = entry(key) ?: return null
            try {
                val secret = existingKey()
                    ?: throw SecureStorageHostException("ERR_SECURE_STORAGE_KEY_MISSING", "the key that encrypted the item is gone")
                val cipher = Cipher.getInstance(TRANSFORM)
                val iv = Base64.getDecoder().decode(entry.getString("iv"))
                cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(TAG_BITS, iv))
                if (entry.optInt("v") >= 2) cipher.updateAAD(associated(key, entry.optString("store")))
                return String(cipher.doFinal(Base64.getDecoder().decode(entry.getString("ciphertext"))), Charsets.UTF_8)
            } catch (error: AEADBadTagException) {
                if (!reset) throw SecureStorageHostException("ERR_SECURE_STORAGE_CORRUPT", "the item failed its integrity check")
            } catch (error: KeyPermanentlyInvalidatedException) {
                if (!reset) throw SecureStorageHostException("ERR_SECURE_STORAGE_KEY_INVALIDATED", "the key was invalidated")
            } catch (error: SecureStorageHostException) {
                if (!reset) throw error
            }
            delete(key)
            return null
        }

        fun write(key: String, value: String, reset: Boolean) {
            val secret = existingKey() ?: newKey(reset)
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.ENCRYPT_MODE, secret)
            val owner = if (named) namespace!! else ""
            cipher.updateAAD(associated(key, owner))
            val entry = JSONObject()
                .put("v", 2)
                .put("store", owner)
                .put("iv", Base64.getEncoder().encodeToString(cipher.iv))
                .put("ciphertext", Base64.getEncoder().encodeToString(cipher.doFinal(value.toByteArray(Charsets.UTF_8))))
            val all = load(file)
            all.put(key, entry)
            if (named) all.put(DELETED, JSONArray(deleted(all) - key))
            save(file, all)
        }

        fun delete(key: String) {
            val all = load(file)
            all.remove(key)
            if (named) all.put(DELETED, JSONArray(deleted(all) + key))
            save(file, all)
        }

        fun deleteAll() {
            save(file, if (named) JSONObject().put(CLEARED, true) else JSONObject())
        }

        private fun associated(key: String, owner: String): ByteArray =
            "${owner.length}:$owner$key".toByteArray(Charsets.UTF_8)

        private fun deleted(all: JSONObject): Set<String> {
            val list = all.optJSONArray(DELETED) ?: return emptySet()
            return (0 until list.length()).map { list.getString(it) }.toSet()
        }
    }

    private fun load(file: File): JSONObject {
        if (!file.exists()) return JSONObject()
        return try {
            JSONObject(file.readText(Charsets.UTF_8))
        } catch (error: org.json.JSONException) {
            throw SecureStorageHostException("ERR_SECURE_STORAGE_CORRUPT", "the values file is damaged")
        }
    }

    private fun save(file: File, all: JSONObject) {
        directory.mkdirs()
        val temporary = File(directory, "${file.name}.tmp")
        FileOutputStream(temporary).use {
            it.write(all.toString().toByteArray(Charsets.UTF_8))
            it.fd.sync()
        }
        if (!temporary.renameTo(file)) {
            throw SecureStorageHostException("ERR_SECURE_STORAGE_BACKEND", "the values file could not be replaced")
        }
    }

    private fun existingKey(): SecretKey? {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        return store.getKey(keyAlias, null) as? SecretKey
    }

    private fun newKey(reset: Boolean): SecretKey {
        val holding = directory.listFiles().orEmpty()
            .filter { it.name.endsWith(".json") }
            .filter { file -> load(file).keys().asSequence().any { !it.startsWith('\u0000') } }
        if (holding.isNotEmpty()) {
            if (!reset) {
                throw SecureStorageHostException("ERR_SECURE_STORAGE_KEY_MISSING", "stored items exist but their key is gone")
            }
            holding.forEach { it.delete() }
        }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        generator.init(
            KeyGenParameterSpec.Builder(keyAlias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return generator.generateKey()
    }

    private fun hex(name: String): String =
        MessageDigest.getInstance("SHA-256").digest(name.toByteArray(Charsets.UTF_8))
            .joinToString("") { "%02x".format(it.toInt() and 0xff) }

    companion object {
        val NAMES = listOf(
            "secureStorage.read", "secureStorage.write", "secureStorage.delete",
            "secureStorage.containsKey", "secureStorage.readAll", "secureStorage.deleteAll",
            "secureStorage.protectedDataAvailable",
        )
        private val UNSUPPORTED = listOf("enforceBiometrics", "requireBiometricsPerOperation", "requireStrongBox")
        private const val DEFAULT_NAME = "nsh_secure_storage"
        private const val TRANSFORM = "AES/GCM/NoPadding"
        private const val TAG_BITS = 128
        private const val FILE = "values.json"
        private const val DELETED = "\u0000deleted"
        private const val CLEARED = "\u0000cleared"
    }
}
