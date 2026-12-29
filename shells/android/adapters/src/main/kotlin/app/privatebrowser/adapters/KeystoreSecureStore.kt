package app.privatebrowser.adapters

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.GeneralSecurityException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import uniffi.pb_ffi.AdapterException
import uniffi.pb_ffi.SecureStoreAdapter

/**
 * `SecureStore` on the Android Keystore. Secrets are encrypted with a key
 * that never leaves the Keystore and kept in files excluded from backups.
 */
class KeystoreSecureStore(context: Context, private val alias: String = "pb-secrets") :
    SecureStoreAdapter {
    private val dir = File(context.noBackupFilesDir, alias)

    @Synchronized
    override fun get(name: String): ByteArray? {
        val file = file(name)
        if (!file.baseFile.exists()) return null
        return guarded("read") {
            val sealed = file.readFully()
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
            cipher.updateAAD(name.toByteArray())
            cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
        }
    }

    @Synchronized
    override fun put(name: String, value: ByteArray) = guarded("write") {
        dir.mkdirs()
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.toByteArray())
        val sealed = cipher.iv + cipher.doFinal(value)
        file(name).replace(sealed)
    }

    @Synchronized
    override fun delete(name: String) = guarded("delete") { file(name).delete() }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
        (store.getKey(alias, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        generator.init(
            KeyGenParameterSpec.Builder(
                alias,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build()
        )
        return generator.generateKey()
    }

    // Names come from the core; hex keeps any of them a safe file name.
    private fun file(name: String) =
        AtomicFile(File(dir, name.toByteArray().joinToString("") { "%02x".format(it) }))

    private fun <T> guarded(what: String, block: () -> T): T =
        try {
            block()
        } catch (_: GeneralSecurityException) {
            throw AdapterException.Platform("keystore $what")
        } catch (_: java.io.IOException) {
            throw AdapterException.Platform("secret file $what")
        } catch (_: RuntimeException) {
            throw AdapterException.Platform("secret $what")
        }

    private companion object {
        const val PROVIDER = "AndroidKeyStore"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_BYTES = 12
        const val TAG_BITS = 128
    }
}

/** Replace the file durably: the old content or the new, never a mix. */
fun AtomicFile.replace(bytes: ByteArray) {
    val out = startWrite()
    try {
        out.write(bytes)
        finishWrite(out)
    } catch (e: java.io.IOException) {
        failWrite(out)
        throw e
    }
}
