package id.my.elkhair.goshell.core

import uniffi.goshell_core.AuthMethod
import uniffi.goshell_core.Host
import uniffi.goshell_core.JumpTarget
import uniffi.goshell_core.SshTarget
import uniffi.goshell_core.Vault

/** Susun [SshTarget] dari data host di vault (kredensial, key dari Keychain, jump host, proxy). */
object HostTargets {
    private class Creds(val password: String?, val key: String?, val passphrase: String?)

    private fun creds(vault: Vault, h: Host): Creds {
        val key = if (h.auth == AuthMethod.KEY) h.keyId?.let { id -> vault.keys().firstOrNull { it.id == id } } else null
        return Creds(
            password = h.password?.takeIf { it.isNotEmpty() && h.auth == AuthMethod.PASSWORD },
            key = key?.privateKey,
            passphrase = key?.passphrase,
        )
    }

    fun target(vault: Vault, h: Host): SshTarget {
        val c = creds(vault, h)
        val jump = h.jumpHostId?.let { id -> vault.hosts().firstOrNull { it.id == id } }?.let { j ->
            val jc = creds(vault, j)
            JumpTarget(
                hostname = j.hostname, port = j.port, username = j.username,
                password = jc.password, privateKey = jc.key, passphrase = jc.passphrase,
                useAgent = false, proxy = j.proxy,
            )
        }
        return SshTarget(
            hostname = h.hostname, port = h.port, username = h.username,
            password = c.password, privateKey = c.key, passphrase = c.passphrase,
            // Android tidak punya SSH agent sistem
            useAgent = false, proxy = h.proxy, jump = jump,
        )
    }
}
